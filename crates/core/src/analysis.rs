//! What a single dump means: severity of each thread, lock contention, findings.

use crate::report::bytes;
use crate::server::{self, Pool, Request};
use crate::*;
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};

/// Severity of a thread, worst first. The same scale is used in every view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Deadlocked,
    /// Cannot continue until another thread releases a lock.
    Blocked,
    /// Waiting for work, a signal, or time.
    Waiting,
    Runnable,
    /// Has frames, but the dump gives no state.
    Unknown,
    /// Belongs to the JVM and runs no Java code.
    Internal,
}

#[derive(Debug, Clone, Serialize)]
pub struct Monitor {
    pub lock: Lock,
    pub owner: Owner,
    /// Threads that need the lock to continue.
    pub blocked: Vec<usize>,
    /// Threads in `Object.wait()` or parked on a condition; they do not contend.
    pub waiting: Vec<usize>,
    /// Every thread stuck because of this lock, directly or through other locks.
    pub behind: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Group {
    pub label: String,
    pub threads: Vec<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Critical,
    Warning,
    Note,
}

#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    pub level: Level,
    pub title: String,
    pub detail: String,
    /// What the reader should do next. Never empty, never contains text from the dump.
    pub advice: &'static str,
    pub threads: Vec<usize>,
    /// The one of `threads` that holds what the others need.
    pub holder: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GcRate {
    pub collections: usize,
    pub allocation_failures: usize,
    /// Time covered by the GC history, which only keeps recent events.
    pub seconds: f64,
}

impl GcRate {
    pub fn per_minute(&self, count: usize) -> Option<f64> {
        (self.seconds >= 1.0).then(|| count as f64 * 60.0 / self.seconds)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Analysis {
    /// One entry per thread of the dump.
    pub severity: Vec<Severity>,
    /// Each cycle in waiting order: every thread waits for the next one.
    pub deadlocks: Vec<Vec<usize>>,
    /// Most harmful first.
    pub monitors: Vec<Monitor>,
    pub methods: Vec<Group>,
    /// Threads with exactly the same stack; groups of one are left out.
    pub stacks: Vec<Group>,
    pub findings: Vec<Finding>,
    pub gc: Option<GcRate>,
    /// Largest first.
    pub pools: Vec<Pool>,
    /// Most threads first.
    pub requests: Vec<Request>,
}

pub fn analyze(dump: &Dump) -> Analysis {
    let deadlocks = cycles(dump);
    let severity = severities(dump, &deadlocks);
    let monitors = monitors(dump, &deadlocks);
    let gc = gc_rate(dump.gc_events.iter().rev());
    let pools = server::pools(dump, &severity);
    let mut findings = findings(dump, &deadlocks, &monitors);
    findings.extend(server::findings(dump, &severity, &pools));
    findings.sort_by_key(|f| f.level);
    Analysis {
        methods: groups(dump, 1, |t| t.top_method().map(str::to_string)),
        stacks: groups(dump, 2, |t| {
            let frames: Vec<&str> = t.frames().collect();
            (!frames.is_empty()).then(|| frames.join("\n"))
        }),
        severity,
        deadlocks,
        monitors,
        findings,
        gc,
        requests: server::requests(dump),
        pools,
    }
}

/// The thread this one needs before it can continue. `Object.wait()` needs a
/// signal, not the current owner of the monitor.
fn waits_for(dump: &Dump, thread: usize) -> Option<usize> {
    dump.threads[thread].waiting.as_ref().filter(|w| w.kind != WaitKind::Notify)?.owner.thread()
}

/// Someone else holds the lock this thread needs, even if the dump does not list that owner.
fn needs_held_lock(t: &Thread) -> bool {
    t.waiting.as_ref().is_some_and(|w| w.kind != WaitKind::Notify && matches!(w.owner, Owner::Thread(_) | Owner::Missing(_)))
}

/// Every thread waits for at most one other, so following the owners finds each cycle.
fn cycles(dump: &Dump) -> Vec<Vec<usize>> {
    let mut visited = vec![0usize; dump.threads.len()];
    let mut found = Vec::new();
    for start in 0..dump.threads.len() {
        let mut path = Vec::new();
        let mut next = Some(start);
        while let Some(i) = next {
            if visited[i] == start + 1 {
                let from = path.iter().position(|p| *p == i).unwrap();
                found.push(path[from..].to_vec());
                break;
            }
            if visited[i] != 0 {
                break;
            }
            visited[i] = start + 1;
            path.push(i);
            next = waits_for(dump, i);
        }
    }
    found
}

fn severities(dump: &Dump, deadlocks: &[Vec<usize>]) -> Vec<Severity> {
    let mut result: Vec<Severity> = dump
        .threads
        .iter()
        .map(|t| match t.state {
            _ if t.frames().next().is_none() => Severity::Internal,
            _ if needs_held_lock(t) => Severity::Blocked,
            State::Blocked => Severity::Blocked,
            State::Runnable => Severity::Runnable,
            State::Unknown => Severity::Unknown,
            _ => Severity::Waiting,
        })
        .collect();
    for i in deadlocks.iter().flatten() {
        result[*i] = Severity::Deadlocked;
    }
    result
}

fn monitors(dump: &Dump, deadlocks: &[Vec<usize>]) -> Vec<Monitor> {
    let mut index: HashMap<&Lock, usize> = HashMap::new();
    let mut found: Vec<Monitor> = Vec::new();
    let mut at = |lock| {
        *index.entry(lock).or_insert_with(|| {
            found.push(Monitor { lock: Lock::clone(lock), owner: Owner::Unknown, blocked: vec![], waiting: vec![], behind: 0 });
            found.len() - 1
        })
    };
    let mut owned = Vec::new();
    let mut queued = Vec::new();
    for (i, t) in dump.threads.iter().enumerate() {
        owned.extend(t.holds.iter().map(|lock| (at(lock), i)));
        if let Some(w) = &t.waiting {
            queued.push((at(&w.lock), i, w));
        }
    }
    // dump_to_file names a lock by class and identity hash, which two objects can share.
    let by_hash = dump.format == Format::DumpToFile;
    // Its threads are not read at one instant either, so blocked waiters can name different owners.
    let mut named: Vec<Option<Owner>> = vec![None; found.len()];
    let mut disputed = vec![false; found.len()];
    for (m, i, w) in queued {
        let monitor = &mut found[m];
        let blocked = w.kind == WaitKind::Enter || needs_held_lock(&dump.threads[i]);
        // What a blocked thread says about the owner wins over a thread in `Object.wait()`.
        if blocked || monitor.blocked.is_empty() {
            monitor.owner = w.owner.clone();
        }
        if by_hash && blocked && w.owner != Owner::Unknown {
            disputed[m] |= *named[m].get_or_insert_with(|| w.owner.clone()) != w.owner;
        }
        if blocked { &mut monitor.blocked } else { &mut monitor.waiting }.push(i);
    }
    let mut claimed: Vec<Option<usize>> = vec![None; found.len()];
    for (m, i) in owned {
        // The owner a parked thread gives by id is exact.
        let parked = |w: &usize| dump.threads[*w].waiting.as_ref().is_some_and(|w| w.kind == WaitKind::Park && w.owner.thread().is_some());
        if by_hash && found[m].blocked.first().is_some_and(parked) {
            continue;
        }
        let first = *claimed[m].get_or_insert(i);
        found[m].owner = if by_hash && first != i { Owner::Unknown } else { Owner::Thread(i) };
    }
    for (monitor, _) in found.iter_mut().zip(disputed).filter(|(_, disputed)| *disputed) {
        monitor.owner = Owner::Unknown;
    }
    set_behind(dump, deadlocks, &mut found);
    found.sort_by_key(|m| std::cmp::Reverse((m.behind, m.blocked.len(), m.waiting.len())));
    found
}

/// Counts the queue of each monitor without walking it once per monitor.
fn set_behind(dump: &Dump, deadlocks: &[Vec<usize>], monitors: &mut [Monitor]) {
    let next: Vec<Option<usize>> = (0..dump.threads.len()).map(|i| waits_for(dump, i)).collect();
    let counts = waiter_counts(&next);
    let circular: HashSet<usize> = deadlocks.iter().flatten().copied().collect();
    let mut waiters_of = None;
    for m in monitors {
        let Some(first) = m.blocked.first() else { continue };
        m.behind = if m.blocked.iter().any(|i| next[*i] != next[*first]) {
            // One blocked thread may then be behind another, so only a walk counts each once.
            reach(waiters_of.get_or_insert_with(|| waiters(dump)), &m.blocked).len()
        } else if let Some(i) = m.blocked.iter().find(|i| circular.contains(i)) {
            // A member of a circle already counts everyone in and behind it.
            counts[*i].1 + 1
        } else {
            m.blocked.iter().map(|i| counts[*i].1 + 1).sum()
        };
    }
}

/// For each thread, the threads that wait for it.
fn waiters(dump: &Dump) -> Vec<Vec<usize>> {
    let mut result = vec![Vec::new(); dump.threads.len()];
    for i in 0..dump.threads.len() {
        if let Some(owner) = waits_for(dump, i) {
            result[owner].push(i);
        }
    }
    result
}

/// `from` and every thread waiting for one of them, directly or not.
fn reach(waiters: &[Vec<usize>], from: &[usize]) -> Vec<usize> {
    let mut seen = HashSet::new();
    let mut queue = from.to_vec();
    let mut result = Vec::new();
    while let Some(i) = queue.pop() {
        if seen.insert(i) {
            result.push(i);
            queue.extend(&waiters[i]);
        }
    }
    result
}

/// `IDLE`, `LISTEN` or `KEEP-ALIVE` for a thread that only waits for work.
/// Conservative: the top frames decide, and an unknown stack stays unlabelled.
pub(crate) fn label(t: &Thread, severity: Severity) -> Option<&'static str> {
    if matches!(severity, Severity::Deadlocked | Severity::Blocked | Severity::Internal) {
        return None;
    }
    let frames: Vec<&str> = t.frames().map(method).collect();
    let top = *frames.first()?;
    // What is left once the frames of sleeping and parking are gone: who waits.
    let at = frames.iter().position(|f| !is_wait(f))?;
    let waiter = frames[at];

    // Selectors and `accept`.
    let selects = [".EPoll.wait", ".EPollArrayWrapper.epollWait", ".WEPoll.wait", "$SubSelector.poll0", ".KQueue.poll", ".KQueueArrayWrapper.kevent0", ".PollArrayWrapper.poll0", ".DevPollArrayWrapper.poll0"];
    let accepts = |f: &str| [".accept", ".accept0", ".socketAccept", ".timedAccept"].iter().any(|a| f.ends_with(a)) && (f.starts_with("sun.nio.ch.") || f.starts_with("java.net."));
    // `Net.poll` and `NioSocketImpl.park` also serve reads, so the caller decides.
    let polls = |f: &&str| matches!(*f, "sun.nio.ch.Net.poll" | "sun.nio.ch.NioSocketImpl.park");
    let selector = is_jdk(top) && selects.iter().any(|s| top.ends_with(s)) || top.starts_with("io.netty.channel.epoll.Native.epollWait");
    // Client I/O uses selectors too, so only a server's event loop, or the JDK alone, listens.
    let loops = ["io.netty.channel.nio.NioEventLoop.", "io.netty.channel.nio.NioIoHandler.", "io.netty.channel.epoll.EpollEventLoop.", "io.netty.channel.epoll.EpollIoHandler.", "org.apache.tomcat.util.net.NioEndpoint$Poller.", "org.eclipse.jetty.io.ManagedSelector", "org.xnio.nio.WorkerThread."];
    // `com.ibm.` counts as product code here: it also holds database and messaging clients.
    let under_select = |f: &&&str| !(is_jdk(f) && !f.starts_with("com.ibm.") || f.starts_with("io.netty.channel.epoll.Native.") || f.starts_with("io.netty.channel.nio.SelectedSelectionKeySetSelector."));
    let listens = selector && frames.iter().find(under_select).is_none_or(|f| loops.iter().any(|l| f.starts_with(l)));
    // The event loop of WebSphere's native asynchronous I/O.
    let aio = top.starts_with("com.ibm.io.async.AsyncLibrary.") && frames.iter().any(|f| f.ends_with(".runEventProcessingLoop"));
    if listens || aio || frames.iter().find(|f| !polls(f)).is_some_and(|f| accepts(f)) {
        return Some("LISTEN");
    }

    // An HTTP server blocked on the next request line of a connection it keeps open.
    let reads = ["java.net.SocketInputStream.socketRead0", "sun.nio.ch.SocketDispatcher.read0", "sun.nio.ch.FileDispatcherImpl.read0", "sun.nio.ch.Net.poll"].contains(&top);
    let plumbing = |f: &&str| is_jdk(f) || f.starts_with("org.apache.tomcat.util.net.") || f.contains("InputBuffer.") && (f.ends_with(".fill") || f.ends_with(".read"));
    let request_line = |f: &&str| f.starts_with("org.apache.coyote.") && f.ends_with("InputBuffer.parseRequestLine");
    if reads && frames.iter().find(|f| !plumbing(f)).is_some_and(request_line) {
        return Some("KEEP-ALIVE");
    }
    // The JDK's HTTP client, keeping idle connections.
    if matches!(waiter, "sun.net.www.http.KeepAliveCache.run" | "sun.net.www.http.KeepAliveStreamCleaner.run") {
        return Some("KEEP-ALIVE");
    }

    // A worker in `getTask` waits for tasks if only the JDK and the pool's queue sit above it,
    // and it is not stuck taking the queue's own lock.
    let worker = frames.iter().position(|f| f.ends_with(".ThreadPoolExecutor.getTask")).is_some_and(|n| {
        frames[..n].iter().all(|f| {
            let (class, name) = f.rsplit_once('.').unwrap_or(("", f));
            let locks = class.starts_with("java.util.concurrent.locks.Reentrant") && name.starts_with("lock");
            !locks && (is_jdk(f) && !f.starts_with("com.ibm.") || class.ends_with("Queue"))
        })
    });
    let idle = worker
        || top == "java.lang.ref.Reference.waitForReferencePendingList"
        || matches!(waiter, "java.util.concurrent.ForkJoinPool.awaitWork" | "java.util.TimerThread.mainLoop" | "jdk.internal.ref.CleanerImpl.run" | "java.lang.ref.Finalizer$FinalizerThread.run")
        // The reference handler of Java 8 and older.
        || at > 0 && (waiter.starts_with("java.lang.ref.Reference.") || waiter.starts_with("java.lang.ref.Reference$"))
        // The thread pools of WebSphere, traditional and Liberty.
        || at > 0 && ["com.ibm.ws.util.BoundedBuffer", "com.ibm.ws.threading.internal.BoundedBuffer"].iter().any(|b| waiter.starts_with(b)) && frames[at..].iter().take(3).any(|f| f.ends_with(".BoundedBuffer.take") || f.ends_with(".BoundedBuffer.poll"));
    idle.then_some("IDLE")
}

/// A frame of the JDK that only sleeps, waits or parks.
fn is_wait(method: &str) -> bool {
    ["java.lang.Object.wait", "java.lang.Thread.sleep", "jdk.internal.misc.Unsafe.park", "sun.misc.Unsafe.park", "java.util.concurrent.locks.", "java.lang.ref.ReferenceQueue.", "java.lang.ref.NativeReferenceQueue.", "java.util.concurrent.ForkJoinPool.managedBlock", "java.util.concurrent.ForkJoinPool.unmanagedBlock"]
        .iter()
        .any(|p| method.starts_with(p))
}

/// For each thread, how many wait for it directly and in total. `next[i]` is the
/// thread `i` waits for. Each thread counts once, and never for itself. Linear.
pub(crate) fn waiter_counts(next: &[Option<usize>]) -> Vec<(usize, usize)> {
    let next: Vec<Option<usize>> = next.iter().enumerate().map(|(i, n)| n.filter(|o| *o != i)).collect();
    let mut counts = vec![(0, 0); next.len()];
    for o in next.iter().flatten() {
        counts[*o].0 += 1;
    }
    // Leaves first: a thread is done once all its direct waiters are.
    let mut pending: Vec<usize> = counts.iter().map(|c| c.0).collect();
    let mut ready: Vec<usize> = (0..next.len()).filter(|i| pending[*i] == 0).collect();
    while let Some(i) = ready.pop() {
        if let Some(o) = next[i] {
            counts[o].1 += counts[i].1 + 1;
            pending[o] -= 1;
            if pending[o] == 0 {
                ready.push(o);
            }
        }
    }
    // What is left are circles: each member has everyone in the circle and behind it.
    for start in 0..next.len() {
        if pending[start] == 0 {
            continue;
        }
        let mut circle = Vec::new();
        let mut i = start;
        while pending[i] != 0 {
            pending[i] = 0;
            circle.push(i);
            i = next[i].unwrap_or(start);
        }
        let all: usize = circle.iter().map(|i| counts[*i].1 + 1).sum();
        for i in circle {
            counts[i].1 = all - 1;
        }
    }
    counts
}

fn groups(dump: &Dump, min: usize, key: impl Fn(&Thread) -> Option<String>) -> Vec<Group> {
    let mut found: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, t) in dump.threads.iter().enumerate() {
        if let Some(key) = key(t) {
            found.entry(key).or_default().push(i);
        }
    }
    let mut groups: Vec<Group> = found.into_iter().filter(|g| g.1.len() >= min).map(|(label, threads)| Group { label, threads }).collect();
    groups.sort_by_key(|g| std::cmp::Reverse(g.threads.len()));
    groups
}

/// Counts collections over the time the events cover, oldest event first.
pub(crate) fn gc_rate<'a>(events: impl Iterator<Item = &'a GcEvent>) -> Option<GcRate> {
    const DAY: i64 = 86_400_000;
    let mut rate = GcRate { collections: 0, allocation_failures: 0, seconds: 0.0 };
    let mut last: Option<i64> = None;
    let mut elapsed = 0;
    for event in events {
        // SystemGC wraps the GlobalGC it causes.
        if event.text.split(':').next().is_some_and(|m| m.ends_with("GC start") && m != "SystemGC start") {
            rate.collections += 1;
        }
        if event.text.starts_with("Allocation failure start") {
            rate.allocation_failures += 1;
        }
        // Events carry no date, so a step back in time means midnight.
        elapsed += last.map_or(0, |l| (event.at - l).rem_euclid(DAY));
        last = Some(event.at);
    }
    rate.seconds = elapsed as f64 / 1000.0;
    last.map(|_| rate)
}

