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

/// The report of a javacore with these command line, JVM arguments and environment variables.
fn masked(command: &str, arguments: &[&str], env: &[&str]) -> String {
    let arguments: String = arguments.iter().map(|a| format!("2CIUSERARG               {a}\n")).collect();
    let env: String = env.iter().map(|v| format!("2CIENVVAR      {v}\n")).collect();
    let text = format!(
        "0SECTION       TITLE subcomponent dump routine\n1CICMDLINE     {command}\n{arguments}{env}\
         3XMTHREADINFO      \"main\" J9VMThread:0x1, state:R, prio=5\n"
    );
    let dumps = dump_core::parse("javacore.txt", &text);
    let analysis = dump_core::analysis::analyze(&dumps[0]);
    report(&[(&dumps[0], &analysis)]).replace("&quot;", "\"").replace("&#39;", "'")
}

fn assert_hidden(html: &str) {
    assert!(!html.contains("s3cret"), "{html}");
}

#[test]
fn any_whitespace_separates_an_option_from_its_value() {
    assert_hidden(&masked("java Main --password  s3cretOne --token\ts3cretTwo", &[], &["A=x  --password \t s3cretThree"]));
}

#[test]
fn quoted_groups_are_read() {
    for command in [
        "bash -c \"java Main --password s3cret\"",
        "mvn -DargLine=\"-Dx=1 -Ddb.password=s3cret\" test",
        "java \"--password\" \"s3cret\"",
        "java \"-Ddb.password=first s3cret\" Main",
    ] {
        assert_hidden(&masked(command, &[], &[]));
        assert_hidden(&masked("java", &[], &[&format!("JAVA_OPTS={command}")]));
        assert_hidden(&masked("java", &[command], &[]));
    }
}

#[test]
fn secrets_of_the_command_line_are_hidden_in_the_arguments() {
    let html = masked("java Main --password s3cretOne", &["-Dsun.java.command=Main --password s3cretOne", "-Dcopy=s3cretOne"], &[]);
    assert_hidden(&html);
    assert_hidden(&masked("java", &["-Dsun.java.command=Main --password s3cretTwo"], &[]));
}

#[test]
fn url_credentials_of_every_shape_are_hidden() {
    let env = [
        "A=https://ghp_s3cretOne@github.com/x",
        "B=https://bob:pa/s3cret@host/x",
        "C=https://bob:pa#s3cret@host/x",
        "D=https://bob:pa?s3cret@host/x",
        "E=jdbc:oracle:thin:scott/s3cret@host:1521:x",
        "F=http://host:8080/a@b",
        "GH_PAT=s3cretTwo",
    ];
    let html = masked("java", &[], &env);
    assert_hidden(&html);
    for kept in ["@github.com/x", "bob:****@host/x", "scott/****@host:1521:x", "F=http://host:8080/a@b"] {
        assert!(html.contains(kept), "{kept} missing in {html}");
    }
}

#[test]
fn asterisks_and_quotes_do_not_blow_up() {
    let stars: Vec<String> = (3..60).map(|n| format!("T{n}_TOKEN={}", "*".repeat(n))).collect();
    let env: Vec<&str> = stars.iter().map(String::as_str).collect();
    assert!(masked("java ********", &[], &env).len() < 20_000);
    let quotes = format!("Q={}x{}", "\"".repeat(100_000), "\"".repeat(100_000));
    masked("java", &[], &[&quotes]);
}

#[test]
fn weak_secrets_do_not_damage_other_text() {
    let env = [
        "TOKEN_TTL=300",
        "DB_PASSWORD=demo",
        "MYSQL_ROOT_PASSWORD=java",
        "X_SECRET=None",
        "SSH_ASKPASS=/usr/lib/ssh/askpass",
        "HOME=C:\\Users\\demo",
        "OTHER=demo",
    ];
    let html = masked("C:\\jdk\\bin\\java.exe -Xmx3000m -Dn=none Main", &[], &env);
    for kept in ["\\bin\\java.exe", "-Xmx3000m", "-Dn=none", "SSH_ASKPASS=/usr/lib/ssh/askpass", "HOME=C:\\Users\\demo", "OTHER=****"] {
        assert!(html.contains(kept), "{kept} missing in {html}");
    }
}

