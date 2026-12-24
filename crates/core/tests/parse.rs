//! Real dumps of `fixtures/DeadlockDemo.java`: the state of every thread is known.

use dump_core::*;

fn load(name: &str) -> Dump {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    dump_core::load(path.as_ref()).unwrap().remove(0)
}

fn thread<'a>(d: &'a Dump, name: &str) -> &'a Thread {
    d.threads.iter().find(|t| t.name == name).unwrap_or_else(|| panic!("{name} missing"))
}

fn owner<'a>(d: &'a Dump, name: &str) -> Option<&'a str> {
    let wait = thread(d, name).waiting.as_ref().unwrap();
    wait.owner.thread().map(|i| d.threads[i].name.as_str())
}

const EVIL: &str = "evil \"<img src=x onerror=alert(1)>\"";

#[test]
fn both_jvms_give_the_same_picture() {
    for name in ["hotspot21-l-1.txt", "openj9-1.txt"] {
        let d = load(name);
        assert!(d.time.as_deref().unwrap().starts_with("2026-12-23 23:1"), "{name}");
        assert_eq!(owner(&d, "order-writer"), Some("stock-writer"), "{name}");
        assert_eq!(owner(&d, "stock-writer"), Some("order-writer"), "{name}");
        assert_eq!(owner(&d, "juc-a"), Some("juc-b"), "{name}");
        assert_eq!(owner(&d, "juc-b"), Some("juc-a"), "{name}");
        assert_eq!(owner(&d, "order-reader-2"), Some("order-writer"), "{name}");
        assert_eq!(owner(&d, "cache-reader"), Some("cache-loader"), "{name}");
        assert_eq!(owner(&d, "mailbox-consumer"), None, "{name}");
        assert!(thread(&d, "mailbox-consumer").holds.is_empty(), "{name}");
        assert_eq!(thread(&d, "order-writer").state, State::Blocked, "{name}");
        assert_eq!(thread(&d, "juc-a").state, State::Parked, "{name}");
        assert_eq!(thread(&d, "cache-loader").state, State::Sleeping, "{name}");
        assert_eq!(thread(&d, "spinner").state, State::Runnable, "{name}");
        assert_eq!(thread(&d, EVIL).state, State::Sleeping, "{name}");
        assert!(thread(&d, "spinner").waiting.is_none(), "{name}");
        assert!(thread(&d, "spinner").cpu_ms.unwrap() > 100.0, "{name}");
        assert_eq!(thread(&d, "order-writer").top_method(), Some("DeadlockDemo.nested"), "{name}");

        let mut reported: Vec<_> = d.jvm_deadlocks.iter().map(|c| c.len()).collect();
        reported.sort();
        assert_eq!(reported, [2, 2], "{name}");
    }
}

#[test]
fn every_hotspot_thread_is_read_once() {
    let d = load("hotspot21-l-1.txt");
    assert_eq!(d.threads.len(), 28 + 7, "28 Java threads in the SMR list and 7 VM threads");
}

#[test]
fn without_l_the_owner_of_a_reentrant_lock_is_unknown() {
    let d = load("hotspot21-plain.txt");
    assert!(!d.shows_synchronizers);
    assert_eq!(thread(&d, "cache-reader").waiting.as_ref().unwrap().owner, Owner::Unknown);
    assert_eq!(owner(&d, "order-writer"), Some("stock-writer"));
}

