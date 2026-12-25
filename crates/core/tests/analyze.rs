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
        assert_eq!(row("spinner").suspect, Some("Busy in the same code"), "{first}");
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
        text += &format!("\"WebContainer : {i}\" #{i} prio=5 tid=0x{i:x} nid=0x1 runnable [0x2]\n   java.lang.Thread.State: {state}\n\tat a.B.c(B.java:1)\n{held}\tat javax.servlet.http.HttpServlet.service(H.java:1)\n\n");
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

#[test]
fn every_finding_of_the_fixtures_has_advice() {
    for file in ["hotspot21-l-1.txt", "hotspot21-l-2.txt", "hotspot21-plain.txt", "openj9-1.txt", "openj9-2.txt"] {
        let (_, a) = load(file);
        assert!(!a.findings.is_empty() && a.findings.iter().all(|f| !f.advice.is_empty()), "{file}");
    }
    // Synchronized and java.util.concurrent cycles get different advice.
    for file in ["hotspot21-l-1.txt", "openj9-1.txt"] {
        let (d, a) = load(file);
        let advice = |name: &str| a.findings.iter().find(|f| f.title.starts_with("Deadlock") && names(&d, &f.threads).iter().any(|n| n == name)).unwrap().advice;
        assert!(advice("order-writer").contains("cannot be interrupted"), "{file}");
        assert!(advice("juc-a").starts_with("Usually only a restart ends this. To stop") && advice("juc-a").contains("tryLock"), "{file}");
    }
}

