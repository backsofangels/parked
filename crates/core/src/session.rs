//! The set of open dumps, in time order, and the answers the interface asks for.

use crate::analysis::{Analysis, Severity, analyze, label, waiter_counts};
use crate::compare::{Comparison, compare};
use crate::flame::{Flame, flame};
use crate::settings::{self, Settings};
use crate::*;
use std::sync::Arc;

struct Entry {
    id: usize,
    dump: Dump,
    analysis: Analysis,
    /// The path the user opened; `dump.path` also names the archive entry.
    file: String,
    /// Whole source file, shared by the dumps it holds.
    text: Arc<str>,
}

#[derive(Default)]
pub struct Session {
    entries: Vec<Entry>,
    next: usize,
    pub settings: Settings,
}

/// A thread without its stack: enough for lists with thousands of rows.
#[derive(Serialize)]
pub struct ThreadRow<'a> {
    name: &'a str,
    severity: Severity,
    state: State,
    raw_state: &'a str,
    native_id: &'a str,
    daemon: Option<bool>,
    cpu_ms: Option<f64>,
    allocated: Option<u64>,
    top: Option<&'a str>,
    waiting: Option<&'a Wait>,
    holds: usize,
    /// Set when the thread only waits for work.
    label: Option<&'static str>,
    /// Threads blocked on the locks this one holds, as the monitor tree shows them.
    waiters: usize,
    /// The same, directly or through other locks.
    waiters_total: usize,
    #[serde(rename = "virtual")]
    is_virtual: Option<bool>,
}

#[derive(Serialize)]
pub struct DumpView<'a> {
    id: usize,
    label: &'a str,
    path: &'a str,
    format: Format,
    time: &'a Option<String>,
    jvm: &'a str,
    cause: &'a Option<String>,
    info: &'a [(String, String)],
    arguments: &'a [String],
    limits: &'a [Limit],
    env: &'a [EnvVar],
    current_thread: Option<usize>,
    /// Only the user's patterns that some thread matches.
    patterns: Vec<PatternHit<'a>>,
    heap: &'a Option<Usage>,
    max_heap: Option<u64>,
    initial_heap: Option<u64>,
    soft_max_heap: Option<u64>,
    failed_allocation: &'a Option<FailedAllocation>,
    segments: &'a [Usage],
    native_memory: &'a [MemoryNode],
    gc_events: &'a [GcEvent],
    shows_synchronizers: bool,
    shows_states: bool,
    shows_locks: bool,
    omitted_threads: usize,
    threads: Vec<ThreadRow<'a>>,
    analysis: &'a Analysis,
}

#[derive(Serialize)]
pub struct PatternHit<'a> {
    name: &'a str,
    description: &'a str,
    threads: Vec<usize>,
}

#[derive(Serialize)]
pub struct ThreadView<'a> {
    #[serde(flatten)]
    thread: &'a Thread,
    severity: Severity,
    state_text: String,
    /// The thread exactly as the file shows it.
    source: String,
}

#[derive(Debug, Serialize)]
pub struct Failure {
    pub path: String,
    pub message: String,
    /// About the settings file, not about a dump the user tried to open.
    pub settings: bool,
}

impl Session {
    /// Opens files; one unreadable file does not stop the others.
    pub fn open(&mut self, paths: &[String]) -> Vec<Failure> {
        let mut failures = Vec::new();
        for path in paths {
            if self.entries.iter().any(|e| e.file == *path) {
                continue;
            }
            match std::fs::read(path) {
                Err(e) => failures.push(Failure { path: path.clone(), message: format!("Cannot read the file: {e}"), settings: false }),
                Ok(bytes) => self.add_file(path, bytes, &mut failures),
            }
        }
        failures
    }

    /// Adds every dump of a file or archive.
    fn add_file(&mut self, file: &str, bytes: Vec<u8>, failures: &mut Vec<Failure>) {
        let before = failures.len();
        let mut found = false;
        let mut room = MAX_LINES;
        let unpacked = archive::unpack(bytes, &mut |name, data| {
            let path = entry_path(file, name);
            match data {
                Ok(bytes) => found |= self.add(file, &path, &decode(&bytes), &mut room),
                Err(message) => failures.push(Failure { path, message, settings: false }),
            }
        });
        let message = match unpacked {
            Err(message) => message,
            Ok(()) if !found && failures.len() == before => "No Java thread dump found in this file. Open a javacore, the output of jstack or jcmd, or a log that contains one.".into(),
            Ok(()) => return,
        };
        failures.push(Failure { path: file.to_string(), message, settings: false });
    }