#[test]
fn javacore_sections() {
    let d = load("openj9-2.txt");
    assert_eq!(d.cause.as_deref(), Some("Dump Requested By User (00100000) Through com.ibm.jvm.Dump.JavaDump"));
    let heap = d.heap.unwrap();
    assert_eq!((heap.total, heap.used), (8_388_608, 1_436_096));
    assert_eq!(d.native_memory[0].name, "JRE");
    assert_eq!(d.native_memory[0].bytes, 1_123_677_608);
    assert!(d.native_memory.iter().any(|n| n.depth == 4 && n.name == "Java Heap" && n.allocations == 1));
    assert_eq!(d.segments.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Internal Memory", "Class Memory", "JIT Code Cache", "JIT Data Cache"]);
    assert_eq!(d.gc_events.iter().filter(|e| e.text.starts_with("GlobalGC start")).count(), 4);
    assert!(d.arguments.contains(&"-Xmx256m".to_string()));
}

#[test]
fn utf16_from_powershell_redirection() {
    let path = format!("{}/tests/fixtures/hotspot21-plain.txt", env!("CARGO_MANIFEST_DIR"));
    let text = String::from_utf8(std::fs::read(path).unwrap()).unwrap();
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    assert_eq!(parse("a.txt", &decode(&bytes))[0].threads.len(), 35);
}

#[test]
fn a_file_without_dumps_is_an_error() {
    assert!(parse("a.log", "at noon we met\n\"quoted\" text\n").is_empty());
}

#[test]
fn user_limits() {
    let text = "0SECTION       TITLE subcomponent dump routine\n\
        1CIUSERLIMITS  User Limits (in bytes except for NOFILE and NPROC)\n\
        NULL           ------------------------------------------------------------------------\n\
        NULL           type                            soft limit           hard limit\n\
        2CIUSERLIMIT   RLIMIT_AS                        unlimited            unlimited\n\
        2CIUSERLIMIT   RLIMIT_NOFILE                         1024                 4096\n\
        2CIULIMITERR   RLIMIT_NPROC                   unavailable          unavailable\n\
        3XMTHREADINFO      \"main\" J9VMThread:0x1, j9thread_t:0x2, java/lang/Thread:0x3, state:R, prio=5\n";
    let d = parse("x", text).remove(0);
    let rows: Vec<_> = d.limits.iter().map(|l| (l.name.as_str(), l.soft.as_str(), l.hard.as_str())).collect();
    assert_eq!(rows, [("RLIMIT_AS", "unlimited", "unlimited"), ("RLIMIT_NOFILE", "1024", "4096")]);
    assert!(d.info.iter().any(|(k, v)| k == "User limits" && v.starts_with("RLIMIT_NPROC")));
    let windows = load("openj9-1.txt");
    assert!(windows.limits.is_empty());
    assert!(windows.info.contains(&("User limits".into(), "Not supported on this platform".into())));
}

#[test]
fn environment_variables() {
    let text = "0SECTION       TITLE subcomponent dump routine\n\
        1CIENVVARS     Environment Variables\n\
        2CIENVVAR      B=x=y\n\
        2CIENVVAR      EMPTY=\n\
        2CIENVVAR      no equals sign\n\
        2CIENVVAR      A=two words\n\
        3XMTHREADINFO      \"main\" J9VMThread:0x1, state:R, prio=5\n";
    let d = parse("x", text).remove(0);
    let env: Vec<_> = d.env.iter().map(|v| (v.name.as_str(), v.value.as_str())).collect();
    assert_eq!(env, [("B", "x=y"), ("EMPTY", ""), ("A", "two words")]);
    let fixture = load("openj9-1.txt");
    assert_eq!(fixture.env.len(), 6);
    assert_eq!((fixture.env[0].name.as_str(), fixture.env[0].value.as_str()), ("MSYSTEM", "MINGW64"));
    assert!(load("hotspot21-plain.txt").env.is_empty());
}

#[test]
fn loaded_classes_are_summed_per_dump() {
    let classes = |d: &Dump| d.info.iter().filter(|i| i.0 == "Loaded classes").map(|i| i.1.clone()).collect::<Vec<_>>();
    for name in ["openj9-1.txt", "openj9-2.txt"] {
        assert_eq!(classes(&load(name)), ["624"], "{name}");
    }
    let one = |loaded: &str| format!("0SECTION       TITLE subcomponent dump routine\n3XMTHREADINFO      \"main\" J9VMThread:0x1, state:R, prio=5\n{loaded}");
    let line = "3CLNMBRLOADEDCL        Number of loaded classes 7\n3CLNMBRSHAREDCL        Number of shared classes 5\n";
    let dumps = parse("x", &[one(line), one(line), one("")].concat());
    assert_eq!(dumps.iter().map(classes).collect::<Vec<_>>(), [vec!["7".to_string()], vec!["7".to_string()], vec![]]);
}

#[test]
fn current_thread() {
    for name in ["openj9-1.txt", "openj9-2.txt"] {
        let d = load(name);
        assert_eq!(d.current_thread, Some(0), "{name}");
        assert_eq!(d.threads[0].name, "main", "{name}");
    }
    assert_eq!(load("hotspot21-plain.txt").current_thread, None);

    let thread = |name: &str, id: u8| format!("3XMTHREADINFO      \"{name}\" J9VMThread:0x{id}, state:R, prio=5\n");
    let head = "0SECTION       TITLE subcomponent dump routine\n1TISIGINFO     Dump Event \"gpf\" (00002000) received\n1XMCURTHDINFO  Current thread\n";
    let list = "1XMTHDINFO     Thread Details\n";
    let frame = "4XESTACKTRACE                at a/B.c(B.java:1)\n";

    let absent = parse("x", &format!("{head}{list}{}", thread("other", 1))).remove(0);
    assert_eq!(absent.current_thread, None);

    let repeated = parse("x", &format!("{head}{}{list}{}{}{frame}", thread("bad", 2), thread("other", 1), thread("bad", 2))).remove(0);
    assert_eq!((repeated.current_thread, repeated.threads.len()), (Some(0), 2));
    assert_eq!((repeated.threads[0].name.as_str(), repeated.threads[0].frames().count()), ("bad", 1));
    let findings = dump_core::analysis::analyze(&repeated).findings;
    assert_eq!(findings.iter().find(|f| f.title == "The JVM crashed").unwrap().threads, [0]);
}

#[test]
fn the_view_for_the_app_has_the_environment() {
    let mut session = dump_core::session::Session::default();
    assert!(session.open(&[format!("{}/tests/fixtures/openj9-1.txt", env!("CARGO_MANIFEST_DIR"))]).is_empty());
    let view = serde_json::to_value(session.dumps()).unwrap();
    assert_eq!(view[0]["env"][0], serde_json::json!({ "name": "MSYSTEM", "value": "MINGW64" }));
}