#[test]
fn advice_fits_the_cause() {
    const JAVACORE: &str = "0SECTION       TITLE subcomponent dump routine\n";
    let core = |lines: &str| format!("{JAVACORE}{lines}");
    let thread = |name: &str, id: u32| format!("3XMTHREADINFO      \"{name}\" J9VMThread:0x{id:016X}, omrthread_t:0x1, java/lang/Thread:0x2, state:R, prio=5\n4XESTACKTRACE                at a/B.c(B.java:1)\n");
    let event = |event: &str| core(&format!("1TISIGINFO     Dump Event {event} received\n{}", thread("t", 1)));
    let oom = |detail: &str| event(&format!("\"systhrow\" (00040000) Detail \"java/lang/OutOfMemoryError\" \"{detail}\""));
    let blocked_on = |owner: &str| core(&format!("{}3XMTHREADBLOCK     Blocked on: a/L@0x1 Owned by: {owner}\n", thread("w", 1)));
    // A HotSpot holder of lock 0x0a, in the given state, with one thread blocked on it.
    let holder = |state: &str, extra: &str| {
        format!("\"h\" #1 prio=5 tid=0x1 nid=0x1 runnable [0x2]\n   java.lang.Thread.State: {state}\n\tat a.B.c(B.java:1)\n{extra}\t- locked <0x0a> (a L)\n\n\"w\" #2 prio=5 tid=0x2 nid=0x2 waiting for monitor entry [0x2]\n   java.lang.Thread.State: BLOCKED (on object monitor)\n\tat a.B.d(B.java:2)\n\t- waiting to lock <0x0a> (a L)\n")
    };
    let class_init = |name: &str, id: u32, other: &str| format!("{}3XMTHREADBLOCK     Waiting on: java/lang/J9VMInternals$ClassInitializationLock@0x{id} Owned by: <unowned> Initializing thread: \"{other}\"\n", thread(name, id));

    let cases = [
        (oom("Java heap space"), "ran out of memory", "Find what fills the heap"),
        (oom("Failed to create a thread: retVal -1"), "ran out of memory", "could not start a new thread"),
        (oom("native memory exhausted"), "ran out of memory", "outside the Java heap"),
        (oom("GC overhead limit exceeded"), "ran out of memory", "Find what fills the heap"),
        (oom("Direct buffer memory"), "ran out of memory", "Read the full OutOfMemoryError"),
        (event("\"gpf\" (00002000)"), "crashed", "GPINFO"),
        (event("\"abort\" (00004000)"), "crashed", "An abort can come"),
        (core(&format!("1STHEAPTOTAL   Total memory: 100 (0x64)\n1STHEAPINUSE   Total memory in use: 90 (0x5A)\n{}", thread("t", 1))), "heap is 90% full", "not yet a problem"),
        (holder("RUNNABLE", ""), "h holds back", "stack does not change"),
        (holder("TIMED_WAITING (sleeping)", ""), "h holds back", "It sleeps"),
        (holder("WAITING (parking)", ""), "h holds back", "in a waiting state"),
        (holder("BLOCKED (on object monitor)", "\t- waiting to lock <0x0b> (a M)\n"), "h holds back", "needs another lock"),
        (core("3LKMONOBJECT       a/L@0x1: Flat locked by \"h\" (J9VMThread:0x0000000000000001), entry count 1\n3LKWAITER                \"w\" (J9VMThread:0x0000000000000002)\n3XMTHREADINFO      \"h\" J9VMThread:0x0000000000000001, state:R, prio=5\n3XMTHREADINFO      \"w\" J9VMThread:0x0000000000000002, state:B, prio=5\n"), "h holds back", "does not show why"),
        (blocked_on("\"ghost\" (J9VMThread:0x0000000000999900, java/lang/Thread:0x3)"), "No visible owner", "Search the dump file for that owner"),
        (blocked_on("<unowned>"), "No visible owner", "released just before the dump"),
        (blocked_on("<unknown>"), "No visible owner", "virtual thread"),
        (core(&format!("{}{}", class_init("a", 1, "b"), class_init("b", 2, "a"))), "Deadlock", "static initializers"),
        (core(&format!("1LKDEADLOCK    Deadlock detected !!!\n2LKDEADLOCKTHR  Thread \"t\" (0x1)\n{}", thread("t", 1))), "JVM reports a deadlock", "Deadlock detected"),
        (core(&format!("1CIJAVAVERSION JRE 1.6.0 Linux\n{}", thread("t", 1))), "may have been running", "by their stack"),
    ];
    for (text, title, advice) in cases {
        let a = analyze(&parse("x", &text)[0]);
        let found = a.findings.iter().find(|f| f.title.contains(title)).unwrap_or_else(|| panic!("{title}: {text}"));
        assert!(found.advice.contains(advice), "{title}: {}", found.advice);
    }

    let detail = |owner: &str| analyze(&parse("x", &blocked_on(owner))[0]).findings[0].detail.clone();
    assert!(detail("\"ghost\" (J9VMThread:0x0000000000999900)").starts_with("The dump gives the owner as 0x999900,"));
    assert_eq!(detail("<unowned>"), "The dump shows this lock without an owner.");
    let (_, plain) = load("hotspot21-plain.txt");
    assert!(plain.findings.iter().any(|f| f.detail == "This dump does not list the owners of java.util.concurrent locks."));
}

#[test]
fn an_unknown_owner_does_not_depend_on_thread_order() {
    let waiter = "\"w\" #1 prio=5 tid=0x1 nid=0x1 in Object.wait() [0x2]\n   java.lang.Thread.State: WAITING (on object monitor)\n\tat java.lang.Object.wait(Native Method)\n\t- waiting on <0x0a> (a L)\n\tat a.B.c(B.java:1)\n\t- locked <0x0a> (a L)\n\n";
    let blocked = "\"b\" #2 prio=5 tid=0x2 nid=0x2 waiting for monitor entry [0x3]\n   java.lang.Thread.State: BLOCKED (on object monitor)\n\tat a.B.d(B.java:2)\n\t- waiting to lock <0x0a> (a L)\n\n";
    for text in [format!("{waiter}{blocked}"), format!("{blocked}{waiter}")] {
        assert_eq!(analyze(&parse("x", &text)[0]).monitors[0].owner, Owner::Unknown, "{text}");
    }
}

