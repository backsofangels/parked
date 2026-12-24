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
}

/// One argument, spaces included. Values that were hidden are added to `secrets`.
pub fn argument(arg: &str, secrets: &mut Vec<String>) -> String {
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
        match body.split_once('=') {
            Some((name, value)) if sensitive(name) => out += &hide(name, value),
            _ => out += body,
        }
        out += &piece[body.len()..];
    }
    // scheme://user:password@host, every one in a list of them
    let mut from = 0;
    while let Some(start) = out[from..].find("://").map(|i| from + i + 3) {
        from = start;
        let end = out[start..].find(['/', '?', '#']).map_or(out.len(), |i| start + i);
        if let Some(at) = out[start..end].rfind('@').map(|i| start + i)
            && let Some(colon) = out[start..at].find(':').map(|i| start + i + 1)
        {
            secrets.push(out[colon..at].to_string());
            out.replace_range(colon..at, MASK);
        }
    }
    out
}

/// A whole command line. `secrets` are the values already hidden elsewhere:
/// the only way to hide one that contains spaces.
pub fn line(text: &str, secrets: &[String]) -> String {
    // Read the names first: a secret that is also a word, such as "password", would erase them.
    let mut secrets = secrets.to_vec();
    words(text, &mut secrets);
    words(&hide(text, &secrets), &mut Vec::new())
}

/// One environment variable. Values that were hidden are added to `secrets`.
pub fn variable(name: &str, value: &str, secrets: &mut Vec<String>) -> String {
    // Directories, although the names look like a password's.
    if matches!(name, "PWD" | "OLDPWD") {
        return value.to_string();
    }
    if sensitive(name) {
        secrets.push(value.trim_matches(['"', '\'']).to_string());
        return MASK.to_string();
    }
    // Quotes stored with the value, as `set X="..."` does on Windows.
    for quote in ['"', '\''] {
        if let Some(inner) = value.strip_prefix(quote).and_then(|v| v.strip_suffix(quote)) {
            return format!("{quote}{}{quote}", variable(name, inner, secrets));
        }
    }
    // A connection string, where a password may contain spaces. Options are left to `words`.
    if value.contains(';') && !value.starts_with('-') && !value.contains(" -") {
        return words(&argument(value, secrets), secrets);
    }
    words(value, secrets)
}

/// Replaces values known to be secret. Longest first, or a part of one could stay.
pub fn hide(text: &str, secrets: &[String]) -> String {
    // A flag such as `SMTP_AUTH=true` must not hide every "true".
    let mut secrets: Vec<&String> = secrets.iter().filter(|s| s.len() > 2 && !matches!(s.as_str(), MASK | "true" | "false" | "yes")).collect();
    secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));
    secrets.iter().fold(text.to_string(), |text, secret| text.replace(secret.as_str(), MASK))
}

fn words(text: &str, secrets: &mut Vec<String>) -> String {
    let mut words = text.split(' ');
    let mut out = Vec::new();
    let mut value_next = false;
    while let Some(word) = words.next() {
        let mut word = word.to_string();
        // Keep a quoted value together.
        let value = word.split_once('=').map_or(word.as_str(), |(_, v)| v);
        if let Some(quote) = value.chars().next().filter(|c| matches!(c, '"' | '\''))
            && (value.len() == 1 || !value.ends_with(quote))
        {
            for more in words.by_ref() {
                word = word + " " + more;
                if more.ends_with(quote) {
                    break;
                }
            }
        }
        if value_next && !word.starts_with('-') {
            secrets.push(word.trim_matches(['"', '\'']).to_string());
            out.push(MASK.to_string());
            value_next = false;
            continue;
        }
        // `--password value`. -D and -X options carry their value themselves.
        value_next = word.starts_with('-') && !word.starts_with("-D") && !word.starts_with("-X") && !word.contains('=') && sensitive(&word);
        out.push(argument(&word, secrets));
    }
    out.join(" ")
}
