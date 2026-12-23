use dump_core::analysis::*;
use dump_core::compare::*;
use dump_core::*;

fn load(name: &str) -> (Dump, Analysis) {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    let dump = dump_core::load(path.as_ref()).unwrap().remove(0);
    let analysis = analyze(&dump);
    (dump, analysis)
}

fn names(d: &Dump, threads: &[usize]) -> Vec<String> {
    let mut names: Vec<_> = threads.iter().map(|i| d.threads[*i].name.clone()).collect();
    names.sort();
    names
}

#[test]
fn finds_both_deadlocks_and_who_is_behind() {
    for file in ["hotspot21-l-1.txt", "openj9-1.txt"] {
        let (d, a) = load(file);
        let mut cycles: Vec<_> = a.deadlocks.iter().map(|c| names(&d, c)).collect();
        cycles.sort();
        assert_eq!(cycles, [["juc-a", "juc-b"], ["order-writer", "stock-writer"]], "{file}");

        let orders = &a.monitors[0];
        assert_eq!(d.threads[orders.owner.thread().unwrap()].name, "order-writer", "{file}");
        assert_eq!(names(&d, &orders.blocked), ["order-reader-1", "order-reader-2", "order-reader-3", "stock-writer"], "{file}");
        assert_eq!(orders.behind, 5, "{file}: three readers and both writers");

        let titles: Vec<_> = a.findings.iter().map(|f| f.title.as_str()).collect();
        assert_eq!(titles.iter().filter(|t| **t == "Deadlock: 2 threads wait for each other").count(), 2, "{file}");
        assert!(titles.contains(&"cache-loader holds back 1 thread"), "{file}: {titles:?}");
        assert!(a.findings.iter().any(|f| f.detail.contains("3 more threads are stuck behind them")), "{file}");

        let count = |s| a.severity.iter().filter(|x| **x == s).count();
        assert_eq!((count(Severity::Deadlocked), count(Severity::Blocked)), (4, 4), "{file}");
    }
}

#[test]
fn unknown_owners_are_reported_not_guessed() {
    let (_, a) = load("hotspot21-plain.txt");
    assert_eq!(a.deadlocks.len(), 1, "the monitor deadlock is visible without -l");
    let titles: Vec<_> = a.findings.iter().map(|f| f.title.as_str()).collect();
    assert!(titles.contains(&"The JVM reports a deadlock of 2 threads"), "{titles:?}");
    assert!(titles.contains(&"Unknown lock owner for 3 threads waiting on java.util.concurrent"), "{titles:?}");
}

#[test]
fn compares_threads_across_dumps() {
    for (first, second) in [("hotspot21-l-1.txt", "hotspot21-l-2.txt"), ("openj9-1.txt", "openj9-2.txt")] {
        let (a, b) = (load(first), load(second));
        let c = compare(&[(&a.0, &a.1), (&b.0, &b.1)]);
        let row = |name: &str| c.threads.iter().find(|r| r.name == name).unwrap();
        assert_eq!(row("order-writer").suspect, Some("Deadlocked"), "{first}");
        assert_eq!(row("order-reader-1").suspect, Some("Blocked at the same frame"), "{first}");
        assert_eq!(row("spinner").suspect, Some("Running the same code, using CPU"), "{first}");
        assert_eq!(row("cache-loader").suspect, Some("Waiting at the same frame"), "{first}");
        assert_eq!(row("Thread-0").suspect, None, "{first}: an idle pool worker is normal");
        assert!(row("spinner").cpu_delta_ms.unwrap() > 1000.0, "{first}");
        assert!((1.0..10.0).contains(&c.seconds.unwrap()), "{first}");
        assert_eq!(c.monitors[0].cells.iter().flatten().map(|m| m.blocked).collect::<Vec<_>>(), [4, 4], "{first}");
    }
}

#[test]
fn a_thread_that_ended_keeps_its_row() {
    let (a, b) = (load("openj9-1.txt"), load("openj9-2.txt"));
    let c = compare(&[(&a.0, &a.1), (&b.0, &b.1)]);
    let row = c.threads.iter().find(|r| r.name == "short-lived").unwrap();
    assert!(row.cells[0].is_some() && row.cells[1].is_none());
    let gc = c.gc.unwrap();
    assert_eq!(gc.collections, 4, "events present in both histories count once");
    assert!(gc.per_minute(gc.collections).unwrap() > 0.0);
}

#[test]
fn ten_thousand_threads_stay_fast() {
    let mut text = String::from("2024-01-02 03:04:05\nFull thread dump X (1):\n\n");
    for i in 0..10_000 {
        let lock = i / 10 * 10;
        let held = if i == lock { format!("\t- locked <0x{lock:x}1> (a L)\n") } else { format!("\t- waiting to lock <0x{lock:x}1> (a L)\n") };
        let state = if i == lock { "RUNNABLE" } else { "BLOCKED (on object monitor)" };
        text += &format!("\"t-{i}\" #{i} prio=5 tid=0x{i:x} nid=0x1 runnable [0x2]\n   java.lang.Thread.State: {state}\n\tat a.B.c(B.java:1)\n{held}\n");
    }
    let start = std::time::Instant::now();
    let dump = parse("big", &text).remove(0);
    let a = analyze(&dump);
    let c = compare(&[(&dump, &a), (&dump, &a), (&dump, &a)]);
    assert_eq!((a.monitors.len(), a.monitors[0].behind, c.threads.len()), (1000, 9, 10_000));
    assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
}

#[test]
fn waiting_for_a_signal_is_not_a_deadlock() {
    // `a` released X in wait(); `b` took it and now needs Y, which `a` holds.
    let text = "\"a\" #1 prio=5 tid=0x1 nid=0x1 in Object.wait() [0x2]\n   java.lang.Thread.State: WAITING (on object monitor)\n\tat java.lang.Object.wait(Native Method)\n\t- waiting on <0x0a> (a X)\n\tat a.B.c(B.java:1)\n\t- locked <0x0a> (a X)\n\t- locked <0x0b> (a Y)\n\n\"b\" #2 prio=5 tid=0x2 nid=0x2 waiting for monitor entry [0x2]\n   java.lang.Thread.State: BLOCKED (on object monitor)\n\tat a.B.d(B.java:1)\n\t- waiting to lock <0x0b> (a Y)\n\t- locked <0x0a> (a X)\n";
    let a = analyze(&parse("x", text)[0]);
    assert!(a.deadlocks.is_empty());
    assert_eq!(a.severity, [Severity::Waiting, Severity::Blocked]);
}