/// `1 thread`, `2 threads`
pub(crate) fn count(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

/// `ReentrantLock` for `java.util.concurrent.locks.ReentrantLock$NonfairSync`
pub(crate) fn short(class: &str) -> &str {
    let name = class.rsplit('.').next().unwrap_or(class);
    name.strip_suffix("$NonfairSync").or_else(|| name.strip_suffix("$FairSync")).unwrap_or(name)
}

/// The first method outside the JDK, which says more than `Thread.sleep`.
fn application_method(t: &Thread) -> Option<&str> {
    t.frames().find(|f| !is_jdk(f)).map(method).or_else(|| t.top_method())
}

pub(crate) fn is_jdk(frame: &str) -> bool {
    ["java.", "javax.", "jdk.", "sun.", "com.sun.", "com.ibm.", "openj9."].iter().any(|p| frame.starts_with(p))
}

fn findings(dump: &Dump, deadlocks: &[Vec<usize>], monitors: &[Monitor]) -> Vec<Finding> {
    let mut found = Vec::new();
    let mut add = |level, holder, title: String, detail: String, advice, threads| found.push(Finding { level, holder, title, detail, advice, threads });
    let name = |i: usize| dump.threads[i].name.as_str();
    let waiters = waiters(dump);

    for cycle in deadlocks {
        let steps: Vec<String> = cycle
            .iter()
            .map(|i| {
                let w = dump.threads[*i].waiting.as_ref().unwrap();
                format!("{} needs {}, held by {}", name(*i), short(&w.lock.class), name(w.owner.thread().unwrap()))
            })
            .collect();
        let behind = reach(&waiters, cycle).len() - cycle.len();
        let queue = match behind {
            0 => String::new(),
            n => format!(" {} stuck behind them.", if n == 1 { "1 more thread is".into() } else { format!("{n} more threads are") }),
        };
        let title = format!("Deadlock: {} wait for each other", count(cycle.len(), "thread"));
        let waits = || cycle.iter().filter_map(|i| dump.threads[*i].waiting.as_ref());
        let advice = if waits().any(|w| w.lock.class.contains("ClassInitializationLock")) {
            "Usually only a restart ends this. At least one thread waits for another to finish initializing a class. To stop it coming back, remove circular dependencies between static initializers, and do not take locks inside a static initializer that other threads can hold while they use the class."
        } else if waits().all(|w| w.kind == WaitKind::Park) {
            // `lockInterruptibly` waits can be interrupted, so say nothing about that.
            "Usually only a restart ends this. To stop it coming back, make every thread take these locks in the same order, or use tryLock with a timeout."
        } else {
            "Usually only a restart ends this: a thread waiting for a synchronized lock cannot be interrupted. To stop it coming back, make every thread take these locks in the same order, or replace synchronized with ReentrantLock and use tryLock with a timeout."
        };
        let confirm = if dump.format == Format::DumpToFile { " This dump is not taken at one instant: take a second one to confirm the deadlock." } else { "" };
        add(Level::Critical, None, title, format!("{}.{queue}{confirm}", steps.join("; ")), advice, cycle.clone());
    }
    // The JVM can see cycles that the thread list does not explain.
    if dump.jvm_deadlocks.len() > deadlocks.len() {
        for names in &dump.jvm_deadlocks {
            let threads: Vec<usize> = names.iter().filter_map(|n| dump.unique_name(n)).collect();
            if !deadlocks.iter().any(|c| threads.iter().any(|t| c.contains(t))) {
                let advice = match dump.format {
                    Format::HotSpot => "Search the dump file for \"Java-level deadlock\": that section names each lock and the thread that holds it. Then make these threads take the locks in the same order.",
                    Format::DumpToFile => "Take a second dump to confirm it. Then make these threads take the locks in the same order.",
                    Format::Javacore => "Search the dump file for \"Deadlock detected\": that section names each lock and the thread that holds it. Then make these threads take the locks in the same order.",
                };
                add(Level::Critical, None, format!("The JVM reports a deadlock of {}", count(names.len(), "thread")), names.join(", "), advice, threads);
            }
        }
    }
    if let Some(cause) = &dump.cause {
        if cause.contains("OutOfMemoryError") {
            let mut detail = cause.clone();
            if let Some(failed) = dump.failed_allocation.as_ref().filter(|_| is_heap_exhaustion(cause)) {
                let of = failed.class.as_ref().map_or(String::new(), |c| format!(" for class {c}"));
                detail += &format!(". Last failed allocation in the trace history: {}{of} from memory space '{}'.", bytes(failed.bytes), failed.space);
            }
            add(Level::Critical, None, "The JVM ran out of memory".into(), detail, memory_advice(cause), vec![]);
        } else if cause.contains("\"gpf\"") || cause.contains("\"abort\"") {
            let advice = if cause.contains("\"gpf\"") {
                "Open the GPINFO section of the javacore and find the failing module. If it is a native library or a driver, update it or report the crash to its vendor. If it belongs to the JVM, install the latest update and, if it happens again, send the javacore and the core dump to the JVM vendor."
            } else {
                "An abort can come from native code, from the JVM itself, or from a signal sent by another process. Check the error output of the process just before the time of this dump, and the native stack under \"Current thread\" in the javacore if there is one. Keep the core dump."
            };
            add(Level::Critical, None, "The JVM crashed".into(), cause.clone(), advice, dump.current_thread.into_iter().collect());
        }
    }

    // Threads that hold others back while not waiting for anyone themselves.
    let mut roots: Vec<(usize, Vec<usize>)> = (0..dump.threads.len())
        .filter(|i| !waiters[*i].is_empty() && waits_for(dump, *i).is_none())
        .map(|i| (i, reach(&waiters, &waiters[i])))
        .collect();
    roots.sort_by_key(|r| std::cmp::Reverse(r.1.len()));
    for (i, stuck) in roots {
        let t = &dump.threads[i];
        let doing = application_method(t).map_or("It shows no Java stack.".into(), |m| format!("It is {} in {m}.", describe(t.state)));
        let mut threads = vec![i];
        threads.extend(&stuck);
        add(Level::Warning, Some(i), format!("{} holds back {}", t.name, count(stuck.len(), "thread")), doing, holder_advice(t), threads);
    }
    for m in monitors.iter().filter(|m| !m.blocked.is_empty()) {
        let (detail, advice) = match &m.owner {
            Owner::Thread(_) => continue,
            Owner::Missing(who) => (
                format!("The dump gives the owner as {who}, which matches no single thread in its list."),
                "Search the dump file for that owner. If it is an address, search for the part after 0x and ignore case: the file may pad it with zeros. If it appears only as the owner of a lock, take two more dumps a few seconds apart and check whether the same threads are still blocked.",
            ),
            Owner::Unowned => (
                "The dump shows this lock without an owner.".into(),
                "The lock may have been released just before the dump. Take two more dumps a few seconds apart and check whether the same threads are still blocked.",
            ),
            Owner::Unknown if dump.format == Format::DumpToFile && m.blocked.iter().any(|i| needs_held_lock(&dump.threads[*i])) => (
                "Threads waiting for this lock name different owners, because they were not read at one instant.".into(),
                "Take two more dumps a few seconds apart and check whether the same threads are still blocked.",
            ),
            Owner::Unknown => (
                "The dump does not say who holds this lock.".into(),
                "The lock may have just been released, or its owner may be missing from the dump, such as a virtual thread. Take two more dumps a few seconds apart and check whether the same threads are still blocked.",
            ),
        };
        let title = format!("No visible owner for {}, needed by {}", short(&m.lock.class), count(m.blocked.len(), "thread"));
        add(Level::Warning, None, title, detail, advice, m.blocked.clone());
    }
    // After a heap OutOfMemoryError, "not yet a problem" would contradict that finding.
    let heap_ran_out = dump.cause.as_ref().is_some_and(|c| c.contains("OutOfMemoryError") && is_heap_exhaustion(c));
    if let Some(heap) = dump.heap.as_ref().filter(|_| !heap_ran_out) {
        // The committed size stands in when the dump does not give the maximum.
        let soft = dump.soft_max_heap.filter(|soft| dump.max_heap.is_none_or(|max| *soft < max));
        let known = soft.map(|n| ("soft maximum heap (-Xsoftmx)", n)).or(dump.max_heap.map(|n| ("maximum heap (-Xmx)", n)));
        let limit = known.map_or(heap.total, |k| k.1);
        if limit > 0 && u128::from(heap.used) * 10 >= u128::from(limit) * 9 {
            let title = format!("Java heap is {}% full", percent(heap.used, limit));
            let (detail, advice) = match known {
                Some((option, n)) => (
                    format!("Measured against the {option} of {}.", bytes(n)),
                    "The heap cannot grow much further. Part of it may be garbage, so check in the GC log how much stays in use after a full collection. If that stays close to the limit, take a heap dump to see what fills it, and raise the limit only if the application needs that much.",
                ),
                None => (
                    "Measured against the memory committed now, not against -Xmx.".into(),
                    "This is not yet a problem by itself: the heap may still be able to grow, and part of it may be garbage. Compare the committed size with the maximum heap size (-Xmx), and check in the GC log how much stays in use after a full collection. If that stays close to the maximum, take a heap dump to see what fills it.",
                ),
            };
            add(Level::Warning, None, title, detail, advice, vec![]);
        }
    }

    if !dump.shows_synchronizers {
        let threads: Vec<usize> = (0..dump.threads.len())
            .filter(|i| dump.threads[*i].waiting.as_ref().is_some_and(|w| w.owner == Owner::Unknown && w.lock.class.ends_with("Sync")))
            .collect();
        if !threads.is_empty() {
            let title = format!("Unknown lock owner for {} waiting on java.util.concurrent", count(threads.len(), "thread"));
            let advice = "Take the next dump with jcmd <pid> Thread.print -l. It names the thread that holds a ReentrantLock or a write lock. Semaphores, latches, and read locks have no single owner to show.";
            add(Level::Note, None, title, "This dump does not list the owners of java.util.concurrent locks.".into(), advice, threads);
        }
    }
    let old = ["J2RE 5", "J2RE 1.5", "J2RE 6", "JRE 1.6"].iter().any(|v| dump.jvm.contains(v));
    if dump.format == Format::Javacore && old {
        let detail = "Old IBM JVMs pause threads before writing the javacore and print CW for threads that were running.";
        let advice = "Judge these threads by their stack, not by their state. Take several javacores a few seconds apart to see which threads move.";
        add(Level::Note, None, "Waiting threads may have been running".into(), detail.into(), advice, vec![]);
    }
    // What the dump cannot show, so that silence is not read as health.
    let missing = match (dump.shows_states, dump.shows_locks) {
        (true, true) => None,
        (false, true) => Some(("thread states", "A thread without a state may be running or blocked.")),
        (true, false) => Some(("locks", "Deadlocks and lock contention cannot be seen in it.")),
        (false, false) => Some(("thread states or locks", "Deadlocks and lock contention cannot be seen in it, and a thread may be running or blocked.")),
    };
    if let Some((what, detail)) = missing {
        let advice = "Also take a dump with jcmd <pid> Thread.print -l. It shows states and locks, but only for platform threads.";
        add(Level::Note, None, format!("This dump gives no {what}"), detail.into(), advice, vec![]);
    }
    if dump.format == Format::DumpToFile {
        let detail = "The JVM keeps running while it writes a dump_to_file, so two stacks may show different moments.";
        let advice = "Take two or more dumps a few seconds apart and trust what stays the same.";
        add(Level::Note, None, "Threads are not captured at one instant".into(), detail.into(), advice, vec![]);
    }
    if dump.omitted_threads > 0 {
        let title = format!("{} not shown", count(dump.omitted_threads, "thread"));
        let detail = "Every number and finding here leaves them out.";
        let advice = "Check the dump file for threads that are cut off or damaged. A very large file is only read in part, and virtual threads that the JVM does not list are only counted.";
        add(Level::Note, None, title, detail.into(), advice, vec![]);
    }
    found
}

fn is_heap_exhaustion(cause: &str) -> bool {
    let cause = cause.to_lowercase();
    cause.contains("java heap space") || cause.contains("gc overhead limit exceeded")
}

fn memory_advice(cause: &str) -> &'static str {
    let cause = cause.to_lowercase();
    if is_heap_exhaustion(&cause) {
        "Find what fills the heap before you raise -Xmx. By default these JVMs also write a heap dump next to the javacore (heapdump.*.phd). Eclipse Memory Analyzer opens it with the DTFJ plugin and shows which objects retain the most memory."
    } else if cause.contains("create a thread") {
        "The JVM could not start a new thread. Raising -Xmx does not help and can leave less memory for threads. Check how many threads this dump lists and whether one pool keeps growing, then check the process, user, and container limits on threads and memory."
    } else if cause.contains("native memory") {
        "This is memory outside the Java heap. Raising -Xmx does not help and can make it worse. Compare the native memory figures with an earlier javacore to see which category grows, and check the memory limit of the process or container."
    } else {
        "Read the full OutOfMemoryError message in the application log: it says which memory ran out. Do not raise -Xmx before you know that it was the Java heap."
    }
}

