//! `jcmd <pid> Thread.dump_to_file`, text and JSON.

use crate::hotspot::frame_text;
use crate::*;
use serde::Deserialize;
use serde::de::{Deserializer, IgnoredAny, SeqAccess, Visitor};
use serde_json::{value::RawValue, Value};
use std::collections::HashSet;

/// Threads kept per dump; the rest is only counted.
const MAX_THREADS: usize = 500_000;

pub fn parse(path: &str, text: &str) -> Vec<Dump> {
    parse_capped(path, text, MAX_LINES)
}

fn parse_capped(path: &str, text: &str, room: usize) -> Vec<Dump> {
    let start = text.trim_start();
    if start.starts_with('{') && start.contains("\"threadDump\"") {
        json(path, text, room).into_iter().collect()
    } else {
        plain(path, text, room)
    }
}

/// One thread as either format words it.
#[derive(Default)]
struct Raw {
    tid: String,
    name: String,
    is_virtual: Option<bool>,
    state: String,
    frames: Vec<String>,
    /// Frame depth and monitor; None when the JVM eliminated the lock.
    locked: Vec<(usize, Option<String>)>,
    blocked_on: Option<String>,
    waiting_on: Option<String>,
    /// Lock and, from JDK 26, the tid of its owner.
    park: Option<(String, Option<String>)>,
    lines: (usize, usize),
    span: Option<(usize, usize)>,
}

#[derive(Deserialize)]
struct Root<'a> {
    #[serde(borrow, rename = "threadDump")]
    dump: Body<'a>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Body<'a> {
    time: Option<String>,
    runtime_version: Option<String>,
    #[serde(borrow)]
    thread_containers: Containers<'a>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Container<'a> {
    #[serde(borrow, default)]
    threads: Listed<'a>,
    /// Includes the virtual threads that are not listed.
    #[serde(borrow)]
    thread_count: Option<&'a RawValue>,
}

/// The first `MAX_THREADS` of a list, and how many follow: nothing else is collected.
#[derive(Default)]
struct Listed<'a> {
    kept: Vec<&'a RawValue>,
    more: usize,
}

impl<'de: 'a, 'a> Deserialize<'de> for Listed<'a> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Threads;
        impl<'de> Visitor<'de> for Threads {
            type Value = Listed<'de>;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a list of threads")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut list = Listed::default();
                while list.kept.len() < MAX_THREADS {
                    let Some(thread) = seq.next_element()? else { return Ok(list) };
                    list.kept.push(thread);
                }
                while seq.next_element::<IgnoredAny>()?.is_some() {
                    list.more += 1;
                }
                Ok(list)
            }
        }
        deserializer.deserialize_seq(Threads)
    }
}

/// All containers folded into one list, as there can be any number of them.
#[derive(Default)]
struct Containers<'a> {
    threads: Listed<'a>,
    unlisted: usize,
}

impl<'de: 'a, 'a> Deserialize<'de> for Containers<'a> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct All;
        impl<'de> Visitor<'de> for All {
            type Value = Containers<'de>;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a list of thread containers")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut all = Containers::default();
                while let Some(c) = seq.next_element::<Container<'de>>()? {
                    // A string up to JDK 26, a number from 27.
                    let count: usize = c.thread_count.and_then(|n| n.get().trim_matches('"').parse().ok()).unwrap_or(0);
                    let listed = c.threads.kept.len() + c.threads.more;
                    all.unlisted = all.unlisted.saturating_add(count.saturating_sub(listed));
                    let fits = c.threads.kept.len().min(MAX_THREADS - all.threads.kept.len());
                    all.threads.more += listed - fits;
                    all.threads.kept.extend(&c.threads.kept[..fits]);
                }
                Ok(all)
            }
        }
        deserializer.deserialize_seq(All)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct JsonThread {
    tid: Value,
    name: Option<String>,
    #[serde(rename = "virtual")]
    is_virtual: Option<bool>,
    state: Option<String>,
    #[serde(default)]
    stack: Vec<String>,
    park_blocker: Option<Blocker>,
    blocked_on: Option<String>,
    waiting_on: Option<String>,
    #[serde(default)]
    monitors_owned: Vec<Owned>,
}