#[test]
fn a_name_before_a_quote_or_after_a_second_equals_is_read() {
    // Each alone, so that no other text names the secret.
    for case in [
        "--conn=x;Password=s3cret;App=\"My App\"",
        "--url=https://bob:s3cret@h/?app=\"My App\"",
        "--api-key=a=\"s3cret b\"",
        "-DargLine=-Ddb.password=s3cret",
        "-Dconn=Password=s3cret;Server=db",
        "--build-arg=NPM_TOKEN=s3cret",
        "https://ghp_s3cret:x-oauth-basic@github.com",
        "https://ghp_s3cret:@host",
    ] {
        assert_hidden(&masked(&format!("java Main {case}"), &[], &[]));
        assert_hidden(&masked("java", &[case], &[]));
        assert_hidden(&masked("java", &[], &[&format!("A={case}")]));
    }
    let html = masked("java -DargLine=-Dx=1", &[], &["REPO=ssh://git@host/x", "USER=git"]);
    for kept in ["-DargLine=-Dx=1", "ssh://****@host/x", "USER=git"] {
        assert!(html.contains(kept), "{kept} missing in {html}");
    }
}

#[test]
fn an_option_after_equals_takes_the_next_word() {
    assert_hidden(&masked("mvn -Dexec.args=--password s3cret test", &[], &[]));
    assert_hidden(&masked("java", &["-Dexec.args=--password s3cret"], &[]));
    assert_hidden(&masked("java", &[], &["A=-Dexec.args=--password s3cret"]));
}

#[test]
fn a_long_word_secret_is_hidden_inside_a_path() {
    let html = masked("java Main https://host/hook/QWERTYUIOPASDFGHJKLZXCV", &[], &["API_KEY=QWERTYUIOPASDFGHJKLZXCV"]);
    assert!(!html.contains("QWERTY"), "{html}");
}

#[test]
fn a_huge_report_is_capped_and_has_no_dead_links() {
    // The `tail` threads are unlisted in the first dump; in the second the first 50 workers are.
    let dump = |ids: &mut dyn Iterator<Item = usize>| {
        let mut text = String::from("2024-01-02 03:04:05\nFull thread dump X (1):\n\n");
        for i in ids {
            let method = if i < 10_000 { "run" } else { "tail" };
            text += &format!("\"worker-{i}\" #{i} prio=5 tid=0x{i:x} nid=0x1 runnable\n   java.lang.Thread.State: RUNNABLE\n\tat app.Main.{method}(Main.java:1)\n\n");
        }
        dump_core::parse("big.txt", &text).remove(0)
    };
    let (first, second) = (dump(&mut (0..10_050)), dump(&mut (0..10_050).rev()));
    let (a, b) = (dump_core::analysis::analyze(&first), dump_core::analysis::analyze(&second));
    let html = report(&[(&first, &a), (&second, &b)]);
    assert!(html.contains("50 more are not.") && html.contains("50 more suspects are not listed."));
    assert!(html.contains("<td>worker-10000, worker-10001"), "plain names in the group table");
    assert!(html.contains("<td><span class=\"tag runnable\">Runnable</span> <span"), "an unlinked suspect cell");
    assert_eq!(html.matches("<details><summary><span").count(), 20_000);
    let ids: std::collections::HashSet<&str> = html.split("id=\"").skip(1).map(|s| s.split('"').next().unwrap()).collect();
    for target in html.split("href=\"#").skip(1).map(|s| s.split('"').next().unwrap()) {
        assert!(ids.contains(target), "{target}");
    }
}

#[test]
fn mixed_formats_claim_neither_suspects_nor_free_locks() {
    let html = build(&["hotspot21-l-1.txt", "dumpfile21.txt"]);
    assert!(html.contains("Threads cannot be matched between these formats."));
    assert!(!html.contains("No thread keeps the same suspicious stack"));
    assert!(html.contains("<td>Not given</td>") && !html.contains("<td>Not in use</td>"));
    assert!(!build(&["hotspot21-l-1.txt", "hotspot21-l-2.txt"]).contains("cannot be matched"));
}
