//! What changed, and what did not, across a series of dumps.

use crate::analysis::{Analysis, GcRate, Severity, gc_rate, is_jdk};
use crate::*;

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
        threads,
        monitors: monitor_rows(dumps),
        seconds: time(dumps.first()).zip(time(dumps.last())).map(|(a, b)| (b - a) as f64 / 1000.0),
        gc: gc_rate(events.into_iter()),
    }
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
    Some(cpu(last)? - cpu(0)?)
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
        _ => "Waiting at the same frame",
    })
}

fn monitor_rows(dumps: &[(&Dump, &Analysis)]) -> Vec<MonitorRow> {
    let mut rows: Vec<MonitorRow> = Vec::new();
    // Owner of the lock when last seen, to follow objects that the GC has moved.
    let mut owners: Vec<Option<String>> = Vec::new();
    for (d, (dump, analysis)) in dumps.iter().enumerate() {
        for m in analysis.monitors.iter().filter(|m| !m.blocked.is_empty() || !m.waiting.is_empty()) {
            let owner = match &m.owner {
                Owner::Thread(i) => Some(dump.threads[*i].name.clone()),
                Owner::Missing(who) => Some(who.clone()),
                _ => None,
            };
            let free = |r: &usize| rows[*r].cells[d].is_none() && rows[*r].lock.class == m.lock.class;
            let same = (0..rows.len()).find(|r| free(r) && rows[*r].lock.id == m.lock.id);
            let moved = || (0..rows.len()).find(|r| free(r) && owner.is_some() && owners[*r] == owner);
            let r = same.or_else(moved).unwrap_or_else(|| {
                rows.push(MonitorRow { lock: m.lock.clone(), cells: vec![None; dumps.len()] });
                owners.push(None);
                rows.len() - 1
            });
            owners[r] = owner.clone();
            rows[r].cells[d] = Some(MonitorCell { owner, blocked: m.blocked.len(), waiting: m.waiting.len() });
        }
    }
    let most = |r: &MonitorRow| r.cells.iter().flatten().map(|c| (c.blocked, c.waiting)).max();
    rows.sort_by_key(|r| std::cmp::Reverse(most(r)));
    rows
}