    fn add(&mut self, file: &str, path: &str, text: &str, room: &mut usize) -> bool {
        let dumps = parse_capped(path, text, room);
        let found = !dumps.is_empty();
        let text: Arc<str> = text.into();
        for dump in dumps {
            let analysis = analyze(&dump);
            self.entries.push(Entry { id: self.next, dump, analysis, file: file.to_string(), text: text.clone() });
            self.next += 1;
        }
        self.entries.sort_by_key(|e| (e.dump.at, e.id));
        found
    }

    pub fn close(&mut self, id: usize) {
        self.entries.retain(|e| e.id != id);
    }

    fn entry(&self, id: usize) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn dumps(&self) -> Vec<DumpView<'_>> {
        // Matched here and not in `analyze`, so that new settings apply to open dumps.
        let patterns: Vec<_> = self.settings.patterns.iter().map(|p| (p, p.lines())).collect();
        self.entries
            .iter()
            .map(|e| {
                let hits = patterns.iter().filter_map(|(p, lines)| {
                    let threads: Vec<usize> = e.dump.threads.iter().enumerate().filter(|(_, t)| settings::matches(lines, t)).map(|(i, _)| i).collect();
                    (!threads.is_empty()).then(|| PatternHit { name: &p.name, description: &p.description, threads })
                });
                view(e, hits.collect())
            })
            .collect()
    }

    /// Dumps and analyses in time order; every open dump when `ids` is empty.
    pub fn selection(&self, ids: &[usize]) -> Vec<(&Dump, &Analysis)> {
        self.entries.iter().filter(|e| ids.is_empty() || ids.contains(&e.id)).map(|e| (&e.dump, &e.analysis)).collect()
    }

    pub fn compare(&self, ids: &[usize]) -> Comparison {
        compare(&self.selection(ids))
    }

    pub fn thread(&self, id: usize, index: usize) -> Option<ThreadView<'_>> {
        let e = self.entry(id)?;
        let thread = e.dump.threads.get(index)?;
        let source = match thread.span {
            Some((from, to)) => e.text.get(from..to).unwrap_or_default().to_string(),
            None => {
                let (first, last) = thread.lines;
                e.text.lines().skip(first - 1).take(last + 1 - first).collect::<Vec<_>>().join("\n")
            }
        };
        Some(ThreadView { thread, state_text: thread.state_text(), severity: e.analysis.severity[index], source })
    }

    /// The flame graph of one dump, limited to `threads` when given.
    pub fn flame(&self, id: usize, threads: Option<&[usize]>) -> Option<Flame> {
        self.entry(id).map(|e| flame(&e.dump, threads))
    }

    /// Threads whose name, stack, or locks contain the text, ignoring case.
    pub fn search(&self, id: usize, query: &str) -> Vec<usize> {
        let query = query.to_lowercase();
        let hit = |s: &str| s.to_lowercase().contains(&query);
        let Some(e) = self.entry(id) else { return Vec::new() };
        let matches = |t: &Thread| {
            hit(&t.name)
                || hit(&t.native_id)
                || t.stack.iter().any(|l| hit(&l.text))
                || t.holds.iter().any(|l| hit(&l.id) || hit(&l.class))
        };
        e.dump.threads.iter().enumerate().filter(|(_, t)| matches(t)).map(|(i, _)| i).collect()
    }
}