/// What to do about a thread that others wait for.
fn holder_advice(t: &Thread) -> &'static str {
    const UNCLEAR: &str = "The dump does not show why it keeps the lock. Take two more dumps a few seconds apart to see whether the same threads are still blocked.";
    if t.frames().next().is_none() {
        return UNCLEAR;
    }
    match if needs_held_lock(t) { State::Blocked } else { t.state } {
        State::Runnable => "Take two more dumps a few seconds apart. If its stack does not change, it may be in a loop or a slow native call such as I/O. If it does change, shorten the work it does while it holds the lock.",
        State::Sleeping => "It sleeps while other threads wait for it. Move the sleep out of the locked code or the static initializer.",
        State::Waiting | State::Parked => "The dump shows it in a waiting state while it holds the lock. If its stack shows what it waits for, move that wait outside the locked code or give it a timeout. If the stack shows no wait, take two more dumps a few seconds apart to see whether it moves.",
        State::Blocked => "It needs another lock, and the dump does not link that lock to one of its threads. Find out who holds it first: this thread is only the visible end of the queue.",
        State::Suspended | State::Terminated | State::Unknown => UNCLEAR,
    }
}

pub(crate) fn h_percent(usage: &Usage) -> u64 {
    percent(usage.used, usage.total)
}

/// `total` must not be zero. The numbers come from the dump, so the product may not fit in 64 bits.
fn percent(used: u64, total: u64) -> u64 {
    u64::try_from(u128::from(used) * 100 / u128::from(total)).unwrap_or(u64::MAX)
}