#[test]
fn a_heap_that_ran_out_is_not_also_called_harmless() {
    for (detail, listed) in [("Java heap space", false), ("GC overhead limit exceeded", false), ("native memory exhausted", true)] {
        let text = format!("0SECTION       TITLE subcomponent dump routine\n1TISIGINFO     Dump Event \"systhrow\" (00040000) Detail \"java/lang/OutOfMemoryError\" \"{detail}\" received\n1STHEAPTOTAL   Total memory: 100 (0x64)\n1STHEAPINUSE   Total memory in use: 95 (0x5F)\n3XMTHREADINFO      \"t\" J9VMThread:0x0000000000000001, state:R, prio=5\n");
        let a = analyze(&parse("x", &text)[0]);
        assert_eq!(a.findings.iter().any(|f| f.title.starts_with("Java heap is")), listed, "{detail}");
    }
}

#[test]
fn a_cycle_through_class_initialization_and_a_lock_names_both() {
    // `a` initializes a class and needs the lock that `b` holds while it uses that class.
    let text = "0SECTION       TITLE subcomponent dump routine\n3XMTHREADINFO      \"a\" J9VMThread:0x0000000000000001, state:B, prio=5\n3XMTHREADBLOCK     Blocked on: a/L@0x1 Owned by: \"b\" (J9VMThread:0x0000000000000002)\n4XESTACKTRACE                at a/B.c(B.java:1)\n3XMTHREADINFO      \"b\" J9VMThread:0x0000000000000002, state:CW, prio=5\n3XMTHREADBLOCK     Waiting on: java/lang/J9VMInternals$ClassInitializationLock@0x2 Owned by: <unowned> Initializing thread: \"a\"\n4XESTACKTRACE                at a/B.d(B.java:2)\n";
    let a = analyze(&parse("x", text)[0]);
    assert_eq!(a.deadlocks.len(), 1);
    let advice = a.findings.iter().find(|f| f.title.starts_with("Deadlock")).unwrap().advice;
    assert!(advice.contains("do not take locks inside a static initializer"), "{advice}");
}

#[test]
fn a_park_on_an_owner_missing_from_the_dump_is_blocked() {
    let park = |owner: &str| analyze(&parse("x", &format!("0SECTION       TITLE subcomponent dump routine\n3XMTHREADINFO      \"w\" J9VMThread:0x0000000000000001, state:P, prio=5\n3XMTHREADBLOCK     Parked on: java/util/concurrent/locks/ReentrantLock$NonfairSync@0x1 Owned by: {owner}\n4XESTACKTRACE                at a/B.c(B.java:1)\n"))[0]);
    let a = park("\"ghost\" (J9VMThread:0x0000000000999900, java/lang/Thread:0x3)");
    assert_eq!(a.severity, [Severity::Blocked]);
    assert_eq!(a.monitors[0].blocked, [0]);
    assert_eq!(a.findings[0].title, "No visible owner for ReentrantLock, needed by 1 thread");
    let a = park("<unknown>");
    assert_eq!(a.severity, [Severity::Waiting]);
    assert!(a.findings.is_empty());
}

#[test]
fn compare_names_an_owner_missing_from_the_dump() {
    let dump = parse("x", "0SECTION       TITLE subcomponent dump routine\n3XMTHREADINFO      \"w\" J9VMThread:0x0000000000000001, state:B, prio=5\n3XMTHREADBLOCK     Blocked on: a/L@0x1 Owned by: \"ghost\" (J9VMThread:0x0000000000999900, java/lang/Thread:0x3)\n").remove(0);
    let analysis = analyze(&dump);
    let c = compare(&[(&dump, &analysis)]);
    assert_eq!(c.monitors[0].cells[0].as_ref().unwrap().owner.as_deref(), Some("0x999900"));
}

#[test]
fn one_dump_has_no_hang_suspects() {
    for file in ["hotspot21-l-1.txt", "openj9-1.txt"] {
        let (d, a) = load(file);
        let c = compare(&[(&d, &a)]);
        assert_eq!(c.threads.len(), d.threads.len(), "{file}");
        assert!(c.threads.iter().all(|r| r.suspect.is_none() && r.cpu_delta_ms.is_none()), "{file}");
        assert!(!c.monitors.is_empty(), "{file}");
    }
}

