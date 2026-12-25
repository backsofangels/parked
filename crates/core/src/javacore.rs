//! IBM and OpenJ9 javacores. Every line starts with a tag such as `3XMTHREADINFO`.

use crate::*;

/// A thread waiting for a lock, as listed in the LOCKS section.
struct Queued {
    thread: String,
    lock: Lock,
    kind: WaitKind,
}

#[derive(Default)]
struct Locks {
    current: Option<Lock>,
    /// Lock and the VM address of its owner.
    owned: Vec<(Lock, String)>,
    queued: Vec<Queued>,
}

#[cfg(test)]
fn parse(path: &str, text: &str) -> Vec<Dump> {
    parse_capped(path, text, &mut { MAX_LINES })
}

pub(crate) fn parse_capped(path: &str, text: &str, room: &mut usize) -> Vec<Dump> {
    // Set while the lines of a thread over the cap go by.
    let mut skipping = false;
    let mut dumps: Vec<Dump> = Vec::new();
    let mut locks = Locks::default();
    let mut deadlock_open = false;
    let mut classes: Option<u64> = None;
    // Address of the class of the failed allocation, until the class list names it.
    let mut wanted: Option<String> = None;

    for (n, line) in text.lines().enumerate() {
        let line = line.trim_end();
        let (tag, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        if tag == "0SECTION" && rest.starts_with("TITLE") {
            if let Some(dump) = dumps.last_mut() {
                finish(dump, std::mem::take(&mut locks), classes.take());
            }
            dumps.push(Dump::new(Format::Javacore, path));
            wanted = None;
            continue;
        }
        let Some(dump) = dumps.last_mut() else { continue };
        match tag {
            "1TISIGINFO" => {
                let cause = rest.trim_end_matches(" received").replace(" Detail \"\"", "");
                dump.cause = Some(cause.strip_prefix("Dump Event ").unwrap_or(&cause).to_string());
            }
            "1TIDATETIME" => {
                if let Some((shown, at)) = parse_time(rest) {
                    (dump.time, dump.at) = (Some(shown), Some(at));
                }
            }
            "1CIJAVAVERSION" => dump.jvm = rest.to_string(),
            "1CIUSERARGS" | "1CIENVVARS" | "1CIUSERLIMITS" | "1CISYSINFO" | "1CICPUINFO" | "1CIIGNOREDARGS" => {}
            "2CIUSERARG" => dump.arguments.push(rest.to_string()),
            "2CIENVVAR" => dump.env.extend(rest.split_once('=').map(|(name, value)| EnvVar { name: name.to_string(), value: value.to_string() })),
            "2CIUSERLIMIT" => dump.limits.extend(limit(rest)),
            // Why there are no limits, or why one of them is missing.
            "2CIULIMITERR" => info(dump, "User limits", rest),
            // One line per class loader.
            "3CLNMBRLOADEDCL" => {
                if let Some(n) = rest.rsplit(' ').next().and_then(|n| n.parse::<u64>().ok()) {
                    classes = Some(classes.unwrap_or(0).saturating_add(n));
                }
            }
            // The current thread comes first, between these two headings.
            "1XMCURTHDINFO" => {
                if dump.threads.is_empty() {
                    dump.current_thread = Some(0);
                }
            }
            "1XMTHDINFO" => {
                if dump.threads.is_empty() {
                    dump.current_thread = None;
                }
            }
            "2XHOSLEVEL" => info(dump, "Operating system", rest.split_once(": ").map_or(rest, |r| r.1)),
            "3XHNUMCPUS" => info(dump, "Processors", rest.split_once(": ").map_or(rest, |r| r.1)),
            "1CICMDLINE" => info(dump, "Command line", rest),
            "1CIPRODUCT" => info(dump, "Product", rest),
            "1CIJ9VMTAG" => info(dump, "OpenJ9 release", rest),
            "1CIJITMODES" => info(dump, "JIT", rest),
            "1CISYSCP" => info(dump, "System classpath", rest.trim_start_matches("Sys Classpath:")),
            "1CIPROCESSID" | "1CISTARTTIME" | "1CIJAVAHOMEDIR" | "1CICONTINFO" => {
                if let Some((key, value)) = rest.split_once(':') {
                    info(dump, key, value);
                }
            }
            "1STSEGTYPE" => dump.segments.push(Usage { name: rest.to_string(), total: 0, used: 0 }),
            "1STHEAPTOTAL" => heap(dump).total = amount(rest),
            // Java 5 and 6 print the free size first.
            "1STHEAPALLOC" => {
                let heap = heap(dump);
                heap.total = amount(rest);
                heap.used = heap.total.saturating_sub(heap.used);
            }
            "1STHEAPINUSE" => heap(dump).used = amount(rest),
            "1STHEAPFREE" => {
                let heap = heap(dump);
                heap.used = if heap.total == 0 { amount(rest) } else { heap.total.saturating_sub(amount(rest)) };
            }
            "1STSEGTOTAL" => set(dump.segments.last_mut(), |s| s.total = amount(rest)),
            "1STSEGINUSE" => set(dump.segments.last_mut(), |s| s.used = amount(rest)),
            "3STHSTTYPE" => {
                dump.gc_events.extend(gc_event(rest));
                note_failure(dump, &mut wanted, rest);
            }
            // The history of the current thread; not part of the GC history.
            "3XEHSTTYPE" => note_failure(dump, &mut wanted, rest),
            // `java/lang/String(0x00000000001EFE00 shared)`
            "3CLTEXTCLASS" if wanted.is_some() => {
                if let Some((name, at)) = rest.rsplit_once("(0x")
                    && wanted == Some(address(at.split([' ', ')']).next().unwrap_or("")))
                    && let Some(failed) = &mut dump.failed_allocation
                {
                    failed.class = Some(name.replace('/', "."));
                    wanted = None;
                }
            }
            _ if tag.ends_with("MEMUSER") => dump.native_memory.extend(memory_node(tag, rest)),
            _ if tag.contains("LK") => lock_line(dump, &mut locks, &mut deadlock_open, tag, rest),
            _ if tag.contains("XM") || tag.contains("XE") => {
                let header = tag == "3XMTHREADINFO";
                if header {
                    skipping = *room == 0;
                    if skipping {
                        dump.omitted_threads += 1;
                    } else {
                        *room -= 1;
                    }
                }
                if skipping {
                    continue;
                }
                let before = dump.threads.last().map_or(0, |t| t.stack.len());
                thread_line(dump, tag, rest, n + 1);
                if !header && dump.threads.last().is_some_and(|t| t.stack.len() > before) {
                    if *room == 0 {
                        // A cut stack would be false, so the whole thread goes.
                        dump.threads.pop();
                        dump.omitted_threads += 1;
                        skipping = true;
                    } else {
                        *room -= 1;
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(dump) = dumps.last_mut() {
        finish(dump, locks, classes);
    }
    dumps
}

fn info(dump: &mut Dump, key: &str, value: &str) {
    if !value.trim().is_empty() {
        dump.info.push((key.trim().to_string(), value.trim().to_string()));
    }
}

fn set<T>(target: Option<&mut T>, change: impl FnOnce(&mut T)) {
    if let Some(target) = target {
        change(target);
    }
}

fn heap(dump: &mut Dump) -> &mut Usage {
    dump.heap.get_or_insert(Usage { name: "Java heap".into(), total: 0, used: 0 })
}

/// `RLIMIT_NOFILE         1024  unlimited`
fn limit(rest: &str) -> Option<Limit> {
    let (rest, hard) = rest.rsplit_once(char::is_whitespace)?;
    let (name, soft) = rest.trim_end().rsplit_once(char::is_whitespace)?;
    Some(Limit { name: name.trim_end().to_string(), soft: soft.to_string(), hard: hard.to_string() })
}

/// `Total memory: 8388608 (0x800000)`, or bare hexadecimal in Java 5 and 6.
fn amount(text: &str) -> u64 {
    let value = text.rsplit_once(": ").map_or(text, |v| v.1).trim();
    let first = value.split_whitespace().next().unwrap_or("");
    if value.contains("(0x") {
        first.parse().unwrap_or(0)
    } else {
        u64::from_str_radix(first.trim_start_matches("0x"), 16).unwrap_or(0)
    }
}

/// `+--Classes: 4,682,840 bytes / 141 allocations`; the tag starts with the depth.
fn memory_node(tag: &str, rest: &str) -> Option<MemoryNode> {
    let text = rest.trim_start_matches(['|', ' ', '+', '-']);
    let (left, allocations) = text.split_once(" bytes / ")?;
    let (name, bytes) = left.rsplit_once(": ")?;
    let number = |s: &str| s.replace(',', "").parse().ok();
    Some(MemoryNode {
        depth: tag.chars().next()?.to_digit(10)? as usize,
        name: name.to_string(),
        bytes: number(bytes)?,
        allocations: number(allocations.split(' ').next()?)?,
    })
}

/// `22:11:15:269745925 GMT j9mm.51 -   SystemGC end: ...`
fn gc_event(rest: &str) -> Option<GcEvent> {
    let (time, text) = rest.split_once(" GMT ")?;
    let mut parts = time.split(':').map(|p| p.parse::<i64>().ok());
    let (h, m, s, ns) = (parts.next()??, parts.next()??, parts.next()??, parts.next()??);
    Some(GcEvent {
        at: ((h * 60 + m) * 60 + s) * 1000 + ns / 1_000_000,
        text: text.split_once(" - ").map_or(text, |t| t.1).trim().to_string(),
    })
}

/// Both histories are newest first, and the GC history comes first in the file, so the first failure wins.
/// `... J9AllocateIndexableObject() returning NULL! 16 bytes requested for object of class 1EFE00 from memory space 'Generational' id=1`
fn note_failure(dump: &mut Dump, wanted: &mut Option<String>, rest: &str) {
    if dump.failed_allocation.is_some() {
        return;
    }
    let Some((call, text)) = rest.split_once("() returning NULL! ") else { return };
    if !call.ends_with("J9AllocateObject") && !call.ends_with("J9AllocateIndexableObject") {
        return;
    }
    let Some((bytes, text)) = text.split_once(" bytes requested for object of class ") else { return };
    let Some((class, space)) = text.split_once(" from memory space '") else { return };
    let (Ok(bytes), Some((space, _))) = (bytes.parse(), space.rsplit_once('\'')) else { return };
    *wanted = Some(address(&class.to_ascii_lowercase()));
    dump.failed_allocation = Some(FailedAllocation { bytes, space: space.to_string(), class: None });
}

/// `0x0000000000166A00` and `0x166a00` name the same thread.
fn address(text: &str) -> String {
    let hex = text.trim_start_matches("0x").trim_start_matches('0');
    format!("0x{}", hex.to_ascii_lowercase())
}

/// VM address in `"name" (J9VMThread:0x..., ...)`, older dumps `(0x...)`.
fn owner_id(text: &str) -> Option<String> {
    let from = text.rfind("J9VMThread:0x").map(|i| i + 11).or_else(|| text.rfind("(0x").map(|i| i + 1))?;
    let rest = &text[from..];
    Some(address(&rest[..rest.find([',', ')']).unwrap_or(rest.len())]))
}

/// `java/lang/Object@0x00000000FFF1EC40` or `java/lang/Object@AAA/BBB`.
fn object(text: &str) -> Lock {
    let text = text.trim();
    let (class, id) = text.split_once('@').unwrap_or((text, ""));
    Lock { id: id.split([' ', ',']).next().unwrap_or("").trim_end_matches([':', ')']).to_string(), class: class.replace('/', ".") }
}

fn lock_line(dump: &mut Dump, locks: &mut Locks, deadlock_open: &mut bool, tag: &str, rest: &str) {
    let mut start = |lock: Lock, owner: &str| {
        if let Some(id) = owner_id(owner).filter(|_| owner.contains("locked by") || owner.contains("owner")) {
            locks.owned.push((lock.clone(), id));
        }
        locks.current = Some(lock);
    };
    match tag {
        "3LKMONOBJECT" => {
            let (lock, owner) = rest.split_once(": ").unwrap_or((rest, ""));
            start(object(lock), owner);
        }
        "2LKREGMON" => {
            let (left, owner) = rest.rsplit_once("): ").unwrap_or((rest, ""));
            let (name, id) = left.rsplit_once(" (").unwrap_or((left, ""));
            let class = name.strip_suffix(" lock").unwrap_or(name);
            // Writing the javacore takes the first two and halts running threads on the third.
            if ["VM thread list", "VM monitor table", "Thread public flags mutex"].contains(&class) {
                locks.current = None;
                return;
            }
            start(Lock { id: id.to_string(), class: class.to_string() }, owner);
        }
        "3LKWAITER" | "3LKWAITNOTIFY" => {
            if let (Some(lock), Some(thread)) = (&locks.current, owner_id(rest)) {
                let kind = if tag == "3LKWAITER" { WaitKind::Enter } else { WaitKind::Notify };
                locks.queued.push(Queued { thread, lock: lock.clone(), kind });
            }
        }
        "1LKDEADLOCK" => {
            dump.jvm_deadlocks.push(Vec::new());
            *deadlock_open = true;
        }
        "2LKDEADLOCKTHR" if *deadlock_open => {
            let name = rest.strip_prefix("Thread \"").and_then(|r| r.rfind("\" (").map(|i| r[..i].to_string()));
            if let (Some(name), Some(cycle)) = (name, dump.jvm_deadlocks.last_mut()) {
                // The report ends by repeating the first thread.
                if cycle.first() == Some(&name) {
                    *deadlock_open = false;
                } else {
                    cycle.push(name);
                }
            }
        }
        _ => {}
    }
}

fn thread_line(dump: &mut Dump, tag: &str, rest: &str, n: usize) {
    if tag == "3XMTHREADINFO" {
        dump.threads.push(header(rest, n));
        return;
    }
    // Lines before the first thread describe the pool.
    let Some(t) = dump.threads.last_mut() else { return };
    let field = |key| between(rest, key, ",").map(|v| v.trim_end_matches(')').to_string());
    match tag {
        "3XMJAVALTHREAD" => t.daemon = Some(rest.contains("isDaemon:true")),
        "3XMTHREADINFO1" => t.native_id = field("native thread ID:").unwrap_or_default(),
        "3XMCPUTIME" => {
            t.cpu_ms = between(rest, "CPU usage total: ", " ").and_then(|v| v.parse::<f64>().ok()).map(|s| s * 1000.0);
        }
        "3XMHEAPALLOC" => t.allocated = between(rest, "cycle=", " ").and_then(|v| v.parse().ok()),
        "3XMTHREADBLOCK" => {
            t.waiting = wait(rest);
            t.stack.insert(0, StackLine { kind: LineKind::Lock, text: rest.to_string() });
        }
        "4XESTACKTRACE" => {
            let frame = rest.strip_prefix("at ").unwrap_or(rest);
            let text = match frame.split_once('(') {
                Some((method, source)) => format!("{}({source}", method.replace('/', ".")),
                None => frame.replace('/', "."),
            };
            t.stack.push(StackLine { kind: LineKind::Frame, text });
        }
        "5XESTACKTRACE" => {
            t.stack.push(StackLine { kind: LineKind::Lock, text: rest.trim_matches(['(', ')']).to_string() });
            if let Some(lock) = rest.split_once("entered lock: ").map(|r| object(r.1))
                && t.waiting.as_ref().is_none_or(|w| w.lock.id != lock.id)
            {
                t.hold(lock);
            }
        }
        "4XENATIVESTACK" => t.stack.push(StackLine { kind: LineKind::Native, text: rest.to_string() }),
        "3XMTHREADINFO2" | "3XMTHREADINFO3" | "3XMJAVALTHRCCL" => {}
        _ => return,
    }
    t.lines.1 = n;
}

/// `"name" J9VMThread:0x1, omrthread_t:0x2, java/lang/Thread:0x3, state:R, prio=5`
/// or, in Java 5 and 6, `"name" TID:0x1, j9thread_t:0x2, state:R, prio=5`.
fn header(rest: &str, n: usize) -> Thread {
    let split = rest.rfind("\" J9VMThread:").or_else(|| rest.rfind("\" TID:")).or_else(|| rest.rfind("\" (TID:"));
    let Some(split) = split.filter(|_| rest.starts_with('"')) else {
        return Thread::new(rest.to_string(), n);
    };
    let attributes = &rest[split + 1..];
    let value = |key| between(attributes, key, ",").map(|v| v.trim_end_matches(')'));
    // `split` is 0 when the opening quote is also the closing one.
    let mut t = Thread::new(rest.get(1..split).unwrap_or_default().to_string(), n);
    t.id = value("J9VMThread:").or_else(|| value("TID:")).map(address).unwrap_or_default();
    t.priority = value("prio=").and_then(|v| v.parse().ok());
    t.raw_state = value("state:").unwrap_or("").to_string();
    t.state = match t.raw_state.as_str() {
        "R" => State::Runnable,
        "B" => State::Blocked,
        "CW" | "MW" => State::Waiting,
        "P" => State::Parked,
        "S" => State::Suspended,
        "Z" => State::Terminated,
        _ => State::Unknown,
    };
    t
}

/// `Blocked on: java/lang/Object@0x1 Owned by: "name" (J9VMThread:0x2, java/lang/Thread:0x3)`
fn wait(rest: &str) -> Option<Wait> {
    let (verb, rest) = rest.split_once(" on: ")?;
    let (lock, owner) = rest.split_once(" Owned by: ").unwrap_or((rest, "<unknown>"));
    let initializing = owner.split_once("Initializing thread: ").map(|o| o.1);
    let owner = match (initializing, owner) {
        (Some(name), _) => Owner::Missing(name.trim_matches('"').to_string()),
        (_, o) if o.starts_with("<unowned>") => Owner::Unowned,
        (_, o) if o.starts_with('<') => Owner::Unknown,
        // Kept as the address until every thread is known.
        (_, o) => Owner::Missing(owner_id(o).unwrap_or_else(|| o.trim_matches('"').to_string())),
    };
    let kind = match verb {
        "Blocked" => WaitKind::Enter,
        "Parked" => WaitKind::Park,
        // The thread continues when the initializing thread is done.
        _ if initializing.is_some() => WaitKind::Enter,
        _ => WaitKind::Notify,
    };
    Some(Wait { lock: object(lock), kind, owner })
}

fn finish(dump: &mut Dump, locks: Locks, classes: Option<u64>) {
    if let Some(n) = classes {
        info(dump, "Loaded classes", &n.to_string());
    }
    dump.shows_synchronizers = true;
    dump.jvm_deadlocks.retain(|c| !c.is_empty());

    // After a crash the failing thread is printed twice: first alone, then in the list.
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut threads: Vec<Thread> = Vec::new();
    for t in dump.threads.drain(..) {
        match seen.get(&t.id).filter(|_| !t.id.is_empty()) {
            Some(&i) if t.stack.len() > threads[i].stack.len() => threads[i] = t,
            Some(_) => {}
            None => {
                seen.insert(t.id.clone(), threads.len());
                threads.push(t);
            }
        }
    }
    dump.threads = threads;
    dump.current_thread = dump.current_thread.filter(|i| *i < dump.threads.len());
    let ids = dump.by_id();

    for q in locks.queued {
        if let Some(&i) = ids.get(&q.thread)
            && dump.threads[i].waiting.is_none()
        {
            dump.threads[i].waiting = Some(Wait { lock: q.lock, kind: q.kind, owner: Owner::Unowned });
        }
    }
    let mut owners: HashMap<String, Owner> = HashMap::new();
    for (lock, id) in locks.owned {
        let owner = match ids.get(&id) {
            Some(&i) => {
                dump.threads[i].hold(lock.clone());
                Owner::Thread(i)
            }
            None => Owner::Missing(id),
        };
        owners.insert(lock.id, owner);
    }
    let mut held: Vec<(usize, Lock)> = Vec::new();
    for i in 0..dump.threads.len() {
        let Some(wait) = &dump.threads[i].waiting else { continue };
        let owner = match &wait.owner {
            Owner::Missing(who) => match ids.get(who).copied().or_else(|| dump.unique_name(who)) {
                Some(o) => {
                    held.push((o, wait.lock.clone()));
                    Owner::Thread(o)
                }
                None => Owner::Missing(who.clone()),
            },
            Owner::Unowned => owners.get(&wait.lock.id).cloned().unwrap_or(Owner::Unowned),
            other => other.clone(),
        };
        let owner = if owner == Owner::Thread(i) { Owner::Unowned } else { owner };
        dump.threads[i].waiting.as_mut().unwrap().owner = owner;
    }
    for (i, lock) in held {
        dump.threads[i].hold(lock);
    }
    for t in &mut dump.threads {
        if t.state == State::Waiting && t.top_method().is_some_and(|m| m.starts_with("java.lang.Thread.sleep")) {
            t.state = State::Sleeping;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_threads_and_stack_lines() {
        let thread = |name: &str, frames: usize| format!("3XMTHREADINFO \"{name}\" J9VMThread:0x{name}, state:R\n{}", "4XESTACKTRACE at a/B.c\n".repeat(frames));
        let text = format!("0SECTION TITLE\n{}{}{}{}", thread("1", 1), thread("2", 3), thread("3", 0), thread("4", 0));
        let d = parse_capped("x", &text, &mut 4).remove(0);
        let names: Vec<&str> = d.threads.iter().map(|t| t.name.as_str()).collect();
        assert_eq!((names, d.omitted_threads), (vec!["1"], 3));
    }

    const HEAD: &str = "0SECTION       TITLE subcomponent dump routine\n";

    #[test]
    fn malformed_lines_do_not_panic() {
        let text = format!("{HEAD}\u{FFFD}MEMUSER       +--A: 1 bytes / 1 allocations\n3XMTHREADINFO      \" J9VMThread:0x1\n");
        let d = parse("x", &text).remove(0);
        assert!(d.native_memory.is_empty());
        assert_eq!((d.threads[0].name.as_str(), d.threads[0].id.as_str()), ("", "0x1"));
    }

    #[test]
    fn class_initialization_names_its_owner() {
        let text = format!(
            "{HEAD}3XMTHREADINFO      \"one\" J9VMThread:0x0000000000124100, omrthread_t:0x1, java/lang/Thread:0x2, state:CW, prio=5\n4XESTACKTRACE                at java/lang/Thread.sleepImpl(Native Method)\n3XMTHREADINFO      \"two\" J9VMThread:0x0000000000124D00, omrthread_t:0x1, java/lang/Thread:0x2, state:CW, prio=5\n3XMTHREADBLOCK     Waiting on: java/lang/J9VMInternals$ClassInitializationLock@0x00000000FFF61C90 Owned by: <unowned> Initializing thread: \"one\"\n"
        );
        let d = parse("x", &text).remove(0);
        assert_eq!(d.threads[0].state, State::Sleeping);
        assert_eq!(d.threads[1].waiting.as_ref().unwrap().owner, Owner::Thread(0));
    }

    #[test]
    fn reads_java_6_threads_and_hexadecimal_heap() {
        let text = format!(
            "{HEAD}1STHEAPFREE    Bytes of Heap Space Free: 100\n1STHEAPALLOC   Bytes of Heap Space Allocated: 400\n2LKMONINUSE      sys_mon_t:0x1 infl_mon_t: 0x2:\n3LKMONOBJECT       a/B@0AAA/0BBB: Flat locked by \"o\" (0x00AB0100), entry count 1\n3LKWAITERQ            Waiting to enter:\n3LKWAITER                \"w\" (0x00AB0200)\n3XMTHREADINFO      \"o\" TID:0x00AB0100, j9thread_t:0x1, state:R, prio=5\n3XMTHREADINFO      \"w\" TID:0x00AB0200, j9thread_t:0x1, state:B, prio=5\n"
        );
        let d = parse("x", &text).remove(0);
        assert_eq!(d.threads[0].holds[0].class, "a.B");
        assert_eq!(d.threads[1].waiting.as_ref().unwrap().owner, Owner::Thread(0));
        let heap = d.heap.unwrap();
        assert_eq!((heap.total, heap.used), (0x400, 0x300));
    }

    #[test]
    fn keeps_a_lock_owner_that_is_not_in_the_thread_list() {
        for block in ["", "3XMTHREADBLOCK     Blocked on: a/B@0AAA/0BBB Owned by: <unowned>\n"] {
            let text = format!("{HEAD}3LKMONOBJECT       a/B@0AAA/0BBB: Flat locked by \"ghost\" (0x00AB0100), entry count 1\n3LKWAITERQ            Waiting to enter:\n3LKWAITER                \"w\" (0x00AB0200)\n3XMTHREADINFO      \"w\" TID:0x00AB0200, j9thread_t:0x1, state:B, prio=5\n{block}");
            let d = parse("x", &text).remove(0);
            assert_eq!(d.threads[0].waiting.as_ref().unwrap().owner, Owner::Missing("0xab0100".into()), "{block}");
        }
    }
}
