//! HotSpot dumps: `jstack`, `jcmd Thread.print`, `kill -3`, also inside application logs.

use crate::*;

enum At {
    Outside,
    Threads,
    /// The JVM's own deadlock report, before its repeated stacks.
    Deadlock,
    Heap,
}

#[cfg(test)]
fn parse(path: &str, text: &str) -> Vec<Dump> {
    parse_capped(path, text, &mut { MAX_LINES })
}

pub(crate) fn parse_capped(path: &str, text: &str, room: &mut usize) -> Vec<Dump> {
    let mut dumps: Vec<Dump> = Vec::new();
    let mut at = At::Outside;
    // Frames after a blank line belong to something else, such as a logged exception.
    let mut in_stack = false;
    let mut previous = "";

    for (n, line) in text.lines().enumerate() {
        let line = line.trim_end();
        let trimmed = line.trim_start();

        if let Some(start) = line.find("Full thread dump") {
            let mut dump = Dump::new(Format::HotSpot, path);
            dump.jvm = line[start + 16..].trim().trim_end_matches(':').to_string();
            if let Some((shown, at)) = parse_time(previous).or_else(|| parse_time(&line[..start])) {
                (dump.time, dump.at) = (Some(shown), Some(at));
            }
            dumps.push(dump);
            (at, in_stack) = (At::Threads, false);
            continue;
        }
        if !line.is_empty() {
            previous = line;
        }

        if let Some(thread) = header(line, n + 1) {
            if dumps.is_empty() {
                dumps.push(Dump::new(Format::HotSpot, path)); // pasted without its first lines
            }
            (at, in_stack) = (At::Threads, true);
            let dump = dumps.last_mut().unwrap();
            if *room == 0 {
                dump.omitted_threads += 1;
                at = At::Outside; // its lines belong to no thread
            } else {
                *room -= 1;
                dump.threads.push(thread);
            }
            continue;
        }
        let Some(dump) = dumps.last_mut() else { continue };

        if trimmed.starts_with("Found ") && trimmed.contains("Java-level deadlock") {
            at = At::Deadlock;
            dump.jvm_deadlocks.push(Vec::new());
            continue;
        }
        if trimmed.starts_with("JNI global ref") {
            at = At::Outside;
            continue;
        }
        if line == "Heap" {
            at = At::Heap;
            continue;
        }

        match at {
            At::Outside => {}
            At::Threads => {
                let Some(thread) = dump.threads.last_mut() else { continue };
                if trimmed == "Locked ownable synchronizers:" {
                    dump.shows_synchronizers = true;
                    thread.lines.1 = n + 1;
                } else if line.is_empty() {
                    in_stack = false;
                } else if let Some(rest) = trimmed.strip_prefix("- <") {
                    if let Some(lock) = lock(rest) {
                        thread.hold(lock);
                    }
                    thread.lines.1 = n + 1;
                } else if in_stack {
                    let before = thread.stack.len();
                    thread_line(thread, trimmed);
                    thread.lines.1 = n + 1;
                    if thread.stack.len() > before {
                        if *room == 0 {
                            // A cut stack would be false, so the whole thread goes.
                            dump.threads.pop();
                            dump.omitted_threads += 1;
                            at = At::Outside;
                        } else {
                            *room -= 1;
                        }
                    }
                }
            }
            At::Deadlock => {
                if trimmed.starts_with("Java stack information") {
                    at = At::Outside;
                } else if let Some(name) = line.strip_prefix('"').and_then(|l| l.strip_suffix("\":")) {
                    dump.jvm_deadlocks.last_mut().unwrap().push(name.to_string());
                }
            }
            At::Heap => {
                let number = |key| between(trimmed, key, "K").and_then(|v| v.parse::<u64>().ok());
                if trimmed.contains("perm") || trimmed.starts_with("Metaspace") {
                } else if let (Some(total), Some(used)) = (number(" total "), number(" used ")) {
                    let heap = dump.heap.get_or_insert(Usage { name: "Java heap".into(), total: 0, used: 0 });
                    heap.total += total * 1024;
                    heap.used += used * 1024;
                }
            }
        }
    }
    dumps.iter_mut().for_each(resolve);
    dumps
}

