//! What changed, and what did not, across a series of dumps.

use crate::analysis::{Analysis, GcRate, Severity, gc_rate, is_jdk};
use crate::*;
use std::collections::VecDeque;

#[derive(Debug, Clone, Serialize)]
pub struct Cell {
    /// Index into the dump's threads.
    pub thread: usize,
    pub severity: Severity,
    pub state: State,
    pub top: Option<String>,
    /// Same Java stack as in the previous dump.
    pub unchanged: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadRow {
    pub name: String,
    pub id: String,
    /// One entry per dump; `None` when the thread did not exist.
    pub cells: Vec<Option<Cell>>,
    /// Why this thread looks hung.
    pub suspect: Option<&'static str>,
    pub cpu_delta_ms: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MonitorCell {
    pub owner: Option<String>,
    pub blocked: usize,
    pub waiting: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct MonitorRow {
    pub lock: Lock,
    pub cells: Vec<Option<MonitorCell>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Comparison {
    /// Threads of different formats cannot be matched, so there are no rows to trust.
    pub mixed_formats: bool,
    /// Hang suspects first.
    pub threads: Vec<ThreadRow>,
    /// Only monitors with waiting threads in at least one dump.
    pub monitors: Vec<MonitorRow>,
    /// Seconds between the first and the last dump.
    pub seconds: Option<f64>,
    /// From the GC histories of all dumps, without repeated events.
    pub gc: Option<GcRate>,
}

/// Compares dumps given in time order.
pub fn compare(dumps: &[(&Dump, &Analysis)]) -> Comparison {
    let mut threads = thread_rows(dumps);
    for row in &mut threads {
        row.cpu_delta_ms = cpu_delta(dumps, row);
        row.suspect = suspect(dumps, row);
    }
    let worst = |r: &ThreadRow| r.cells.iter().flatten().map(|c| c.severity).min();
    threads.sort_by_key(|r| (r.suspect.is_none(), worst(r)));

    let mut events: Vec<&GcEvent> = Vec::new();
    for (dump, _) in dumps {
        // Oldest first; the start of this history may repeat the end of the last one.
        // OpenJ9 shifts the printed times by some milliseconds from one dump to the next.
        let known = events.clone();
        let repeated = |e: &GcEvent| known.iter().any(|k| k.text == e.text && (k.at - e.at).abs() < 1000);
        events.extend(dump.gc_events.iter().rev().filter(|e| !repeated(e)));
    }
    let time = |d: Option<&(&Dump, &Analysis)>| d.and_then(|d| d.0.at);
    Comparison {
        mixed_formats: dumps.windows(2).any(|d| d[0].0.format != d[1].0.format),
        threads,
        monitors: monitor_rows(dumps),
        seconds: time(dumps.first()).zip(time(dumps.last())).filter(|_| !mixed_clocks(dumps)).map(|(a, b)| (b - a) as f64 / 1000.0),
        gc: gc_rate(events.into_iter()),
    }
}

/// dump_to_file gives UTC, the other formats local time.
fn mixed_clocks(dumps: &[(&Dump, &Analysis)]) -> bool {
    let utc = |d: &(&Dump, &Analysis)| d.0.format == Format::DumpToFile;
    dumps.iter().any(utc) && !dumps.iter().all(utc)
}

fn thread_rows(dumps: &[(&Dump, &Analysis)]) -> Vec<ThreadRow> {
    let mut rows: Vec<ThreadRow> = Vec::new();
    let mut by_key: HashMap<(&str, &str, usize), usize> = HashMap::new();
    for (d, (dump, analysis)) in dumps.iter().enumerate() {
        // Anonymous native threads of a javacore share name and id.
        let mut seen: HashMap<(&str, &str), usize> = HashMap::new();
        for (i, t) in dump.threads.iter().enumerate() {
            // Names repeat and addresses are reused, so a thread needs both.
            let nth = seen.entry((&t.name, &t.id)).or_default();
            *nth += 1;
            let r = *by_key.entry((&t.name, &t.id, *nth)).or_insert_with(|| {
                rows.push(ThreadRow { name: t.name.clone(), id: t.id.clone(), cells: vec![None; dumps.len()], suspect: None, cpu_delta_ms: None });
                rows.len() - 1
            });
            let before = d.checked_sub(1).and_then(|p| rows[r].cells[p].as_ref().map(|c| &dumps[p].0.threads[c.thread]));
            let unchanged = before.is_some_and(|b| b.frames().eq(t.frames()));
            rows[r].cells[d] = Some(Cell {
                thread: i,
                severity: analysis.severity[i],
                state: t.state,
                top: t.top_method().map(str::to_string),
                unchanged,
            });
        }
    }
    rows
}

fn cpu_delta(dumps: &[(&Dump, &Analysis)], row: &ThreadRow) -> Option<f64> {
    let cpu = |d: usize| dumps[d].0.threads[row.cells[d].as_ref()?.thread].cpu_ms;
    let last = dumps.len().checked_sub(1).filter(|l| *l > 0)?;
    // CPU time only grows, so a negative difference means another thread reuses the name and address.
    Some(cpu(last)? - cpu(0)?).filter(|delta| delta.is_finite() && *delta >= 0.0)
}

/// Frames of threads that wait for work, which is normal however long it lasts.
const IDLE: [&str; 18] = [
    ".getTask", ".take", ".awaitWork", "ReferenceQueue.remove", ".waitForReferencePendingList", ".epollWait", ".kevent",
    ".accept", ".accept0", ".socketAccept", "Selector.select", ".WEPoll.wait", "BoundedBuffer.", ".getCompletionStatus",
    ".getRemoteCompletionStatus", "TimerThread.mainLoop", "CleanerImpl.run", "ThreadPoolExecutor.awaitTermination",
];

fn suspect(dumps: &[(&Dump, &Analysis)], row: &ThreadRow) -> Option<&'static str> {
    let cells: Vec<&Cell> = row.cells.iter().flatten().collect();
    if dumps.len() < 2 || cells.len() < dumps.len() || !cells[1..].iter().all(|c| c.unchanged) {
        return None;
    }
    let last = cells.last()?;
    let thread = &dumps.last()?.0.threads[last.thread];
    match last.severity {
        Severity::Deadlocked => return Some("Deadlocked"),
        Severity::Internal => return None,
        Severity::Blocked => return Some("Blocked at the same frame"),
        _ => {}
    }
    if thread.frames().any(|f| IDLE.iter().any(|i| method(f).contains(i))) {
        return None;
    }
    // A stack made only of JDK frames belongs to a JVM or library helper.
    if thread.frames().all(is_jdk) {
        return None;
    }
    Some(match (last.severity, row.cpu_delta_ms) {
        (Severity::Runnable, Some(cpu)) if cpu > 0.0 => "Busy in the same code",
        (Severity::Runnable, Some(_)) => "Runnable, but using no CPU",
        (Severity::Runnable, None) => "Runnable at the same frame",
        (Severity::Unknown, _) => "Same stack in every dump",
        _ => "Waiting at the same frame",
    })
}

fn monitor_rows(dumps: &[(&Dump, &Analysis)]) -> Vec<MonitorRow> {
    let mut rows: Vec<MonitorRow> = Vec::new();
    // Per row, its lock and the owner when last seen, to follow objects that the GC has moved.
    let mut seen: Vec<(&Lock, Option<&str>)> = Vec::new();
    for (d, (dump, analysis)) in dumps.iter().enumerate() {
        // Rows of earlier dumps, in row order. Rows added now are already in use.
        let mut by_id: HashMap<&Lock, VecDeque<usize>> = HashMap::new();
        let mut by_owner: HashMap<(&str, &str), VecDeque<usize>> = HashMap::new();
        for (r, (lock, owner)) in seen.iter().enumerate() {
            by_id.entry(lock).or_default().push_back(r);
            if let Some(owner) = owner {
                by_owner.entry((&lock.class, owner)).or_default().push_back(r);
            }
        }
        for m in analysis.monitors.iter().filter(|m| !m.blocked.is_empty() || !m.waiting.is_empty()) {
            let owner = match &m.owner {
                Owner::Thread(i) => Some(dump.threads[*i].name.as_str()),
                Owner::Missing(who) => Some(who.as_str()),
                _ => None,
            };
            let free = |queue: Option<&mut VecDeque<usize>>| {
                let queue = queue?;
                while queue.front().is_some_and(|r| rows[*r].cells[d].is_some()) {
                    queue.pop_front();
                }
                queue.front().copied()
            };
            let same = free(by_id.get_mut(&m.lock));
            let moved = || free(by_owner.get_mut(&(m.lock.class.as_str(), owner?)));
            let r = same.or_else(moved).unwrap_or_else(|| {
                rows.push(MonitorRow { lock: m.lock.clone(), cells: vec![None; dumps.len()] });
                seen.push((&m.lock, None));
                rows.len() - 1
            });
            seen[r].1 = owner;
            rows[r].cells[d] = Some(MonitorCell { owner: owner.map(str::to_string), blocked: m.blocked.len(), waiting: m.waiting.len() });
        }
    }
    let most = |r: &MonitorRow| r.cells.iter().flatten().map(|c| (c.blocked, c.waiting)).max();
    rows.sort_by_key(|r| std::cmp::Reverse(most(r)));
    rows
}
