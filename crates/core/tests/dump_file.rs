use dump_core::{analysis::analyze, parse, session::Session, Dump, Format, LineKind, Owner, State, Thread, WaitKind};

const TEXT21: &str = include_str!("fixtures/dumpfile21.txt");
const JSON21: &str = include_str!("fixtures/dumpfile21.json");
const TEXT27: &str = include_str!("fixtures/dumpfile27-synthetic.txt");
const JSON27: &str = include_str!("fixtures/dumpfile27-synthetic.json");

fn one(text: &str) -> Dump {
    let mut dumps = parse("x", text);
    assert_eq!(dumps.len(), 1);
    dumps.remove(0)
}

fn named<'a>(d: &'a Dump, name: &str) -> &'a Thread {
    d.threads.iter().find(|t| t.name == name).unwrap_or_else(|| panic!("no thread {name}"))
}

/// Everything but the position in the file.
fn content(d: &Dump) -> Vec<String> {
    let mut all: Vec<String> = d
        .threads
        .iter()
        // The two files of JDK 21 are two dumps: `main` was in different dumper frames.
        .filter(|t| t.name != "main")
        .map(|t| format!("{:?}", (&t.id, &t.name, t.is_virtual, t.state, &t.raw_state, &t.stack, t.waiting.as_ref().map(|w| (&w.lock, w.kind, &w.owner)).map(|(l, k, o)| (l, k, o.thread().map(|i| &d.threads[i].id))), &t.holds)))
        .collect();
    all.sort();
    all
}

#[test]
fn text_and_json_give_the_same_threads() {
    for (text, json) in [(TEXT21, JSON21), (TEXT27, JSON27)] {
        let (a, b) = (one(text), one(json));
        assert_eq!(a.threads.len(), b.threads.len());
        assert_eq!(content(&a), content(&b));
        assert_eq!((a.format, a.omitted_threads, b.omitted_threads), (Format::DumpToFile, 0, 0));
        assert_eq!(content(&one(&text.replace('\n', "\r\n"))), content(&a));
    }
}

#[test]
fn reads_jdk_21_without_states_or_locks() {
    let d = one(TEXT21);
    assert_eq!((d.shows_states, d.shows_locks, d.shows_synchronizers), (false, false, false));
    assert_eq!(d.time.as_deref(), Some("2026-12-25 18:00:40 UTC"));
    assert_eq!(d.at.unwrap() % 1000, 694);
    assert_eq!(d.jvm, "21.0.8+9-Ubuntu-0ubuntu124.04.1");
    let state = |name| named(&d, name).state;
    assert_eq!(state("virtual-parked"), State::Parked);
    assert_eq!(state("virtual-sleeper"), State::Sleeping);
    assert_eq!(state("cache-loader"), State::Sleeping);
    assert_eq!(state("mailbox-consumer"), State::Waiting);
    assert_eq!(state("order-reader"), State::Unknown);
    assert_eq!(named(&d, "#42").is_virtual, Some(true));
    assert_eq!(named(&d, "#37").is_virtual, None);
    assert!(named(&d, "evil \"<img src=x onerror=alert(1)>\"").native_id.is_empty());
    assert_eq!(named(&d, "order-reader").frames().last(), Some("java.lang.Thread.run(Thread.java:1583)"));
}

#[test]
fn reads_jdk_27_locks_and_park_owners() {
    let d = one(JSON27);
    assert_eq!((d.shows_states, d.shows_locks, d.shows_synchronizers), (true, true, true));
    assert_eq!(analyze(&d).deadlocks.len(), 1);
    assert!(named(&d, "mailbox-consumer").holds.is_empty(), "the monitor it waits on was released");
    assert_eq!(named(&d, "mailbox-consumer").waiting.as_ref().unwrap().owner, Owner::Unowned);
    let reader = named(&d, "cache-reader").waiting.as_ref().unwrap();
    assert_eq!(d.threads[reader.owner.thread().unwrap()].name, "cache-loader");
    assert_eq!(named(&d, "cache-loader").holds.len(), 1);
    assert_eq!(named(&d, "virtual-parked").waiting.as_ref().unwrap().owner, Owner::Unknown);
}

const HEAD: &str = "1\n2026-01-01T00:00:00.5Z\n27\n\n";

