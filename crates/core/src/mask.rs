//! Hides passwords and tokens in the command line, JVM arguments and environment variables of a report.
//! Matching is by name and shape: a secret under an innocent name stays visible.

const MASK: &str = "****";

fn sensitive(name: &str) -> bool {
    let name = name.trim_matches(['"', '\'']).to_ascii_lowercase();
    ["password", "passwd", "passphrase", "pwd", "secret", "token", "credential"].iter().any(|w| name.contains(w))
        // Only as a suffix, so that a keyStore path stays readable.
        || name.ends_with("pass")
        || name.ends_with("key")
        // Not a bare "auth": `mail.smtp.auth=true` would hide every "true".
        || name.ends_with("_auth")
        // Personal access token, such as `GH_PAT`.
        || name.ends_with("_pat")
}

/// One `name=value`, spaces included. Values that were hidden are added to `secrets`.
fn argument(arg: &str, secrets: &mut Vec<String>) -> String {
    let mut hide = |name: &str, value: &str| {
        secrets.push(value.trim_matches(['"', '\'']).to_string());
        format!("{name}={MASK}")
    };
    if let Some((name, value)) = arg.split_once('=')
        && sensitive(name)
    {
        return hide(name, value);
    }
    // Parameters inside a value, such as a JDBC URL.
    let mut out = String::new();
    for piece in arg.split_inclusive([';', '&', '?', ',']) {
        let body = piece.trim_end_matches([';', '&', '?', ',']);
        // Any `=` may follow a secret's name, as in `-DargLine=-Ddb.password=x`. After the first
        // one, a name or value that looks like a command line is left to `words`.
        let found = body.match_indices('=').map(|(i, _)| i).find(|&i| {
            let name = body[..i].rsplit('=').next().unwrap_or("");
            sensitive(name) && (name.len() == i || (!name.contains(char::is_whitespace) && !body[i + 1..].contains(" -")))
        });
        match found {
            Some(i) => out += &hide(&body[..i], &body[i + 1..]),
            None => out += body,
        }
        out += &piece[body.len()..];
    }
    urls(&mut out, secrets);
    oracle(&mut out, secrets);
    out
}

/// `scheme://user:password@host` and `scheme://token@host`, every one in a list of them.
fn urls(out: &mut String, secrets: &mut Vec<String>) {
    let mut from = 0;
    while let Some(start) = out[from..].find("://").map(|i| from + i + 3) {
        from = start;
        let url = &out[start..];
        let url = &url[..url.find(char::is_whitespace).unwrap_or(url.len())];
        let url = &url[..url.find("://").unwrap_or(url.len())];
        let authority = &url[..url.find(['/', '?', '#']).unwrap_or(url.len())];
        // Without an `@` here, a `:` that no port follows starts a password with `/`, `?` or `#` in it.
        let broken = !authority.starts_with('[') && authority.split_once(':').is_some_and(|(_, port)| !port.bytes().all(|b| b.is_ascii_digit()));
        let Some(at) = authority.rfind('@').or_else(|| url.rfind('@').filter(|_| broken)) else { continue };
        let colon = url[..at].find(':');
        let secret = match colon {
            // The token is the user name.
            Some(i) if matches!(&url[i + 1..at], "" | "x-oauth-basic") => start..start + i,
            Some(i) => start + i + 1..start + at,
            None => start..start + at,
        };
        // A short user name alone, such as `git`, is masked here and nowhere else.
        if colon.is_some() || secret.len() >= 8 {
            secrets.push(out[secret.clone()].to_string());
        }
        out.replace_range(secret, MASK);
    }
}

/// `jdbc:oracle:thin:user/password@host`
fn oracle(out: &mut String, secrets: &mut Vec<String>) {
    let mut from = 0;
    while let Some(driver) = out[from..].find("jdbc:oracle:").map(|i| from + i + "jdbc:oracle:".len()) {
        from = driver;
        let url = &out[driver..];
        let url = &url[..url.find(char::is_whitespace).unwrap_or(url.len())];
        let Some(user) = url.find(':').map(|i| i + 1) else { continue };
        let Some(at) = url.rfind('@') else { continue };
        let Some(slash) = url.get(user..at).and_then(|c| c.find('/')) else { continue };
        let secret = driver + user + slash + 1..driver + at;
        secrets.push(out[secret.clone()].to_string());
        out.replace_range(secret, MASK);
    }
}

/// A command line or another free text.
pub fn line(text: &str, secrets: &mut Vec<String>) -> String {
    words(text, secrets, 0)
}

/// One JVM argument, which may hold a whole command line, as `-Dsun.java.command=` does.
pub fn jvm_argument(arg: &str, secrets: &mut Vec<String>) -> String {
    let arg = argument(arg, secrets);
    words(&arg, secrets, 0)
}

/// One environment variable.
pub fn variable(name: &str, value: &str, secrets: &mut Vec<String>) -> String {
    let lower = name.to_ascii_lowercase();
    // Directories and helper programs, although the names look like a password's.
    if matches!(name, "PWD" | "OLDPWD") || (lower.ends_with("askpass") && value.contains(['/', '\\'])) {
        return value.to_string();
    }
    if sensitive(name) {
        secrets.push(value.trim_matches(['"', '\'']).to_string());
        return MASK.to_string();
    }
    nested(value, secrets, 0)
}

/// Text that `mask` reads, with every secret in `secrets` also hidden. `secrets` must hold all of
/// them: call the mask functions on every text first.
pub fn redact(text: &str, secrets: &[String], mask: impl FnOnce(&str, &mut Vec<String>) -> String) -> String {
    // Only secrets with spaces before reading: a secret such as "password" would erase an option name.
    let spaced: Vec<String> = secrets.iter().filter(|s| s.contains(char::is_whitespace)).cloned().collect();
    hide(&mask(&hide(text, &spaced), &mut Vec::new()), secrets)
}