/// `"name" #1 daemon prio=5 os_prio=0 cpu=1.00ms tid=0x1 nid=0x2 runnable  [0x3]`
fn header(line: &str, n: usize) -> Option<Thread> {
    let body = line.strip_prefix('"')?;
    // Names may contain quotes, attributes never do.
    let attributes = body.rfind(" tid=0x").or_else(|| body.rfind(" nid="))?;
    let end = body[..attributes + 1].rfind("\" ")?;
    let rest = &body[end + 1..];
    let value = |key: &str| between(rest, key, " ").map(str::to_string);

    let mut t = Thread::new(body[..end].to_string(), n);
    t.id = value(" tid=").unwrap_or_default();
    t.native_id = value(" nid=").unwrap_or_default();
    t.daemon = Some(rest.contains(" daemon "));
    t.priority = value(" prio=").and_then(|v| v.parse().ok());
    t.cpu_ms = value(" cpu=").and_then(|v| v.trim_end_matches("ms").parse().ok());
    let after = rest.split(" nid=").nth(1).unwrap_or("");
    let words = after.split_once(' ').map_or("", |(_, w)| w);
    t.raw_state = words.split('[').next().unwrap_or("").trim().to_string();
    t.state = match t.raw_state.as_str() {
        "runnable" => State::Runnable,
        s if s.starts_with("waiting for monitor entry") => State::Blocked,
        s if s.starts_with("waiting on condition") || s.starts_with("in Object.wait") => State::Waiting,
        _ => State::Unknown,
    };
    Some(t)
}

fn thread_line(t: &mut Thread, line: &str) {
    if let Some(state) = line.strip_prefix("java.lang.Thread.State: ") {
        t.raw_state = state.to_string();
        t.state = match state.split(' ').next().unwrap_or("") {
            "RUNNABLE" => State::Runnable,
            "BLOCKED" => State::Blocked,
            "WAITING" | "TIMED_WAITING" if state.contains("parking") => State::Parked,
            "TIMED_WAITING" if state.contains("sleeping") => State::Sleeping,
            "WAITING" | "TIMED_WAITING" => State::Waiting,
            "TERMINATED" => State::Terminated,
            _ => State::Unknown,
        };
        return;
    }
    if let Some(frame) = line.strip_prefix("at ") {
        t.stack.push(StackLine { kind: LineKind::Frame, text: frame_text(frame) });
        return;
    }
    let Some(note) = line.strip_prefix("- ") else { return };
    t.stack.push(StackLine { kind: LineKind::Lock, text: note.to_string() });
    let Some(lock) = note.find('<').and_then(|i| lock(&note[i + 1..])) else { return };
    let kind = if note.starts_with("locked <") {
        // `Object.wait()` prints the monitor as locked although it was released.
        if t.waiting.as_ref().is_none_or(|w| w.lock.id != lock.id) {
            t.hold(lock);
        }
        return;
    } else if note.starts_with("waiting to lock") {
        WaitKind::Enter
    } else if note.starts_with("waiting on") || note.starts_with("waiting to re-lock in wait()") {
        // Blocked means notified, now queueing to get the monitor back.
        if t.state == State::Blocked { WaitKind::Enter } else { WaitKind::Notify }
    } else if note.starts_with("parking to wait for") {
        WaitKind::Park
    } else {
        return;
    };
    if t.waiting.is_none() {
        t.waiting = Some(Wait { lock, kind, owner: Owner::Unknown });
    }
}

/// `java.lang.Thread.run(java.base@21/Thread.java:1583)` without the module.
pub(crate) fn frame_text(frame: &str) -> String {
    match frame.split_once('(') {
        Some((method, source)) => format!("{method}({}", source.rsplit('/').next().unwrap_or(source)),
        None => frame.to_string(),
    }
}

/// `0x0718c22720> (a java.lang.Object)`
fn lock(text: &str) -> Option<Lock> {
    let (id, rest) = text.split_once('>')?;
    id.starts_with("0x").then(|| Lock {
        id: id.to_string(),
        class: between(rest, "(a ", ")").unwrap_or("").to_string(),
    })
}