#[test]
fn does_not_claim_what_the_dump_does_not_prove() {
    let time = "2026-01-01T00:00:00Z";
    let text = format!(
        "{HEAD}#1 \"notified\" BLOCKED {time}\n    at java.base/java.lang.Object.wait0(Native Method)\n    at a.B.c(B.java:1)\n    - locked <L@1>\n\n\
         #2 \"first\" RUNNABLE {time}\n    at a.B.d(B.java:2)\n    - locked <L@2>\n    - lock is eliminated\n\n\
         #3 \"second\" RUNNABLE {time}\n    at a.B.d(B.java:2)\n    - locked <L@2>\n\n\
         #4 \"blocked\" BLOCKED {time}\n    at a.B.e(B.java:3)\n    - waiting to lock <L@2>\n\n\
         #5 \"self\" WAITING {time}\n    at jdk.internal.misc.Unsafe.park(Native Method)\n    - parking to wait for <S@3>, owner #5\n\n\
         #6 \"orphan\" WAITING {time}\n    - parking to wait for <S@4>, owner #99\n    at app//a.B$$Lambda/0x08.run(Unknown Source)\n"
    );
    let d = one(&text);
    assert!(d.threads.iter().take(4).all(|t| t.holds.is_empty()));
    assert!(named(&d, "notified").waiting.is_none());
    let blocked = named(&d, "blocked").waiting.as_ref().unwrap();
    assert_eq!((blocked.kind, &blocked.owner), (WaitKind::Enter, &Owner::Unknown));
    assert_eq!(named(&d, "first").stack.iter().filter(|l| l.kind == LineKind::Lock).count(), 2);
    assert_eq!(named(&d, "self").waiting.as_ref().unwrap().owner, Owner::Unknown);
    assert_eq!(named(&d, "orphan").waiting.as_ref().unwrap().owner, Owner::Missing("#99".into()));
    assert_eq!(named(&d, "orphan").top_method(), Some("a.B$$Lambda/0x08.run"));
    assert!(analyze(&d).deadlocks.is_empty());
}

#[test]
fn doubtful_owners_hold_nothing() {
    let wait = "    at java.base/java.lang.Object.wait0(Native Method)\n    at a.B.c(B.java:1)\n    - locked <L@1>";
    let park = "    at jdk.internal.misc.Unsafe.park(Native Method)\n    - parking to wait for <S@2>, owner";
    let time = "2026-01-01T00:00:00Z";
    let d = one(&format!(
        "{HEAD}#1 \"notified\" WAITING {time}\n{wait}\n\n#2 \"blocked\" BLOCKED {time}\n    - waiting to lock <L@1>\n\n\
         #3 \"w5\" WAITING {time}\n{park} #5\n\n#4 \"w6\" WAITING {time}\n{park} #6\n\n#5 \"a\" RUNNABLE {time}\n\n#6 \"b\" RUNNABLE {time}\n"
    ));
    assert!(d.threads.iter().all(|t| t.holds.is_empty()));
    assert_eq!(named(&d, "blocked").waiting.as_ref().unwrap().owner, Owner::Unknown);
    assert_eq!(named(&d, "w5").waiting.as_ref().unwrap().owner, Owner::Thread(4));
    assert_eq!(named(&d, "w6").waiting.as_ref().unwrap().owner, Owner::Thread(5));
    let analysis = analyze(&d);
    assert!(analysis.findings.iter().any(|f| f.detail.contains("name different owners")));
    let monitors = analysis.monitors;
    let disputed = monitors.iter().find(|m| m.lock.id == "S@2").unwrap();
    assert_eq!((&disputed.owner, disputed.blocked.len()), (&Owner::Unknown, 2));
}

#[test]
fn damaged_and_hostile_input_never_panics() {
    for text in [TEXT21, JSON21, TEXT27, JSON27] {
        for end in (0..text.len()).step_by(37) {
            parse("x", &String::from_utf8_lossy(&text.as_bytes()[..end]));
        }
    }
    let d = one(&format!("{HEAD}#1 \"two\nlines\"\n      a.B.c(B.java:1)\n\n#2 \"\n\n#3 \"ok\"\n      - locked <\n      - parking to wait for >\n"));
    assert_eq!((d.threads.len(), d.omitted_threads), (1, 2));
    assert!(d.threads[0].frames().next().is_none(), "frames of a bad thread belong to no other");

    let overflow = r#"{"threadDump":{"threadContainers":[{"threads":[5,{"tid":1}],"threadCount":"18446744073709551615"},{"threads":[5],"threadCount":"18446744073709551615"}]}}"#;
    assert_eq!(one(overflow).omitted_threads, usize::MAX);

    let json = r#"{"threadDump":{"time":"é","threadContainers":[{"threads":[5,{},{"tid":[]},{"tid":7,"stack":[],"monitorsOwned":[{"depth":99999999999999999999,"locks":[null,"A@1"]}]}]}]}}"#;
    let d = one(json);
    assert_eq!((d.threads.len(), d.omitted_threads, d.threads[0].name.as_str()), (1, 3, "#7"));
    for bad in ["{\"threadDump\"", "{\"threadDump\":1}", &format!("{{\"threadDump\":{}", "[".repeat(100_000))] {
        assert!(parse("x", bad).is_empty());
    }
}

#[test]
fn a_thread_of_minified_json_shows_only_its_own_source() {
    let file = std::env::temp_dir().join(format!("dump-file-{}.json", std::process::id()));
    std::fs::write(&file, JSON27.split('\n').map(str::trim).collect::<String>()).unwrap();
    let mut session = Session::default();
    assert!(session.open(&[file.to_string_lossy().into_owned()]).is_empty());
    std::fs::remove_file(&file).unwrap();
    let id = serde_json::to_value(session.dumps()).unwrap()[0]["id"].as_u64().unwrap() as usize;
    let source = serde_json::to_value(session.thread(id, 1).unwrap()).unwrap()["source"].as_str().unwrap().to_string();
    assert!(source.starts_with('{') && source.ends_with('}'), "{source}");
    assert_eq!(serde_json::from_str::<serde_json::Value>(&source).unwrap()["name"], "Signal Dispatcher");
}