#[derive(Deserialize)]
struct Blocker {
    object: String,
    owner: Option<Value>,
}

#[derive(Deserialize)]
struct Owned {
    depth: Value,
    locks: Vec<Option<String>>,
}

/// Ids are strings up to JDK 26 and numbers from 27.
fn id(value: Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

// shortcut: a truncated JSON file gives no dump at all; read it by hand if users hit that.
fn json(path: &str, text: &str, mut room: usize) -> Option<Dump> {
    let body = serde_json::from_str::<Root>(text).ok()?.dump;
    let mut dump = Dump::new(Format::DumpToFile, path);
    dump.jvm = body.runtime_version.unwrap_or_default();
    set_time(&mut dump, body.time.as_deref().unwrap_or_default());

    let mut threads = Vec::new();
    // Line number of byte `seen`, counted forward only.
    let (mut seen, mut line) = (0, 1);
    let mut line_at = |to: usize| {
        line += text.as_bytes()[seen..to].iter().filter(|b| **b == b'\n').count();
        seen = to;
        line
    };
    dump.omitted_threads = body.thread_containers.threads.more.saturating_add(body.thread_containers.unlisted);
    for value in &body.thread_containers.threads.kept {
        let source = value.get();
        // Every element of a list but its first follows a comma, so this bounds what parsing would allocate.
        let cost = 1 + source.bytes().filter(|b| *b == b',').count();
        let parsed = (cost <= room).then(|| serde_json::from_str::<JsonThread>(source).ok()).flatten();
        room -= if parsed.is_some() { cost } else { 0 };
        let Some((t, tid)) = parsed.and_then(|mut t| id(std::mem::take(&mut t.tid)).map(|tid| (t, tid))) else {
            dump.omitted_threads += 1;
            continue;
        };
        // `source` borrows from `text`, so this is its offset.
        let from = source.as_ptr() as usize - text.as_ptr() as usize;
        let to = from + source.len();
        let mut locked = Vec::new();
        for owned in t.monitors_owned {
            let depth = id(owned.depth).and_then(|d| d.parse().ok()).unwrap_or(usize::MAX);
            locked.extend(owned.locks.into_iter().map(|lock| (depth, lock)));
        }
        threads.push(Raw {
            tid,
            name: t.name.unwrap_or_default(),
            is_virtual: t.is_virtual,
            state: t.state.unwrap_or_default(),
            frames: t.stack,
            locked,
            blocked_on: t.blocked_on,
            waiting_on: t.waiting_on,
            park: t.park_blocker.map(|b| (b.object, b.owner.and_then(id))),
            lines: (line_at(from), line_at(to)),
            span: Some((from, to)),
        });
    }
    finish(&mut dump, threads);
    Some(dump)
}

/// Reads a text dump. It starts with three lines: pid, instant, JVM version.
fn plain(path: &str, text: &str, mut room: usize) -> Vec<Dump> {
    let mut dumps: Vec<(Dump, Vec<Raw>)> = Vec::new();
    let mut in_thread = false;
    let mut before = ["", ""];
    for (n, line) in text.lines().enumerate() {
        let line = line.trim_end();
        let [pid, time] = before;
        before = [time, line];
        if !line.is_empty() && !line.starts_with('#') && !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()) && is_instant(time) {
            let mut dump = Dump::new(Format::DumpToFile, path);
            dump.jvm = line.trim().to_string();
            set_time(&mut dump, time);
            dumps.push((dump, Vec::new()));
            in_thread = false;
            continue;
        }
        let Some((dump, threads)) = dumps.last_mut() else { continue };
        if !line.starts_with([' ', '\t']) {
            // A blank line, the next thread, or something a log added.
            in_thread = false;
            if !line.strip_prefix('#').and_then(|l| l.split_once(" \"")).is_some_and(|(tid, _)| !tid.is_empty() && tid.bytes().all(|b| b.is_ascii_digit())) {
                continue;
            }
            match header(line, n + 1).filter(|_| threads.len() < MAX_THREADS && room > 0) {
                Some(thread) => {
                    threads.push(thread);
                    in_thread = true;
                    room -= 1;
                }
                None => dump.omitted_threads += 1,
            }
        } else if let Some(thread) = threads.last_mut().filter(|_| in_thread) {
            if room > 0 {
                room -= 1;
                thread_line(thread, line.trim_start());
                thread.lines.1 = n + 1;
            } else {
                // A cut stack would be false, so the whole thread goes.
                threads.pop();
                dump.omitted_threads += 1;
                in_thread = false;
            }
        }
    }
    dumps
        .into_iter()
        .map(|(mut dump, threads)| {
            finish(&mut dump, threads);
            dump
        })
        .collect()
}

