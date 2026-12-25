//! The dumps as CSV or JSON, for other tools. Neither holds `info`, `arguments`,
//! `env` or `path`, which can carry secrets.

use crate::analysis::{Analysis, Finding, Monitor, Severity};
use crate::{Dump, Format, Lock, Owner, Thread};
use serde::Serialize;

const COLUMNS: &str = "dump,time,thread,thread_id,native_id,virtual,severity,state,raw_state,daemon,priority,cpu_ms,allocated_bytes,top_frame,waits_for,owner,holds";

/// One row per thread per dump.
pub fn csv(dumps: &[(&Dump, &Analysis)]) -> String {
    let mut out = format!("{COLUMNS}\r\n");
    for (dump, analysis) in dumps {
        for (t, severity) in dump.threads.iter().zip(&analysis.severity) {
            let owner = t.waiting.as_ref().map_or("", |w| match &w.owner {
                Owner::Thread(i) => dump.threads.get(*i).map_or("", |o| &o.name),
                Owner::Missing(name) => name,
                Owner::Unowned | Owner::Unknown => "",
            });
            let lock = |l: &Lock| lock(dump.format, l);
            let holds: Vec<String> = t.holds.iter().map(lock).collect();
            let row = [
                text(&dump.label),
                text(dump.time.as_deref().unwrap_or_default()),
                text(&t.name),
                text(&t.id),
                text(&t.native_id),
                t.is_virtual.map(|v| v.to_string()).unwrap_or_default(),
                format!("{severity:?}").to_lowercase(),
                format!("{:?}", t.state).to_lowercase(),
                text(&t.raw_state),
                t.daemon.map(|d| d.to_string()).unwrap_or_default(),
                t.priority.map(|p| p.to_string()).unwrap_or_default(),
                t.cpu_ms.map(|c| c.to_string()).unwrap_or_default(),
                t.allocated.map(|a| a.to_string()).unwrap_or_default(),
                text(t.frames().next().unwrap_or_default()),
                text(&t.waiting.as_ref().map(|w| lock(&w.lock)).unwrap_or_default()),
                text(owner),
                text(&holds.join("; ")),
            ];
            out += &row.join(",");
            out += "\r\n";
        }
    }
    out
}

/// `class@address`, or the class alone when the dump gives no address.
fn lock(format: Format, lock: &Lock) -> String {
    match lock.id.as_str() {
        "" => lock.class.clone(),
        // A dump_to_file id already starts with the class.
        id if format == Format::DumpToFile => id.to_string(),
        id => format!("{}@{id}", lock.class),
    }
}

/// A cell of text from a dump: never a spreadsheet formula, quoted as RFC 4180 says.
fn text(value: &str) -> String {
    // Where the list separator is `;`, Excel starts a new cell there too, so those starts are guarded as well.
    let mut safe = String::with_capacity(value.len());
    let mut start = true;
    for c in value.chars() {
        if start && matches!(c, '=' | '+' | '-' | '@' | '\t' | '\r') {
            safe.push('\'');
        }
        start = matches!(c, ';' | '\r' | '\n') || start && c == '"';
        safe.push(c);
    }
    if safe.contains([',', '"', '\r', '\n']) {
        format!("\"{}\"", safe.replace('"', "\"\""))
    } else {
        safe
    }
}

#[derive(Serialize)]
struct Export<'a> {
    version: u32,
    dumps: Vec<ExportDump<'a>>,
}

#[derive(Serialize)]
struct ExportDump<'a> {
    label: &'a str,
    format: Format,
    time: Option<&'a str>,
    jvm: &'a str,
    cause: Option<&'a str>,
    shows_states: bool,
    shows_locks: bool,
    omitted_threads: usize,
    threads: Vec<ExportThread<'a>>,
    deadlocks: &'a [Vec<usize>],
    monitors: &'a [Monitor],
    findings: &'a [Finding],
}

#[derive(Serialize)]
struct ExportThread<'a> {
    #[serde(flatten)]
    thread: &'a Thread,
    severity: Severity,
}

