use dump_core::{report::report, session::Session};

fn build(files: &[&str]) -> String {
    let paths: Vec<String> = files.iter().map(|f| format!("{}/tests/fixtures/{f}", env!("CARGO_MANIFEST_DIR"))).collect();
    let mut session = Session::default();
    assert!(session.open(&paths).is_empty());
    report(&session.selection(&[]))
}

#[test]
fn text_from_dumps_never_becomes_markup() {
    let html = build(&["hotspot21-l-1.txt", "hotspot21-l-2.txt"]);
    assert!(html.contains("evil &quot;&lt;img src=x onerror=alert(1)&gt;"));
    assert!(!html.contains("<img"));
    assert!(!html.contains("<script"));
}

#[test]
fn links_lead_to_threads_in_the_report() {
    for files in [["hotspot21-l-1.txt", "hotspot21-l-2.txt"], ["openj9-1.txt", "openj9-2.txt"]] {
        let html = build(&files);
        assert!(html.contains("Deadlock: 2 threads wait for each other"));
        assert!(html.contains("Hang suspects"));
        let targets: Vec<&str> = html.split("href=\"#").skip(1).map(|s| s.split('"').next().unwrap()).collect();
        assert!(targets.len() > 50);
        for t in targets {
            assert_eq!(html.matches(&format!("id=\"{t}\"")).count(), 1, "{t}");
        }
    }
}

#[test]
fn names_lock_roles_and_explains_state_letters() {
    let html = build(&["openj9-1.txt"]);
    assert!(html.contains("State: B (blocked)"));
    let roles = html.split("Holds the lock: ").nth(1).unwrap().split("</p>").next().unwrap();
    let (holder, blocked) = roles.split_once(". Blocked: ").unwrap();
    assert!(holder.contains("cache-loader") && blocked.contains("cache-reader") && !blocked.contains("cache-loader"));
}

#[test]
fn one_dump_has_no_comparison() {
    assert!(!build(&["hotspot21-plain.txt"]).contains("Hang suspects"));
}

#[test]
fn findings_say_what_to_do() {
    let html = build(&["hotspot21-plain.txt"]);
    assert!(html.contains("What to do:"));
    assert!(html.contains("jcmd &lt;pid&gt; Thread.print -l") && !html.contains("<pid>"));
}