/// A javacore with these lines around one thread.
fn javacore(before: &str, after: &str) -> (Dump, Analysis) {
    let text = format!("0SECTION       TITLE subcomponent dump routine\n{before}3XMTHREADINFO      \"t\" J9VMThread:0x1, state:R, prio=5\n{after}");
    let dump = parse("x", &text).remove(0);
    let analysis = analyze(&dump);
    (dump, analysis)
}

#[test]
fn reads_heap_sizes_from_arguments_or_the_command_line() {
    let sizes = |lines: &str| {
        let d = javacore(lines, "").0;
        (d.max_heap, d.initial_heap)
    };
    let arguments = |list: &[&str]| sizes(&list.iter().map(|a| format!("2CIUSERARG               {a}\n")).collect::<String>());
    assert_eq!(arguments(&["-Xmx1g", "-Xms512K", "-XX:MaxHeapSize=2G", "-XX:InitialHeapSize=4096", "-Xmxcl25", "-Xmso256k"]), (Some(2 << 30), Some(4096)));
    assert_eq!(arguments(&["-XX:MaxHeapSize=1t", "-Xmx3m"]), (Some(3 << 20), None));
    assert_eq!(arguments(&["-Xmx99999999999999999999", "-Xms18446744073709551615g", "-Xmx0", "-Xmx", "-Xms\u{e9}", "-XX:MaxRAMPercentage=75"]), (None, None));
    let command = |line: &str| sizes(&format!("1CICMDLINE     {line}\n"));
    assert_eq!(command("C:\\Program Files\\Java\\bin\\java.exe -Xms1m -cp a.jar -Xmx2m Main -Xmx9g"), (Some(2 << 20), Some(1 << 20)));
    assert_eq!(command("/usr/bin/java -jar a.jar -Xmx9g"), (None, None));
    assert_eq!(command("java Main -Xmx9g"), (None, None));
    let (dump, analysis) = javacore("2CIUSERARG               -Xmx1g\n", "");
    let html = dump_core::report::report(&[(&dump, &analysis)]);
    assert!(html.contains("<dt>Maximum heap (-Xmx)</dt><dd>1.00 GB</dd>") && !html.contains("Initial heap"));
}

#[test]
fn the_heap_is_judged_against_the_maximum_when_known() {
    let finding = |max: &str, used: u64| {
        let heap = format!("2CIUSERARG               {max}\n1STHEAPTOTAL   Total memory: 100 (0x64)\n1STHEAPINUSE   Total memory in use: {used} (0x0)\n");
        javacore(&heap, "").1.findings.into_iter().find(|f| f.title.starts_with("Java heap is"))
    };
    assert!(finding("-Xmx1000", 95).is_none());
    let full = finding("-Xmx100", 90).unwrap();
    assert_eq!(full.title, "Java heap is 90% full");
    assert!(full.detail.contains("maximum heap") && full.advice.contains("cannot grow"));
    assert!(finding("-Xmx100", u64::MAX).is_some());
    assert!(finding("-Xfuture", u64::MAX).is_some());
    let args = |max: &str, soft: &str| format!("{max}\n2CIUSERARG               {soft}");
    let soft = finding(&args("-Xmx1000", "-Xsoftmx100"), 95).unwrap();
    assert!(soft.detail.contains("(-Xsoftmx)"), "{}", soft.detail);
    assert!(finding("-Xsoftmx100", 95).unwrap().detail.contains("(-Xsoftmx)"));
    assert!(finding(&args("-Xmx100", "-Xsoftmx1000"), 95).unwrap().detail.contains("(-Xmx)"));
    assert!(finding(&args("-Xmx100", "-Xsoftmxbad"), 95).unwrap().detail.contains("(-Xmx)"));
}

