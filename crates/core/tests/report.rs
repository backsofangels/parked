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

#[test]
fn secrets_in_environment_variables_are_hidden() {
    let env = [
        "DB_PASSWORD=s3cretOne",
        "DB_PASS=s3cretTwo",
        "REGISTRY_AUTH=s3cretThree",
        "JAVA_OPTS=-Xmx1g -Ddb.password=s3cretFour -Dmail.smtp.auth=true",
        "BROKERS=amqp://u:s3cretFive@h1,amqp://u:s3cretSix@h2",
        "CONNECTION=Server=db;Password=s3cret with spaces;Timeout=5",
        "ODBC=Driver=x;PWD=s3cretSeven;",
        "OPENJ9_JAVA_COMMAND_LINE=java -Dq.token=\"s3cret Eight\" Main",
        "PWD=/home/demo",
        "OLDPWD=/tmp/old",
        "PATH=/usr/bin:/bin",
        "HTML=<img>",
    ];
    let lines: String = env.iter().map(|v| format!("2CIENVVAR      {v}\n")).collect();
    let text = format!(
        "0SECTION       TITLE subcomponent dump routine\n1CICMDLINE     java -Da=s3cretOne -Db=s3cretFour Main\n1CIUSERARGS    UserArgs:\n\
         2CIUSERARG               -Dcopy=s3cretTwo\n2CIUSERARG               -Dq.token=\"s3cret Eight\"\n{lines}\
         0SECTION       THREADS subcomponent dump routine\n3XMTHREADINFO      \"main\" J9VMThread:0x1, state:R, prio=5\n"
    );
    let dumps = dump_core::parse("javacore.txt", &text);
    let analysis = dump_core::analysis::analyze(&dumps[0]);
    let html = report(&[(&dumps[0], &analysis)]);
    assert!(!html.contains("s3cret") && !html.contains("with spaces") && !html.contains("Eight"), "{html}");
    for kept in [
        "12 environment variables",
        "DB_PASSWORD=****",
        "-Xmx1g",
        "-Dmail.smtp.auth=true",
        "Server=db;Password=****;Timeout=5",
        "\nPWD=/home/demo",
        "OLDPWD=/tmp/old",
        "PATH=/usr/bin:/bin",
        "HTML=&lt;img&gt;",
    ] {
        assert!(html.contains(kept), "{kept} missing in {html}");
    }
}

#[test]
fn secrets_that_no_argument_list_repeats_are_hidden() {
    // Program arguments, so nothing but the command line and the variables name them.
    let text = "0SECTION       TITLE subcomponent dump routine\n\
        1CICMDLINE     java -Dmail.smtp.auth=true Main --password s3cretOne\n\
        2CIENVVAR      DB_PASSWORD=password\n\
        2CIENVVAR      APP_ARGS=\"--user bob --password s3cretTwo\"\n\
        2CIENVVAR      QUOTED='-Xmx1g -Dfoo=bar -Ddb.password=s3cretThree'\n\
        2CIENVVAR      SPRING_MAIL_PROPERTIES_MAIL_SMTP_AUTH=true\n\
        3XMTHREADINFO      \"main\" J9VMThread:0x1, state:R, prio=5\n";
    let dumps = dump_core::parse("javacore.txt", text);
    let analysis = dump_core::analysis::analyze(&dumps[0]);
    let html = report(&[(&dumps[0], &analysis)]);
    assert!(!html.contains("s3cret"), "{html}");
    assert!(html.contains("-Dmail.smtp.auth=true") && html.contains("--user bob"), "{html}");
}