fn resolve(dump: &mut Dump) {
    let mut owners: HashMap<String, usize> = HashMap::new();
    for (i, t) in dump.threads.iter().enumerate() {
        for lock in &t.holds {
            owners.insert(lock.id.clone(), i);
        }
    }
    let synchronizers = dump.shows_synchronizers;
    for (i, t) in dump.threads.iter_mut().enumerate() {
        let Some(wait) = &mut t.waiting else { continue };
        wait.owner = match owners.get(&wait.lock.id) {
            Some(o) if *o != i => Owner::Thread(*o),
            _ if wait.kind == WaitKind::Park && !synchronizers => Owner::Unknown,
            _ if wait.kind == WaitKind::Notify => Owner::Unowned,
            _ => Owner::Unknown,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_threads_and_stack_lines() {
        let text = "Full thread dump X:\n\n\"a\" tid=0x1 nid=0x1 runnable\n\tat a.B.c\n\n\"b\" tid=0x2 nid=0x2 runnable\n\tat a.B.c\n\tat a.B.d\n\tat a.B.e\n\n\"c\" tid=0x3 nid=0x3 runnable\n\n\"d\" tid=0x4 nid=0x4 runnable\n";
        let d = parse_capped("x", text, &mut 4).remove(0);
        let names: Vec<&str> = d.threads.iter().map(|t| t.name.as_str()).collect();
        assert_eq!((names, d.omitted_threads), (vec!["a"], 3));
    }

    #[test]
    fn reads_dumps_mixed_with_log_lines() {
        let text = "2024-01-02 03:04:05 INFO started\r\n2024-01-02 03:04:06\r\nFull thread dump Java HotSpot(TM) 64-Bit Server VM (25.1 mixed mode):\r\n\r\n\"a\" #1 prio=5 os_prio=0 tid=0x01 nid=0x1f waiting for monitor entry [0x2]\r\n   java.lang.Thread.State: BLOCKED (on object monitor)\r\n\tat a.B.c(B.java:1)\r\n\t- waiting to lock <0x0a> (a a.B)\r\n\r\njava.lang.IllegalStateException: logged\r\n\tat x.Y.z(Y.java:9)\r\n\r\n\"b\" #2 prio=5 tid=0x02 nid=0x20 runnable [0x3]\r\n   java.lang.Thread.State: RUNNABLE\r\n\tat a.B.d(B.java:2)\r\n\t- locked <0x0a> (a a.B)\r\n\r\nHeap\r\n PSYoungGen      total 100K, used 10K [0x0,0x1)\r\n ParOldGen       total 200K, used 20K [0x0,0x1)\r\n Metaspace       used 5K, capacity 6K\r\n2024-01-02 03:05:06\r\nFull thread dump X (1):\r\n\r\n\"a\" #1 prio=5 tid=0x01 nid=0x1f runnable [0x2]\r\n   java.lang.Thread.State: RUNNABLE\r\n\tat a.B.c(B.ja";
        let dumps = parse("log", text);
        assert_eq!(dumps.len(), 2);
        let d = &dumps[0];
        assert_eq!(d.time.as_deref(), Some("2024-01-02 03:04:06"));
        assert_eq!(d.threads[0].frames().collect::<Vec<_>>(), ["a.B.c(B.java:1)"]);
        assert_eq!(d.threads[0].waiting.as_ref().unwrap().owner, Owner::Thread(1));
        assert_eq!(d.heap.as_ref().map(|h| (h.total, h.used)), Some((300 * 1024, 30 * 1024)));
        assert_eq!(dumps[1].at.unwrap() - d.at.unwrap(), 60_000);
        assert_eq!(dumps[1].threads.len(), 1, "truncated file keeps what it has");
    }

    #[test]
    fn a_thread_in_object_wait_does_not_own_the_monitor() {
        let text = "\"w\" #1 prio=5 tid=0x01 nid=0x1 in Object.wait() [0x2]\n   java.lang.Thread.State: WAITING (on object monitor)\n\tat java.lang.Object.wait(Native Method)\n\t- waiting on <0x0a> (a L)\n\tat a.B.c(B.java:1)\n\t- locked <0x0a> (a L)\n";
        let d = parse("x", text).remove(0);
        assert!(d.threads[0].holds.is_empty());
        assert_eq!(d.threads[0].waiting.as_ref().unwrap().owner, Owner::Unowned);
    }

    #[test]
    fn the_monitor_of_a_waiting_thread_belongs_to_whoever_took_it() {
        let forms = [
            "\t- waiting on <0x0a> (a L)\n\tat a.B.c(B.java:1)\n\t- locked <0x0a> (a L)\n",
            "\t- waiting on <no object reference available>\n\tat a.B.c(B.java:1)\n\t- waiting to re-lock in wait() <0x0a> (a L)\n",
        ];
        for form in forms {
            for (state, kind) in [("WAITING", WaitKind::Notify), ("BLOCKED", WaitKind::Enter)] {
                let text = format!(
                    "\"w\" #1 prio=5 tid=0x01 nid=0x1 in Object.wait() [0x2]\n   java.lang.Thread.State: {state} (on object monitor)\n\tat java.lang.Object.wait(Native Method)\n{form}\n\"b\" #2 prio=5 tid=0x02 nid=0x2 waiting for monitor entry [0x3]\n   java.lang.Thread.State: BLOCKED (on object monitor)\n\tat a.B.d(B.java:2)\n\t- waiting to lock <0x0a> (a L)\n"
                );
                let d = parse("x", &text).remove(0);
                assert!(d.threads[0].holds.is_empty(), "{state} {form}");
                assert_eq!(d.threads[0].waiting.as_ref().unwrap().kind, kind, "{state} {form}");
                assert_eq!(d.threads[1].waiting.as_ref().unwrap().owner, Owner::Unknown, "{state} {form}");
                assert!(crate::analysis::analyze(&d).findings.iter().all(|f| !f.title.starts_with("Deadlock")), "{state} {form}");
            }
        }
    }
}