pub fn json(dumps: &[(&Dump, &Analysis)]) -> Result<String, String> {
    let dumps = dumps
        .iter()
        .map(|(d, a)| ExportDump {
            label: &d.label,
            format: d.format,
            time: d.time.as_deref(),
            jvm: &d.jvm,
            cause: d.cause.as_deref(),
            shows_states: d.shows_states,
            shows_locks: d.shows_locks,
            omitted_threads: d.omitted_threads,
            threads: d.threads.iter().zip(&a.severity).map(|(thread, &severity)| ExportThread { thread, severity }).collect(),
            deadlocks: &a.deadlocks,
            monitors: &a.monitors,
            findings: &a.findings,
        })
        .collect();
    serde_json::to_string(&Export { version: 1, dumps }).map_err(|e| format!("Cannot write the JSON: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::analyze;
    use crate::{EnvVar, LineKind, StackLine, State, Wait, WaitKind};

    fn dump() -> Dump {
        let mut dump = Dump::new(Format::HotSpot, "SECRET-path");
        dump.label = "a,b.txt".into();
        dump.info.push(("Command line".into(), "java -Dpassword=SECRET-info Main".into()));
        dump.arguments.push("-Dpassword=SECRET-argument".into());
        dump.env.push(EnvVar { name: "TOKEN".into(), value: "SECRET-env".into() });
        let lock = Lock { id: "0x1".into(), class: "java.lang.Object".into() };
        let mut holder = Thread::new("=HYPERLINK(\"x\")".into(), 1);
        holder.holds.push(lock.clone());
        holder.state = State::Runnable;
        holder.cpu_ms = Some(1.5);
        holder.stack.push(StackLine { kind: LineKind::Frame, text: "a.B.c(B.java:1)".into() });
        let mut waiter = Thread::new("two\nlines".into(), 2);
        waiter.stack.push(StackLine { kind: LineKind::Frame, text: "a.B.d".into() });
        waiter.waiting = Some(Wait { lock, kind: WaitKind::Enter, owner: Owner::Thread(0) });
        dump.threads = vec![holder, waiter];
        dump
    }

    #[test]
    fn csv_quotes_and_defuses_formulas() {
        let d = dump();
        let out = csv(&[(&d, &analyze(&d))]);
        let rows: Vec<&str> = out.split("\r\n").collect();
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0], COLUMNS);
        assert!(rows[1].starts_with("\"a,b.txt\",,\"'=HYPERLINK(\"\"x\"\")\",,,,"), "{}", rows[1]);
        assert!(rows[1].ends_with(",1.5,,a.B.c(B.java:1),,,java.lang.Object@0x1"), "{}", rows[1]);
        assert!(rows[2].contains("\"two\nlines\""));
        assert!(rows[2].ends_with(",a.B.d,java.lang.Object@0x1,\"'=HYPERLINK(\"\"x\"\")\","), "{}", rows[2]);
        for start in ["+1", "-1", "@a", "\ta", "\ra"] {
            assert!(text(start).trim_start_matches('"').starts_with('\''), "{start:?}");
        }
        assert_eq!(text("a-b"), "a-b");
        assert_eq!(text("x;=cmd|'/C calc'!A0;"), "x;'=cmd|'/C calc'!A0;");
        assert_eq!(text("x;\"=cmd"), "\"x;\"\"'=cmd\"");
        assert_eq!(text("x\n@a"), "\"x\n'@a\"");
    }

    #[test]
    fn csv_and_json_of_a_dump_to_file_invent_nothing() {
        let mut d = Dump::new(Format::DumpToFile, "x");
        let mut t = Thread::new("t".into(), 1);
        t.holds.push(Lock { id: "a.B@1f".into(), class: "a.B".into() });
        d.threads = vec![t];
        let a = analyze(&d);
        // virtual, severity, state, raw_state, daemon
        let out = csv(&[(&d, &a)]);
        assert!(out.contains(",t,,,,internal,unknown,,,") && out.ends_with(",a.B@1f\r\n") && !out.contains("a.B@a.B"), "{out}");
        assert!(json(&[(&d, &a)]).unwrap().contains("\"daemon\":null"));
    }

    #[test]
    fn json_leaves_secrets_out() {
        let d = dump();
        let out = json(&[(&d, &analyze(&d))]).unwrap();
        assert!(!out.contains("SECRET"), "{out}");
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["version"], 1);
        let t = &v["dumps"][0]["threads"][1];
        assert_eq!((&t["name"], &t["severity"]), (&"two\nlines".into(), &"blocked".into()));
        assert!(t.as_object().unwrap().contains_key("virtual"));
        assert_eq!(v["dumps"][0]["monitors"][0]["owner"]["value"], 0);
    }
}
