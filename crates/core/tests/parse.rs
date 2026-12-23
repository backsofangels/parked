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