#[test]
fn an_out_of_memory_error_shows_the_last_failed_allocation() {
    const OOM: &str = "1TISIGINFO     Dump Event \"systhrow\" (00040000) Detail \"java/lang/OutOfMemoryError\" \"Java heap space\" received\n";
    const CLASSES: &str = "3CLTEXTCLASS           [Ljava/lang/String;(0x00000000001EFE00 shared)\n";
    let history = |tag: &str, call: &str, bytes: u64, class: &str| {
        format!("{tag}     22:11:11:974562015 GMT j9mm.101 -   {call}() returning NULL! {bytes} bytes requested for object of class {class} from memory space 'Generational' id=00000281E2B622C0\n")
    };
    let detail = |before: &str| {
        let (dump, a) = javacore(&format!("{OOM}{before}"), CLASSES);
        (a.findings[0].detail.clone(), dump.gc_events.len())
    };
    let plain = detail("").0;
    assert!(plain.contains("\"Java heap space\""), "{plain}");

    let newest_first = history("3STHSTTYPE", "J9AllocateIndexableObject", 2_097_152, "00000000001EFE00") + &history("3STHSTTYPE", "J9AllocateObject", 16, "1");
    assert_eq!(detail(&newest_first), (format!("{plain}. Last failed allocation in the trace history: 2.0 MB for class [Ljava.lang.String; from memory space 'Generational'."), 2));
    // Only in the history of the thread, with a class the dump does not list.
    let thread = history("3XEHSTTYPE", "J9AllocateObject", 16, "0X0000000000000BAD");
    assert_eq!(detail(&thread), (format!("{plain}. Last failed allocation in the trace history: 16 B from memory space 'Generational'."), 0));
    // A failed heap allocation says nothing about other kinds of OutOfMemoryError.
    for other in ["Failed to create a thread: retVal -1", "native memory exhausted", "Direct buffer memory"] {
        let (_, a) = javacore(&format!("{}{newest_first}", OOM.replace("Java heap space", other)), CLASSES);
        assert!(!a.findings[0].detail.contains("Last failed allocation"), "{other}");
    }
    assert_eq!(detail("3STHSTTYPE     1:2:3:4 GMT j9mm.101 -   J9AllocateObject() returning NULL! x bytes\n").0, plain);
}

/// A javacore with one thread per `(name, state, frames)`, top frame first.
fn server(threads: &[(&str, &str, &[&str])]) -> (Dump, Analysis) {
    let mut text = String::from("0SECTION       TITLE subcomponent dump routine\n");
    for (i, (name, state, frames)) in threads.iter().enumerate() {
        text += &format!("3XMTHREADINFO      \"{name}\" J9VMThread:0x{}, state:{state}, prio=5\n", i + 1);
        for f in *frames {
            text += &format!("4XESTACKTRACE                at {f}(X.java:1)\n");
        }
    }
    let dump = parse("x", &text).remove(0);
    let analysis = analyze(&dump);
    (dump, analysis)
}

const IDLE: &[&str] = &["java/lang/Object.wait", "com/ibm/ws/util/BoundedBuffer.waitGet_", "com/ibm/ws/util/BoundedBuffer.take", "com/ibm/ws/util/ThreadPool.getTask", "com/ibm/ws/util/ThreadPool$Worker.run"];
const BUSY: &[&str] = &["app/Job.run", "com/ibm/ws/util/ThreadPool$Worker.run"];

#[test]
fn groups_pool_threads_by_name() {
    let (_, a) = server(&[
        ("WebContainer : 0", "CW", IDLE),
        ("WebContainer : DMN1", "R", BUSY),
        ("Default Executor-thread-3", "R", BUSY),
        ("Default Executor-thread-12", "R", BUSY),
        ("alone-thread-1", "R", BUSY),
        (" : 1", "R", BUSY),
        (" : 2", "R", BUSY),
        ("x : DMN", "R", BUSY),
        ("x : DMN", "R", BUSY),
        ("-thread-", "R", BUSY),
        ("-thread-", "R", BUSY),
    ]);
    let pools: Vec<_> = a.pools.iter().map(|p| (p.name.as_str(), p.total, p.idle, p.busy)).collect();
    assert_eq!(pools, [("Default Executor", 2, 0, 2), ("WebContainer", 2, 1, 1)]);
}