/// `#39 "name" virtual`, from JDK 25 `#39 "name" virtual WAITING <instant>`.
fn header(line: &str, n: usize) -> Option<Raw> {
    let (tid, rest) = line.strip_prefix('#')?.split_once(" \"")?;
    // Names may contain quotes, what follows them never does.
    let (name, tail) = rest.rsplit_once('"')?;
    let mut words: Vec<&str> = tail.split_whitespace().collect();
    let is_virtual = words.first() == Some(&"virtual");
    if is_virtual {
        words.remove(0);
    }
    let state = match words[..] {
        [] => "",
        [state, time] if is_instant(time) => state,
        _ => return None,
    };
    Some(Raw { tid: tid.into(), name: name.into(), is_virtual: is_virtual.then_some(true), state: state.into(), lines: (n, n), ..Raw::default() })
}

fn thread_line(t: &mut Raw, line: &str) {
    let Some(note) = line.strip_prefix("- ") else {
        t.frames.push(line.strip_prefix("at ").unwrap_or(line).to_string());
        return;
    };
    let depth = t.frames.len().saturating_sub(1);
    // `<class@hash>`, optionally followed by `, owner #N`.
    let lock = || note.split_once('<').and_then(|(_, rest)| rest.rsplit_once('>'));
    if note == "lock is eliminated" {
        t.locked.push((depth, None));
    } else if let Some((id, after)) = lock() {
        let id = id.to_string();
        if note.starts_with("locked <") {
            t.locked.push((depth, Some(id)));
        } else if note.starts_with("parking to wait for") {
            t.park = Some((id, after.strip_prefix(", owner #").map(str::to_string)));
        } else if note.starts_with("waiting to lock") {
            t.blocked_on = Some(id);
        } else if note.starts_with("waiting on") {
            t.waiting_on = Some(id);
        }
    }
}

fn is_instant(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_digit()) && text.ends_with('Z') && text.contains('T') && !text.contains(' ') && parse_time(text).is_some()
}

/// `2026-12-25T18:00:40.694432939Z`, always UTC.
fn set_time(dump: &mut Dump, instant: &str) {
    let (seconds, fraction) = instant.trim_end_matches('Z').split_once('.').unwrap_or((instant, ""));
    let ms: String = fraction.chars().chain("000".chars()).take(3).collect();
    if let Some((shown, at)) = parse_time(&format!("{seconds} {ms}")) {
        (dump.time, dump.at) = (Some(format!("{shown} UTC")), Some(at));
    }
}

/// `java.base/a.B.c(B.java:1)` without loader and module. The `/0x1f` of a lambda class stays.
fn clean(frame: &str) -> String {
    let mut text = frame_text(frame);
    let method = method(&text);
    let cut = method.rmatch_indices('/').find(|(i, _)| !method[i + 1..].starts_with(|c: char| c.is_ascii_digit())).map(|(i, _)| i + 1);
    text.drain(..cut.unwrap_or(0));
    text
}

/// The wait that the top frames prove, for dumps without states.
fn proven(frames: &[String]) -> Option<State> {
    let top = method(frames.first()?);
    // A sleeping virtual thread parks, so sleep is checked first.
    let sleeps = frames.iter().take(5).any(|f| method(f) == "java.lang.VirtualThread.sleepNanos");
    let parks = matches!(top, "jdk.internal.misc.Unsafe.park" | "sun.misc.Unsafe.park" | "java.lang.VirtualThread.park" | "java.lang.VirtualThread.parkNanos");
    match top {
        _ if parks && sleeps => Some(State::Sleeping),
        _ if parks => Some(State::Parked),
        "java.lang.Object.wait0" | "java.lang.Object.wait" => Some(State::Waiting),
        "java.lang.Thread.sleep0" | "java.lang.Thread.sleepNanos0" | "java.lang.Thread.sleep" => Some(State::Sleeping),
        _ => None,
    }
}