/// Replaces values known to be secret. Longest first, or a part of one could stay.
fn hide(text: &str, secrets: &[String]) -> String {
    let mut secrets: Vec<&str> = secrets
        .iter()
        .map(String::as_str)
        // A flag such as `SMTP_AUTH=true` must not hide every "true", and `***` is hidden already.
        .filter(|s| s.len() > 2 && !s.bytes().all(|b| b == b'*') && !["true", "false", "yes", "none"].iter().any(|w| s.eq_ignore_ascii_case(w)))
        .collect();
    secrets.sort_by_key(|s| (std::cmp::Reverse(s.len()), *s));
    secrets.dedup();
    secrets.iter().fold(text.to_string(), |text, secret| replace(&text, secret))
}

/// A short secret, a word or a number is only replaced where it stands alone, so that
/// `TOKEN_TTL=300` leaves `-Xmx3000m` and a password "demo" leaves `C:\Users\demo`.
fn replace(text: &str, secret: &str) -> String {
    let weak = secret.len() < 8 || (secret.len() < 16 && secret.chars().all(char::is_alphabetic)) || secret.bytes().all(|b| b.is_ascii_digit());
    if !weak {
        return text.replace(secret, MASK);
    }
    let joins = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || "/\\._-".contains(c));
    let mut out = String::new();
    let mut done = 0;
    for (i, _) in text.match_indices(secret) {
        if !joins(text[..i].chars().next_back()) && !joins(text[i + secret.len()..].chars().next()) {
            out += &text[done..i];
            out += MASK;
            done = i + secret.len();
        }
    }
    out + &text[done..]
}

/// The content of a variable or of a quoted group.
fn nested(text: &str, secrets: &mut Vec<String>, depth: usize) -> String {
    // Too many quotes inside quotes to follow.
    if depth > 4 {
        return MASK.to_string();
    }
    // A connection string, where a password may contain spaces. Options are left to `words`.
    if text.contains(';') && !text.starts_with(['-', '"', '\'']) && !text.contains(" -") {
        let text = argument(text, secrets);
        return words(&text, secrets, depth);
    }
    words(text, secrets, depth)
}

/// Length of the first word. A quote at its start or after `=` keeps spaces inside it.
fn word_end(text: &str) -> usize {
    let mut previous = None;
    for (i, c) in text.char_indices() {
        if c.is_whitespace() {
            return i;
        }
        if matches!(c, '"' | '\'') && matches!(previous, None | Some('=')) {
            let ends = |j: &usize| text[j + 1..].chars().next().is_none_or(char::is_whitespace);
            return text[i + 1..].match_indices(c).map(|(j, _)| i + 1 + j).find(ends).map_or(text.len(), |j| j + 1);
        }
        previous = Some(c);
    }
    text.len()
}

fn words(text: &str, secrets: &mut Vec<String>, depth: usize) -> String {
    // `--password value`. -D and -X options carry their value themselves.
    let asks = |w: &str| {
        // The last piece, as in `-Dexec.args=--password`.
        let w = w.rsplit('=').next().unwrap_or(w);
        w.starts_with('-') && !w.starts_with("-D") && !w.starts_with("-X") && !w.contains(char::is_whitespace) && sensitive(w)
    };
    let mut out = String::new();
    let mut value_next = false;
    let mut rest = text;
    loop {
        let start = rest.find(|c: char| !c.is_whitespace()).unwrap_or(rest.len());
        out += &rest[..start];
        rest = &rest[start..];
        if rest.is_empty() {
            return out;
        }
        let (word, tail) = rest.split_at(word_end(rest));
        rest = tail;
        // `"..."` or `name="..."`
        let open = word.find(['"', '\'']).filter(|&i| i == 0 || word[..i].ends_with('='));
        let (prefix, quote, inner, close) = match open {
            Some(i) => {
                let (quote, inner) = word[i..].split_at(1);
                let (inner, close) = inner.strip_suffix(quote).map_or((inner, ""), |inner| (inner, quote));
                (&word[..i], quote, inner, close)
            }
            None => ("", "", word, ""),
        };
        let bare = if prefix.is_empty() { inner } else { word };
        if value_next && !bare.starts_with('-') {
            secrets.push(bare.trim_matches(['"', '\'']).to_string());
            out += &format!("{quote}{MASK}{close}");
            value_next = false;
            continue;
        }
        value_next = asks(bare);
        // A sensitive first name covers the quotes too.
        let whole = !prefix.is_empty() && word.split_once('=').is_some_and(|(name, _)| sensitive(name));
        if open.is_none() || whole {
            out += &argument(word, secrets);
            continue;
        }
        let shown = match inner.split_once('=') {
            _ if !prefix.is_empty() && sensitive(prefix.trim_end_matches('=')) => {
                secrets.push(inner.to_string());
                MASK.to_string()
            }
            // One quoted option: the value is everything after `=`, spaces included.
            Some((name, value)) if prefix.is_empty() && sensitive(name) && !name.contains(char::is_whitespace) => {
                secrets.push(value.to_string());
                format!("{name}={MASK}")
            }
            _ => nested(inner, secrets, depth + 1),
        };
        let prefix = if prefix.is_empty() { String::new() } else { argument(prefix.trim_end_matches('='), secrets) + "=" };
        out += &format!("{prefix}{quote}{shown}{close}");
    }
}