#[test]
fn reports_a_request_pool_without_an_idle_thread() {
    let full = |pool: &str, n: usize, last: &[&str]| {
        let names: Vec<String> = (0..n).map(|i| format!("{pool} : {i}")).collect();
        let threads: Vec<(&str, &str, &[&str])> = names.iter().enumerate().map(|(i, name)| if i + 1 == n { (name.as_str(), "CW", last) } else { (name.as_str(), "R", BUSY) }).collect();
        server(&threads).1.findings
    };
    let found = full("WebContainer", 4, BUSY);
    assert_eq!(found[0].title, "No idle thread in pool WebContainer");
    assert_eq!(found[0].detail, "No idle thread: 4 of 4 busy; the dump does not show the pool's maximum.");
    assert!(full("WebContainer", 3, BUSY).is_empty(), "too small");
    assert!(full("WebContainer", 4, IDLE).is_empty(), "one is idle");
    assert!(full("WebContainer", 4, &[]).is_empty(), "one has no stack");
    assert!(full("Other", 4, BUSY).is_empty(), "not a request pool");
    let listener: &[&str] = &["com/ibm/io/async/AsyncLibrary.aio_getioev2", "com/ibm/io/async/ResultHandler.runEventProcessingLoop"];
    assert!(full("WebContainer", 4, listener).is_empty(), "one listens");
    let blocked: &[(&str, &str, &[&str])] = &[("WebContainer : 0", "R", BUSY), ("WebContainer : 1", "R", BUSY), ("WebContainer : 2", "R", BUSY), ("WebContainer : 3", "B", BUSY)];
    assert_eq!(server(blocked).1.findings[0].detail, "No idle thread: 3 of 4 busy and 1 blocked; the dump does not show the pool's maximum.");
    let (_, a) = server(&[("p : 0", "R", listener), ("p : 1", "R", &[]), ("p : 2", "R", BUSY)]);
    assert_eq!((a.pools[0].other, a.pools[0].busy), (2, 1));
}

#[test]
fn reports_only_real_waits_for_a_pooled_connection() {
    let pool = "com/ibm/ejs/j2c/FreePool.createOrWaitForConnection";
    let waiting: &[&str] = &["java/lang/Object.wait", pool, "com/ibm/ejs/j2c/PoolManager.reserve", "com/ibm/ws/rsadapter/jdbc/WSJdbcDataSource.getConnection", "com/ibm/sample/Dao.load"];
    let creating: &[&str] = &["java/net/SocketInputStream.socketRead0", "com/ibm/db2/jcc/t4/b.a", pool, "app/Dao.load"];
    let driver: &[&str] = &["java/lang/Object.wait", "com/ibm/db2/jcc/t4/b.a", pool, "app/Dao.load"];
    let running: &[&str] = &[pool, "app/Dao.load"];
    let (_, a) = server(&[("a", "CW", waiting), ("b", "R", creating), ("c", "CW", driver), ("d", "B", waiting), ("e", "R", running)]);
    assert_eq!(a.findings.len(), 1);
    assert_eq!((a.findings[0].threads.as_slice(), a.findings[0].title.as_str()), ([0].as_slice(), "1 thread waits for a connection from a pool"));
    assert_eq!(a.findings[0].detail, "Requested by a: com.ibm.sample.Dao.load.");
    let newer: &[&str] = &["java/lang/Object.wait0", "java/lang/Object.wait", pool, "app/Dao.load"];
    assert_eq!(server(&[("f", "CW", newer)]).1.findings.len(), 1);
    let helper: &[&str] = &["java/lang/Object.wait", "com/ibm/ejs/j2c/FreePool.queueRequest", pool, "app/Dao.load"];
    let (_, a) = server(&[("g", "CW", helper)]);
    assert_eq!(a.findings[0].detail, "Requested by g: app.Dao.load.");
    let other: &[&str] = &["java/lang/Object.wait", "com/ibm/ejs/j2c/FreePool.queueRequest", "app/Dao.load"];
    assert!(server(&[("h", "CW", other)]).1.findings.is_empty());
    let many = [("w", "CW", waiting); 10];
    assert!(server(&many).1.findings[0].detail.ends_with("; and 2 more."));
}