fn describe(state: State) -> &'static str {
    match state {
        State::Runnable => "running",
        State::Blocked => "blocked",
        State::Sleeping => "sleeping",
        State::Suspended => "suspended",
        State::Waiting | State::Parked => "waiting",
        State::Terminated | State::Unknown => "in an unknown state",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labelled(frames: &[&str], severity: Severity) -> Option<&'static str> {
        let mut t = Thread::new("t".into(), 1);
        t.stack = frames.iter().map(|f| StackLine { kind: LineKind::Frame, text: format!("{f}(X.java:1)") }).collect();
        label(&t, severity)
    }

    #[test]
    fn labels_threads_that_only_wait_for_work() {
        let cases: &[(&str, &[&str])] = &[
            ("IDLE", &["jdk.internal.misc.Unsafe.park", "java.util.concurrent.locks.LockSupport.park", "java.util.concurrent.ForkJoinPool.managedBlock", "java.util.concurrent.LinkedBlockingQueue.take", "java.util.concurrent.ThreadPoolExecutor.getTask"]),
            ("IDLE", &["sun.misc.Unsafe.park", "org.apache.tomcat.util.threads.TaskQueue.take", "org.apache.tomcat.util.threads.ThreadPoolExecutor.getTask"]),
            ("IDLE", &["jdk.internal.misc.Unsafe.park", "java.util.concurrent.ForkJoinPool.awaitWork"]),
            ("IDLE", &["java.lang.ref.Reference.waitForReferencePendingList"]),
            ("IDLE", &["java.lang.Object.wait", "java.lang.Object.wait", "java.util.TimerThread.mainLoop"]),
            ("IDLE", &["java.lang.Object.wait", "java.lang.ref.ReferenceQueue.remove", "java.lang.ref.Finalizer$FinalizerThread.run"]),
            ("IDLE", &["java.lang.Object.wait", "com.ibm.ws.util.BoundedBuffer.waitGet_", "com.ibm.ws.util.BoundedBuffer.take"]),
            ("LISTEN", &["sun.nio.ch.Net.accept", "sun.nio.ch.NioSocketImpl.accept"]),
            ("LISTEN", &["sun.nio.ch.Net.poll", "sun.nio.ch.NioSocketImpl.park", "sun.nio.ch.NioSocketImpl.park", "sun.nio.ch.NioSocketImpl.timedAccept"]),
            ("LISTEN", &["java.net.PlainSocketImpl.socketAccept"]),
            ("LISTEN", &["sun.nio.ch.WindowsSelectorImpl$SubSelector.poll0"]),
            ("LISTEN", &["sun.nio.ch.EPoll.wait", "sun.nio.ch.SelectorImpl.select", "io.netty.channel.nio.SelectedSelectionKeySetSelector.select", "io.netty.channel.nio.NioEventLoop.select"]),
            ("LISTEN", &["io.netty.channel.epoll.Native.epollWait0", "io.netty.channel.epoll.Native.epollWait", "io.netty.channel.epoll.EpollEventLoop.run"]),
            ("LISTEN", &["sun.nio.ch.EPoll.wait", "sun.nio.ch.SelectorImpl.select", "org.apache.tomcat.util.net.NioEndpoint$Poller.run"]),
            ("KEEP-ALIVE", &["java.net.SocketInputStream.socketRead0", "java.net.SocketInputStream.read", "org.apache.coyote.http11.InternalInputBuffer.fill", "org.apache.coyote.http11.InternalInputBuffer.parseRequestLine", "org.apache.coyote.http11.Http11Processor.process"]),
            ("KEEP-ALIVE", &["java.lang.Thread.sleep", "sun.net.www.http.KeepAliveCache.run"]),
            ("KEEP-ALIVE", &["java.lang.Object.wait", "sun.net.www.http.KeepAliveStreamCleaner.run"]),
        ];
        for (expected, frames) in cases {
            assert_eq!(labelled(frames, Severity::Waiting), Some(*expected), "{frames:?}");
            assert_eq!(labelled(frames, Severity::Blocked), None);
            assert_eq!(labelled(frames, Severity::Deadlocked), None);
        }
    }

    #[test]
    fn leaves_other_waits_unlabelled() {
        let cases: &[&[&str]] = &[
            // A JDBC read inside a servlet.
            &["java.net.SocketInputStream.socketRead0", "com.ibm.db2.jcc.t4.z.b", "app.Dao.load", "org.apache.coyote.http11.Http11Processor.process"],
            // A timer task that sleeps.
            &["java.lang.Thread.sleep", "app.Job.run", "java.util.TimerThread.mainLoop"],
            &["java.util.function.Consumer.accept", "app.Main.run"],
            &["app.Visitor.accept"],
            &["java.net.SocketInputStream.socketRead0", "app.Client.read"],
            &["sun.nio.ch.Net.poll", "sun.nio.ch.NioSocketImpl.park", "sun.nio.ch.NioSocketImpl.implRead"],
            // Client I/O through a selector on a request thread.
            &["sun.nio.ch.EPoll.wait", "sun.nio.ch.EPollSelectorImpl.doSelect", "sun.nio.ch.SelectorImpl.select", "app.Client.call", "org.apache.coyote.http11.Http11Processor.process"],
            &["sun.nio.ch.WindowsSelectorImpl$SubSelector.poll0", "sun.nio.ch.SelectorImpl.select", "com.ibm.db2.jcc.t4.z.b"],
            // Application code, or a lock acquire, inside `getTask`.
            &["jdk.internal.misc.Unsafe.park", "app.Hook.await", "java.util.concurrent.ThreadPoolExecutor.getTask"],
            &["jdk.internal.misc.Unsafe.park", "java.util.concurrent.locks.AbstractQueuedSynchronizer.acquire", "java.util.concurrent.locks.ReentrantLock$Sync.lockInterruptibly", "java.util.concurrent.locks.ReentrantLock.lockInterruptibly", "java.util.concurrent.LinkedBlockingQueue.take", "java.util.concurrent.ThreadPoolExecutor.getTask"],
            &["java.lang.Object.wait", "app.Mailbox.receive"],
            &["jdk.internal.misc.Unsafe.park", "java.util.concurrent.LinkedBlockingQueue.take", "app.Consumer.run"],
            &[],
        ];
        for frames in cases {
            assert_eq!(labelled(frames, Severity::Waiting), None, "{frames:?}");
        }
    }

    #[test]
    fn labels_idle_websphere_workers() {
        let traditional: &[&str] = &["java.lang.Object.wait", "com.ibm.ws.util.BoundedBuffer.waitGet_", "com.ibm.ws.util.BoundedBuffer.take", "com.ibm.ws.util.ThreadPool.getTask", "com.ibm.ws.util.ThreadPool$Worker.run"];
        let liberty: &[&str] = &["sun.misc.Unsafe.park", "java.util.concurrent.locks.LockSupport.park", "com.ibm.ws.threading.internal.BoundedBuffer$GetQueueLock.await", "com.ibm.ws.threading.internal.BoundedBuffer.waitGet_", "com.ibm.ws.threading.internal.BoundedBuffer.take", "java.util.concurrent.ThreadPoolExecutor.getTask", "java.util.concurrent.ThreadPoolExecutor.runWorker"];
        for frames in [traditional, liberty] {
            assert_eq!(labelled(frames, Severity::Waiting), Some("IDLE"), "{frames:?}");
        }
        assert_eq!(labelled(&["java.lang.Object.wait", "com.ibm.ws.threading.internal.BoundedBuffer.put", "app.Main.run"], Severity::Waiting), None);
    }

    #[test]
    fn labels_the_websphere_event_loop() {
        let top = "com.ibm.io.async.AsyncLibrary.aio_getioev2";
        let frames = [top, "com.ibm.io.async.ResultHandler.runEventProcessingLoop", "com.ibm.io.async.ResultHandler$2.run"];
        assert_eq!(labelled(&frames, Severity::Runnable), Some("LISTEN"));
        assert_eq!(labelled(&[top, "app.Main.run"], Severity::Runnable), None);
    }

    #[test]
    fn counts_each_waiter_once() {
        // A chain 2 -> 1 -> 0, and 3 -> 0.
        assert_eq!(waiter_counts(&[None, Some(0), Some(1), Some(0)]), [(2, 3), (1, 1), (0, 0), (0, 0)]);
        // A circle of 0 and 1 with 2 -> 1 behind it, and a thread waiting for itself.
        assert_eq!(waiter_counts(&[Some(1), Some(0), Some(1), Some(3)]), [(1, 2), (2, 2), (0, 0), (0, 0)]);
        let chain: Vec<Option<usize>> = (0..100_000usize).map(|i| i.checked_sub(1)).collect();
        assert_eq!(waiter_counts(&chain)[0], (1, 99_999));
    }
}