/// Turns one raw thread into a `Thread`, its locks not yet matched to owners.
fn build(raw: Raw) -> (Thread, Option<String>) {
    let name = if raw.name.is_empty() { format!("#{}", raw.tid) } else { raw.name };
    let mut t = Thread::new(name, raw.lines.0);
    (t.id, t.lines, t.span) = (format!("#{}", raw.tid), raw.lines, raw.span);
    let frames: Vec<String> = raw.frames.iter().map(|f| clean(f)).collect();
    t.is_virtual = raw.is_virtual.or_else(|| (frames.last().map(|f| method(f)) == Some("java.lang.VirtualThread.run")).then_some(true));

    t.state = match raw.state.as_str() {
        "" => proven(&frames).unwrap_or(State::Unknown),
        "RUNNABLE" => State::Runnable,
        "BLOCKED" => State::Blocked,
        "WAITING" | "TIMED_WAITING" => match proven(&frames) {
            Some(State::Sleeping) => State::Sleeping,
            proof if raw.park.is_some() || proof == Some(State::Parked) => State::Parked,
            _ => State::Waiting,
        },
        "TERMINATED" => State::Terminated,
        _ => State::Unknown,
    };
    t.raw_state = raw.state;

    // In `Object.wait` with no monitor named (as after a notify), the one released is still listed as locked.
    let released = raw.blocked_on.is_none()
        && raw.waiting_on.is_none()
        && frames.first().is_some_and(|f| method(f) == "java.lang.Object.wait0");

    let lock = |id: &str| Lock { id: id.to_string(), class: id.split('@').next().unwrap_or(id).to_string() };
    let mut owner = None;
    if let Some(id) = &raw.blocked_on {
        t.waiting = Some(Wait { lock: lock(id), kind: WaitKind::Enter, owner: Owner::Unknown });
    } else if let Some(id) = &raw.waiting_on {
        let kind = if t.state == State::Blocked { WaitKind::Enter } else { WaitKind::Notify };
        t.waiting = Some(Wait { lock: lock(id), kind, owner: Owner::Unknown });
    } else if let Some((id, tid)) = &raw.park {
        t.waiting = Some(Wait { lock: lock(id), kind: WaitKind::Park, owner: Owner::Unknown });
        owner = tid.clone();
    }

    if !released {
        let mut held = HashSet::new();
        for id in raw.locked.iter().filter_map(|(_, id)| id.as_ref()) {
            // `waitingOn` also appears as locked at a deeper frame, but was released.
            if Some(id) != raw.waiting_on.as_ref() && Some(id) != raw.blocked_on.as_ref() && held.insert(id) {
                t.holds.push(lock(id));
            }
        }
    }

    // The lines of the text format, in its order, for both formats.
    let mut locked = raw.locked;
    locked.sort_by_key(|l| l.0);
    let mut locked = locked.into_iter().peekable();
    let note = |text: String| StackLine { kind: LineKind::Lock, text };
    let locked_note = |id: Option<String>| note(id.map_or_else(|| "lock is eliminated".into(), |id| format!("locked <{id}>")));
    let mut top = Vec::new();
    if let Some((id, tid)) = &raw.park {
        top.push(note(format!("parking to wait for <{id}>{}", tid.as_ref().map(|t| format!(", owner #{t}")).unwrap_or_default())));
    }
    top.extend(raw.blocked_on.iter().map(|id| note(format!("waiting to lock <{id}>"))));
    top.extend(raw.waiting_on.iter().map(|id| note(format!("waiting on <{id}>"))));
    for (depth, text) in frames.into_iter().enumerate() {
        t.stack.push(StackLine { kind: LineKind::Frame, text });
        while let Some((_, id)) = locked.next_if(|l| l.0 <= depth) {
            t.stack.push(locked_note(id));
        }
        if depth == 0 {
            t.stack.append(&mut top);
        }
    }
    t.stack.extend(locked.map(|(_, id)| locked_note(id)));
    t.stack.append(&mut top);
    (t, owner)
}