#[test]
fn groups_requests_by_servlet() {
    let service = "javax/servlet/http/HttpServlet.service";
    let wrapper = "com/ibm/ws/webcontainer/servlet/ServletWrapper.service";
    let shop: &[&str] = &["com/ibm/sample/Dao.load", "com/ibm/sample/Shop.doGet", service, service, wrapper];
    let other: &[&str] = &["java/lang/Thread.sleep", "com/ibm/sample/Shop.doGet", service, wrapper];
    let jsp: &[&str] = &["app/_index._jspService", "com/ibm/ws/jsp/runtime/HttpJspBase.service", "jakarta/servlet/http/HttpServlet.service", wrapper];
    let plain: &[&str] = &["app/Raw.handle", "app/Raw.service", wrapper, wrapper];
    let bare: &[&str] = &[service];
    let (_, a) = server(&[("1", "R", shop), ("2", "R", shop), ("3", "CW", other), ("4", "R", jsp), ("5", "R", plain), ("6", "R", bare), ("7", "R", BUSY)]);
    let got: Vec<_> = a.requests.iter().map(|r| (r.label.as_str(), r.app.as_deref(), r.app_threads, r.threads.len())).collect();
    assert_eq!(
        got,
        [
            ("com.ibm.sample.Shop", Some("com.ibm.sample.Dao.load"), 2, 3),
            ("app.Raw.service", Some("app.Raw.handle"), 1, 1),
            ("app._index", Some("app._index._jspService"), 1, 1),
            ("javax.servlet.http.HttpServlet", None, 0, 1),
        ]
    );
}

/// One thread with one frame, to copy into hand-made dumps.
fn template() -> Dump {
    let text = "2024-01-02 03:04:05\nFull thread dump X (1):\n\n\"t\" #1 prio=5 tid=0x1 nid=0x1 runnable\n   java.lang.Thread.State: RUNNABLE\n\tat app.Main.run(Main.java:1)\n\n";
    dump_core::parse("t.txt", text).remove(0)
}

fn with_threads(n: usize, set: impl Fn(usize, &mut Thread)) -> Dump {
    let mut dump = template();
    let base = dump.threads.remove(0);
    dump.threads = (0..n)
        .map(|i| {
            let mut t = base.clone();
            (t.name, t.id) = (format!("t{i}"), format!("#{i}"));
            set(i, &mut t);
            t
        })
        .collect();
    dump
}

fn lock(id: usize) -> Lock {
    Lock { id: format!("{id:x}"), class: "app.Lock".into() }
}

fn blocked_on(t: &mut Thread, id: usize, owner: Owner) {
    t.state = State::Blocked;
    t.waiting = Some(Wait { lock: lock(id), kind: WaitKind::Enter, owner });
}

#[test]
fn queue_sizes_match_a_walk_of_every_queue() {
    let mut seed = 1u64;
    let mut random = move |n: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as usize % n
    };
    for _ in 0..500 {
        // Mostly one owner per lock, sometimes another or none; circles and self-waits occur.
        let owners: Vec<usize> = (0..4).map(|_| random(8)).collect();
        let waits: Vec<Option<(usize, Option<usize>)>> = (0..8)
            .map(|_| {
                let l = random(6);
                (l < 4).then(|| (l, match random(8) {
                    0 => None,
                    1 => Some(random(8)),
                    _ => Some(owners[l]),
                }))
            })
            .collect();
        let dump = with_threads(8, |i, t| {
            if let Some((l, owner)) = waits[i] {
                blocked_on(t, l, owner.map_or(Owner::Unknown, Owner::Thread));
            }
        });
        for m in analyze(&dump).monitors {
            let mut behind: Vec<usize> = m.blocked.clone();
            let mut at = 0;
            while at < behind.len() {
                for (i, wait) in waits.iter().enumerate() {
                    if wait.and_then(|w| w.1) == Some(behind[at]) && !behind.contains(&i) {
                        behind.push(i);
                    }
                }
                at += 1;
            }
            assert_eq!(m.behind, behind.len(), "{waits:?} {:?}", m.lock);
        }
    }
}

