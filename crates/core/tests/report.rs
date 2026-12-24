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

#[test]
fn secrets_in_arguments_and_command_line_are_hidden() {
    let args = [
        "-Ddb.password=s3cretOne",
        "-Dapi.key=two words&more=s3cretTwo",
        "-Ddb.url=jdbc:x://h/db?user=bob&password=s3cretThree&ssl=true",
        "-Dproxy=http://bob:s3cretFour@host:80/p",
        "-Djavax.net.ssl.keyStore=/etc/store.jks",
        "-Xmx512m",
    ];
    let command = format!("java {} -Dq.token=\"s3cret Five\" com.example.Main --password s3cretSix -token=s3cretSeven", args.join(" "));
    let user_args: String = args.iter().map(|a| format!("2CIUSERARG               {a}\n")).collect();
    let text = format!(
        "0SECTION       TITLE subcomponent dump routine\n1CICMDLINE     {command}\n1CIUSERARGS    UserArgs:\n{user_args}\
         0SECTION       THREADS subcomponent dump routine\n3XMTHREADINFO      \"main\" J9VMThread:0x1, j9thread_t:0x2, java/lang/Thread:0x3, state:R, prio=5\n"
    );
    let dumps = dump_core::parse("javacore.txt", &text);
    let analysis = dump_core::analysis::analyze(&dumps[0]);
    let html = report(&[(&dumps[0], &analysis)]);
    assert!(!html.contains("s3cret"), "{html}");
    assert!(!html.contains("two words") && !html.contains("Five"), "{html}");
    for kept in ["keyStore=/etc/store.jks", "-Xmx512m", "com.example.Main", "user=bob", "ssl=true", "bob:****@host:80/p", "-Ddb.password=****"] {
        assert!(html.contains(kept), "{kept} missing");
    }
    assert_eq!(dumps[0].arguments, args);
}

#[test]
fn current_thread_and_user_limits_are_shown_as_text() {
    let text = "0SECTION       TITLE subcomponent dump routine\n\
        2CIUSERLIMIT   <img>                    <b>            <i>\n\
        1XMCURTHDINFO  Current thread\n\
        3XMTHREADINFO      \"<main>\" J9VMThread:0x1, j9thread_t:0x2, java/lang/Thread:0x3, state:R, prio=5\n\
        1XMTHDINFO     Thread Details\n";
    let dumps = dump_core::parse("javacore.txt", text);
    let analysis = dump_core::analysis::analyze(&dumps[0]);
    let html = report(&[(&dumps[0], &analysis)]);
    assert!(html.contains("<dt>Current thread</dt><dd><a href=\"#d0-t0\">&lt;main&gt;</a></dd>"), "{html}");
    assert!(html.contains("<td>&lt;img&gt;</td><td class=\"n\">&lt;b&gt;</td><td class=\"n\">&lt;i&gt;</td>"), "{html}");
}