fn view<'a>(e: &'a Entry, patterns: Vec<PatternHit<'a>>) -> DumpView<'a> {
    let d = &e.dump;
    let mut waits_for = vec![None; d.threads.len()];
    for m in &e.analysis.monitors {
        if let Some(owner) = m.owner.thread() {
            m.blocked.iter().for_each(|i| waits_for[*i] = Some(owner));
        }
    }
    let rows = d.threads.iter().zip(&e.analysis.severity).zip(waiter_counts(&waits_for));
    let threads = rows.map(|((t, severity), (waiters, waiters_total))| ThreadRow {
        name: &t.name,
        severity: *severity,
        state: t.state,
        raw_state: &t.raw_state,
        native_id: &t.native_id,
        daemon: t.daemon,
        cpu_ms: t.cpu_ms,
        allocated: t.allocated,
        top: t.top_method(),
        waiting: t.waiting.as_ref(),
        holds: t.holds.len(),
        // Others are stuck behind it, so it is not merely waiting for work.
        label: label(t, *severity).filter(|_| waiters == 0),
        waiters,
        waiters_total,
        is_virtual: t.is_virtual,
    });
    DumpView {
        id: e.id,
        label: &d.label,
        path: &d.path,
        format: d.format,
        time: &d.time,
        jvm: &d.jvm,
        cause: &d.cause,
        info: &d.info,
        arguments: &d.arguments,
        limits: &d.limits,
        env: &d.env,
        current_thread: d.current_thread,
        patterns,
        heap: &d.heap,
        max_heap: d.max_heap,
        initial_heap: d.initial_heap,
        soft_max_heap: d.soft_max_heap,
        failed_allocation: &d.failed_allocation,
        segments: &d.segments,
        native_memory: &d.native_memory,
        gc_events: &d.gc_events,
        shows_synchronizers: d.shows_synchronizers,
        shows_states: d.shows_states,
        shows_locks: d.shows_locks,
        omitted_threads: d.omitted_threads,
        threads: threads.collect(),
        analysis: &e.analysis,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> String {
        format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
    }

    #[test]
    fn opens_in_time_order_and_reports_failures() {
        let mut s = Session::default();
        let failures = s.open(&[fixture("openj9-2.txt"), fixture("DeadlockDemo.java"), fixture("missing.txt"), fixture("openj9-1.txt")]);
        assert_eq!(failures.len(), 2);
        assert_eq!(s.dumps().iter().map(|d| d.label).collect::<Vec<_>>(), ["openj9-1.txt", "openj9-2.txt"]);
        assert!(s.open(&[fixture("openj9-1.txt")]).is_empty());
        assert_eq!(s.dumps().len(), 2, "opening a file twice changes nothing");
        s.close(1);
        assert_eq!(s.dumps().len(), 1);
    }

    #[test]
    fn pools_and_requests_reach_the_interface() {
        let thread = |n| format!("\"WebContainer : {n}\" #{n} prio=5 tid=0x{n} nid=0x1 runnable\n   java.lang.Thread.State: RUNNABLE\n\tat app.Dao.load(Dao.java:1)\n\tat app.Shop.doGet(Shop.java:1)\n\tat javax.servlet.http.HttpServlet.service(HttpServlet.java:1)\n\n");
        let mut s = Session::default();
        assert!(s.add("x", "x", &format!("Full thread dump X (1):\n\n{}{}", thread(1), thread(2)), &mut { MAX_LINES }));
        let view = serde_json::to_value(s.dumps()).unwrap();
        assert_eq!(view[0]["analysis"]["pools"], serde_json::json!([{ "name": "WebContainer", "total": 2, "idle": 0, "blocked": 0, "other": 0, "busy": 2, "threads": [0, 1] }]));
        assert_eq!(view[0]["analysis"]["requests"], serde_json::json!([{ "label": "app.Shop", "is_method": false, "app": "app.Dao.load", "app_threads": 2, "threads": [0, 1] }]));
    }

    #[test]
    fn heap_sizes_and_failed_allocation_reach_the_interface() {
        let mut s = Session::default();
        assert!(s.add("x", "x", "0SECTION       TITLE subcomponent dump routine\n2CIUSERARG               -Xmx1k\n2CIUSERARG               -Xsoftmx512\n3STHSTTYPE     1:2:3:4 GMT j9mm.100 -   J9AllocateObject() returning NULL! 16 bytes requested for object of class 1 from memory space 'Flat' id=2\n3XMTHREADINFO      \"t\" J9VMThread:0x1, state:R, prio=5\n", &mut { MAX_LINES }));
        let view = serde_json::to_value(s.dumps()).unwrap();
        assert_eq!(view[0]["max_heap"], 1024);
        assert!(view[0]["initial_heap"].is_null());
        assert_eq!(view[0]["soft_max_heap"], 512);
        assert_eq!(view[0]["failed_allocation"], serde_json::json!({ "bytes": 16, "space": "Flat", "class": null }));
    }

    #[test]
    fn labels_and_waiter_counts_reach_the_interface() {
        let mut s = Session::default();
        s.open(&[fixture("hotspot21-l-1.txt")]);
        let view = serde_json::to_value(s.dumps()).unwrap();
        let threads = view[0]["threads"].as_array().unwrap();
        let row = |name: &str| threads.iter().find(|t| t["name"] == name).unwrap();
        for name in ["Reference Handler", "Finalizer", "Common-Cleaner", "Thread-0"] {
            assert_eq!(row(name)["label"], "IDLE", "{name}");
        }
        for name in ["main", "mailbox-consumer", "juc-a", "order-writer"] {
            assert!(row(name)["label"].is_null(), "{name}");
        }
        // The two deadlocked writers wait for each other; three readers queue on one of them.
        let counts = |name: &str| (row(name)["waiters"].as_u64().unwrap(), row(name)["waiters_total"].as_u64().unwrap());
        assert_eq!((counts("order-writer"), counts("stock-writer")), ((4, 4), (1, 4)));
        assert_eq!(row("main")["waiters_total"], 0);

        let mut s = Session::default();
        s.open(&[fixture("openj9-1.txt")]);
        let view = serde_json::to_value(s.dumps()).unwrap();
        let label = |name: &str| view[0]["threads"].as_array().unwrap().iter().find(|t| t["name"] == name).unwrap()["label"].clone();
        assert_eq!((label("Thread-0"), label("mailbox-consumer")), ("IDLE".into(), serde_json::Value::Null));
    }

    #[test]
    fn a_thread_that_others_wait_for_has_no_label() {
        let worker = "   java.lang.Thread.State: WAITING (parking)\n\tat jdk.internal.misc.Unsafe.park(Native Method)\n\tat java.util.concurrent.ThreadPoolExecutor.getTask(ThreadPoolExecutor.java:1)\n";
        let text = format!(
            "Full thread dump OpenJDK 64-Bit Server VM (21 mixed mode):\n\n\"holder\" #1 prio=5 tid=0x1 nid=0x1 waiting on condition\n{worker}\t- locked <0x9> (a java.lang.Object)\n\n\"free\" #2 prio=5 tid=0x2 nid=0x2 waiting on condition\n{worker}\n\"queued\" #3 prio=5 tid=0x3 nid=0x3 waiting for monitor entry\n   java.lang.Thread.State: BLOCKED\n\tat app.A.run(A.java:1)\n\t- waiting to lock <0x9> (a java.lang.Object)\n"
        );
        let mut s = Session::default();
        assert!(s.add("x", "x", &text, &mut { MAX_LINES }));
        let threads = &s.dumps()[0].threads;
        assert_eq!(threads.iter().map(|t| (t.waiters, t.label)).collect::<Vec<_>>(), [(1, None), (0, Some("IDLE")), (0, None)]);
    }

    #[test]
    fn new_dump_and_thread_fields_reach_the_interface() {
        let mut s = Session::default();
        s.open(&[fixture("openj9-1.txt")]);
        let view = serde_json::to_value(s.dumps()).unwrap();
        assert_eq!((&view[0]["shows_states"], &view[0]["shows_locks"], &view[0]["omitted_threads"]), (&true.into(), &true.into(), &0.into()));
        // Present as null, not left out: the interface tests `=== null`.
        assert_eq!(view[0]["threads"][0].get("virtual"), Some(&serde_json::Value::Null));
        let thread = serde_json::to_value(s.thread(0, 0)).unwrap();
        assert_eq!(thread.get("virtual"), Some(&serde_json::Value::Null));
        assert!(thread.get("span").is_none());

        s.entries[0].dump.threads[0].is_virtual = Some(true);
        s.entries[0].dump.threads[0].span = Some((0, 4));
        assert_eq!(serde_json::to_value(s.dumps()).unwrap()[0]["threads"][0]["virtual"], true);
        assert_eq!(s.thread(0, 0).unwrap().source, s.entries[0].text[..4]);
    }

    #[test]
    fn new_patterns_apply_to_open_dumps() {
        let mut s = Session::default();
        s.open(&[fixture("openj9-1.txt")]);
        assert!(s.dumps()[0].patterns.is_empty());
        let pattern = |name: &str, frames: &str| settings::Pattern { name: name.into(), frames: frames.into(), ..Default::default() };
        s.settings.patterns = vec![pattern("juc", "DeadlockDemo.nestedJuc"), pattern("none", "no.such.Frame")];
        let dumps = s.dumps();
        assert_eq!(dumps[0].patterns.len(), 1);
        assert_eq!((dumps[0].patterns[0].name, dumps[0].patterns[0].threads.len()), ("juc", 2));
    }

    #[test]
    fn finds_threads_by_stack_and_shows_their_source() {
        let mut s = Session::default();
        s.open(&[fixture("hotspot21-l-1.txt")]);
        let hits = s.search(0, "DEADLOCKDEMO.NESTEDJUC");
        assert_eq!(hits.len(), 2);
        let view = s.thread(0, hits[0]).unwrap();
        assert!(view.source.starts_with("\"juc-a\" #31"));
        assert!(view.source.ends_with("- <0x0000000718c22818> (a java.util.concurrent.locks.ReentrantLock$NonfairSync)"));
        assert!(s.thread(0, 999).is_none());
    }
}