#[test]
fn a_hundred_thousand_locks_in_one_chain_stay_fast() {
    const N: usize = 100_000;
    // Thread i holds lock i and needs lock i - 1.
    let chain = |shift: usize| {
        with_threads(N, |i, t| {
            t.holds = vec![lock(i + shift)];
            if i > 0 {
                blocked_on(t, i - 1 + shift, Owner::Thread(i - 1));
            }
        })
    };
    // Every lock has a new address in the second dump, so only its owner identifies it.
    let (first, second) = (chain(0), chain(N));
    let start = std::time::Instant::now();
    let (a, b) = (analyze(&first), analyze(&second));
    let c = compare(&[(&first, &a), (&second, &b)]);
    let same = compare(&[(&first, &a), (&first, &a)]);
    assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
    assert_eq!(a.monitors[0].behind, N - 1);
    assert_eq!((c.monitors.len(), same.monitors.len()), (N - 1, N - 1));
}

#[test]
fn a_dump_without_states_or_locks_claims_no_health() {
    let mut dump = with_threads(4, |i, t| {
        t.name = format!("WebContainer : {i}");
        (t.state, t.raw_state) = (State::Unknown, String::new());
    });
    (dump.format, dump.shows_states, dump.shows_locks, dump.omitted_threads) = (Format::DumpToFile, false, false, 2);
    let a = analyze(&dump);
    assert!(a.severity.iter().all(|s| *s == Severity::Unknown));
    assert_eq!((a.pools[0].other, a.pools[0].busy), (4, 0));
    let titles: Vec<_> = a.findings.iter().map(|f| f.title.as_str()).collect();
    assert_eq!(titles, ["This dump gives no thread states or locks", "Threads are not captured at one instant", "2 threads of the file not shown"]);
    let c = compare(&[(&dump, &a), (&dump, &a)]);
    assert!(c.threads.iter().all(|r| r.suspect == Some("Same stack in every dump")));
}

#[test]
fn a_shared_identity_hash_gives_no_owner() {
    let mut dump = with_threads(3, |i, t| match i {
        0 | 1 => t.holds = vec![lock(7)],
        _ => blocked_on(t, 7, Owner::Unknown),
    });
    assert_eq!(analyze(&dump).monitors[0].owner, Owner::Thread(1));
    dump.format = Format::DumpToFile;
    assert_eq!(analyze(&dump).monitors[0].owner, Owner::Unknown);
    dump.threads[2].waiting = Some(Wait { lock: lock(7), kind: WaitKind::Park, owner: Owner::Thread(0) });
    assert_eq!(analyze(&dump).monitors[0].owner, Owner::Thread(0));
}

#[test]
fn neither_cpu_nor_time_goes_backwards() {
    let first = with_threads(1, |_, t| t.cpu_ms = Some(50.0));
    let mut second = with_threads(1, |_, t| t.cpu_ms = Some(20.0));
    let a = analyze(&first);
    let c = compare(&[(&first, &a), (&second, &a)]);
    assert_eq!((c.threads[0].cpu_delta_ms, c.seconds), (None, Some(0.0)));
    assert_eq!(c.threads[0].suspect, Some("Runnable at the same frame"));
    second.format = Format::DumpToFile;
    assert_eq!(compare(&[(&first, &a), (&second, &a)]).seconds, None);
}
