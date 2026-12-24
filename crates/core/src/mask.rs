//! Hides passwords and tokens in the command line and JVM arguments of a report.
//! Matching is by name and shape: a secret under an innocent name stays visible.

const MASK: &str = "****";

fn sensitive(name: &str) -> bool {
    let name = name.trim_matches(['"', '\'']).to_ascii_lowercase();
    ["password", "passwd", "passphrase", "pwd", "secret", "token", "credential"].iter().any(|w| name.contains(w))
        // Only as a suffix, so that a keyStore path stays readable.
        || name.ends_with("pass")
        || name.ends_with("key")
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
    // scheme://user:password@host
    if let Some(start) = out.find("://").map(|i| i + 3) {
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

/// A whole command line. `secrets` are the values already hidden in the separate arguments:
/// the only way to hide one that contains spaces.
pub fn line(text: &str, secrets: &[String]) -> String {
    let mut text = text.to_string();
    for secret in secrets.iter().filter(|s| s.len() > 2 && *s != MASK) {
        text = text.replace(secret.as_str(), MASK);
    }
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
            out.push(MASK.to_string());
            value_next = false;
            continue;
        }
        // `--password value`. -D and -X options carry their value themselves.
        value_next = word.starts_with('-') && !word.starts_with("-D") && !word.starts_with("-X") && !word.contains('=') && sensitive(&word);
        out.push(argument(&word, &mut Vec::new()));
    }
    out.join(" ")
}