fn finish(dump: &mut Dump, threads: Vec<Raw>) {
    // States and locks came with the same JDK release, and a healthy dump may show no lock.
    let states = threads.iter().any(|t| !t.state.is_empty());
    (dump.shows_states, dump.shows_locks) = (states, states);
    dump.shows_synchronizers = threads.iter().any(|t| t.park.as_ref().is_some_and(|p| p.1.is_some()));

    let (threads, park_owners): (Vec<Thread>, Vec<Option<String>>) = threads.into_iter().map(build).unzip();
    dump.threads = threads;

    // The id of a lock is only class and hash: two claimed owners mean it is not known.
    let mut owners: HashMap<String, Option<usize>> = HashMap::new();
    for (i, t) in dump.threads.iter().enumerate() {
        for lock in &t.holds {
            owners.entry(lock.id.clone()).and_modify(|o| *o = None).or_insert(Some(i));
        }
    }
    for t in &mut dump.threads {
        t.holds.retain(|l| owners[&l.id].is_some());
    }

    let by_id = dump.by_id();
    // Threads are not read at one instant, so waiters on one lock can name different owners.
    let mut named: HashMap<String, Option<String>> = HashMap::new();
    for (t, tid) in dump.threads.iter().zip(&park_owners) {
        let (Some(wait), Some(tid)) = (&t.waiting, tid) else { continue };
        if wait.kind == WaitKind::Park {
            named.entry(wait.lock.id.clone()).and_modify(|n| *n = n.take().filter(|n| n == tid)).or_insert_with(|| Some(tid.clone()));
        }
    }
    let mut parked = Vec::new();
    for (i, (t, tid)) in dump.threads.iter_mut().zip(park_owners).enumerate() {
        let Some(wait) = &mut t.waiting else { continue };
        wait.owner = match (wait.kind, tid) {
            (WaitKind::Park, Some(tid)) => {
                let tid = format!("#{tid}");
                match by_id.get(&tid) {
                    Some(&o) if o != i => {
                        if named[&wait.lock.id].is_some() {
                            parked.push((o, wait.lock.clone()));
                        }
                        Owner::Thread(o)
                    }
                    Some(_) => Owner::Unknown,
                    None => Owner::Missing(tid),
                }
            }
            (WaitKind::Park, None) => Owner::Unknown,
            (kind, _) => match owners.get(&wait.lock.id) {
                Some(&Some(o)) if o != i => Owner::Thread(o),
                None if kind == WaitKind::Notify => Owner::Unowned,
                _ => Owner::Unknown,
            },
        };
    }
    // As `jstack -l`, a thread holds the synchronizers that others park on.
    let mut held: HashSet<(usize, String)> = HashSet::new();
    for (owner, lock) in parked {
        if held.insert((owner, lock.id.clone())) {
            dump.threads[owner].holds.push(lock);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(text: &str, room: usize) -> (Vec<String>, usize) {
        let d = parse_capped("x", text, room).remove(0);
        (d.threads.into_iter().map(|t| t.name).collect(), d.omitted_threads)
    }

    #[test]
    fn caps_threads_and_stack_lines() {
        let text = "1\n2026-01-01T00:00:00Z\n21\n\n#1 \"a\"\n      a.B.c\n\n#2 \"b\"\n      a.B.c\n      a.B.d\n      a.B.e\n\n#3 \"c\"\n\n#4 \"d\"\n";
        assert_eq!(kept(text, 4), (vec!["a".into()], 3));
        let json = r#"{"threadDump":{"threadContainers":[{"threads":[{"tid":1,"name":"a"},{"tid":2,"name":"b","stack":["x","x","x","x","x","x"]},{"tid":3,"name":"c"}]}]}}"#;
        assert_eq!(kept(json, 5), (vec!["a".into(), "c".into()], 1));
    }

    #[test]
    fn counts_threads_over_the_cap_and_unlisted_ones() {
        let many = vec!["5"; MAX_THREADS].join(",");
        let json = format!(r#"{{"threadDump":{{"threadContainers":[{{"threads":[{{"tid":1}}],"threadCount":"4"}},{{"threads":[{many},5],"threadCount":2}},{{"threads":[],"threadCount":7}}]}}}}"#);
        // 3 unlisted in the first and 7 in the last; 2 over the cap, and the rest malformed.
        assert_eq!(kept(&json, MAX_LINES), (vec!["#1".into()], 3 + 7 + MAX_THREADS + 1));
    }
}
