//! One HTML file that explains a series of dumps to someone without this program.

use crate::analysis::{Analysis, Group, Severity, count, h_percent, short};
use crate::compare::{Comparison, compare};
use crate::*;
use std::fmt::{Display, Formatter, Result};

const SEVERITIES: [(Severity, &str, &str); 6] = [
    (Severity::Deadlocked, "deadlocked", "Deadlocked"),
    (Severity::Blocked, "blocked", "Blocked"),
    (Severity::Waiting, "waiting", "Waiting"),
    (Severity::Runnable, "runnable", "Runnable"),
    (Severity::Unknown, "unknown", "Unknown"),
    (Severity::Internal, "internal", "No Java stack"),
];

/// Threads per dump, and hang suspects, that the report writes out. More makes a browser crawl.
const LISTED: usize = 10_000;

/// Text from a dump. Every value that does not come from this file goes through it.
struct Text<T>(T);

impl<T: AsRef<str>> Display for Text<T> {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        for c in self.0.as_ref().chars() {
            match c {
                '&' => f.write_str("&amp;")?,
                '<' => f.write_str("&lt;")?,
                '>' => f.write_str("&gt;")?,
                '"' => f.write_str("&quot;")?,
                '\'' => f.write_str("&#39;")?,
                _ => write!(f, "{c}")?,
            }
        }
        Ok(())
    }
}

fn tag(severity: Severity) -> String {
    let (_, class, label) = SEVERITIES[severity as usize];
    format!("<span class=\"tag {class}\">{label}</span>")
}

pub(crate) fn bytes(n: u64) -> String {
    match n {
        0..1024 => format!("{n} B"),
        1024..1_048_576 => format!("{:.1} KB", n as f64 / 1024.0),
        1_048_576..1_073_741_824 => format!("{:.1} MB", n as f64 / 1_048_576.0),
        _ => format!("{:.2} GB", n as f64 / 1_073_741_824.0),
    }
}

/// `Class.method` for `package.Class.method`
fn short_method(method: &str) -> &str {
    method.rmatch_indices('.').nth(1).map_or(method, |(i, _)| &method[i + 1..])
}

fn title(dump: &Dump) -> &str {
    dump.time.as_deref().unwrap_or(&dump.label)
}

/// The report as a complete HTML document. Dumps are given in time order.
pub fn report(dumps: &[(&Dump, &Analysis)]) -> String {
    let mut out = String::from(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\">\
         <meta name=\"viewport\" content=\"width=device-width\"><title>Thread dump report</title><style>\n",
    );
    out += include_str!("report.css");
    out += &format!("</style></head><body><header><h1>Thread dump report</h1><p>{}</p><nav><ul>", count(dumps.len(), "dump"));
    if dumps.len() > 1 {
        out += "<li><a href=\"#compare\">Comparison</a></li>";
    }
    for (d, (dump, _)) in dumps.iter().enumerate() {
        out += &format!("<li><a href=\"#d{d}\">{}</a></li>", Text(title(dump)));
    }
    out += "</ul></nav></header><main>\n";
    // Which threads each section lists, chosen first so that no link leads nowhere.
    let listed: Vec<(Vec<usize>, Vec<bool>)> = dumps
        .iter()
        .map(|(dump, analysis)| {
            let mut order: Vec<usize> = (0..dump.threads.len()).collect();
            order.sort_by_key(|i| analysis.severity[*i]);
            order.truncate(LISTED);
            let mut has = vec![false; dump.threads.len()];
            order.iter().for_each(|i| has[*i] = true);
            (order, has)
        })
        .collect();
    if dumps.len() > 1 {
        comparison(&mut out, dumps, &compare(dumps), &listed);
    }
    for (d, (dump, analysis)) in dumps.iter().enumerate() {
        section(&mut out, d, dump, analysis, &listed[d]);
    }
    out += "</main></body></html>\n";
    out
}

fn comparison(out: &mut String, dumps: &[(&Dump, &Analysis)], c: &Comparison, listed: &[(Vec<usize>, Vec<bool>)]) {
    *out += "<section id=\"compare\"><h2>Comparison</h2><dl>";
    if let Some(s) = c.seconds {
        *out += &format!("<dt>Time covered</dt><dd>{s:.1} s</dd>");
    }
    if let Some(gc) = &c.gc {
        *out += &gc_facts(gc);
    }
    *out += "</dl>";
    let head: String = dumps.iter().map(|(d, _)| format!("<th scope=\"col\">{}</th>", Text(title(d)))).collect();

    *out += "<h3>Hang suspects</h3>";
    let suspects: Vec<_> = c.threads.iter().filter(|r| r.suspect.is_some()).collect();
    if c.mixed_formats {
        *out += "<p>Threads cannot be matched between these formats. Compare dumps of one format.</p>";
    } else if suspects.is_empty() {
        *out += "<p>No thread keeps the same suspicious stack in every dump.</p>";
    } else {
        *out += &format!("<div class=\"scroll\"><table><thead><tr><th scope=\"col\">Thread</th><th scope=\"col\">Why</th>{head}</tr></thead><tbody>");
        let more = suspects.len().saturating_sub(LISTED);
        for r in suspects.into_iter().take(LISTED) {
            *out += &format!("<tr><td>{}</td><td>{}</td>", Text(&r.name), r.suspect.unwrap_or_default());
            for (d, cell) in r.cells.iter().enumerate() {
                let Some(x) = cell else { continue }; // a suspect exists in every dump
                let mut mark = tag(x.severity);
                if listed[d].1[x.thread] {
                    mark = format!("<a href=\"#d{d}-t{}\">{mark}</a>", x.thread);
                }
                *out += &format!("<td>{mark} <span class=\"value\">{}</span></td>", Text(short_method(x.top.as_deref().unwrap_or_default())));
            }
            *out += "</tr>";
        }
        *out += "</tbody></table></div>";
        if more > 0 {
            *out += &format!("<p>{more} more suspects are not listed.</p>");
        }
    }

    if !c.monitors.is_empty() {
        *out += &format!("<h3>Monitors</h3><div class=\"scroll\"><table><thead><tr><th scope=\"col\">Lock</th>{head}</tr></thead><tbody>");
        for r in &c.monitors {
            *out += &format!("<tr><td>{} <span class=\"value\">{}</span></td>", Text(short(&r.lock.class)), Text(&r.lock.id));
            for (cell, (dump, _)) in r.cells.iter().zip(dumps) {
                *out += &match cell {
                    _ if !dump.shows_locks => "<td>Not given</td>".to_string(),
                    None => "<td>Not in use</td>".to_string(),
                    Some(m) => format!("<td>{} blocked, {} waiting<br>{}</td>", m.blocked, m.waiting, m.owner.as_ref().map_or("No owner".into(), |o| format!("Held by {}", Text(o)))),
                };
            }
            *out += "</tr>";
        }
        *out += "</tbody></table></div>";
    }
    *out += "</section>\n";
}

fn gc_facts(gc: &analysis::GcRate) -> String {
    let rate = |n| gc.per_minute(n).filter(|r| *r > 0.0).map_or(String::new(), |r| format!(", {r:.1} per minute"));
    format!(
        "<dt>Collections</dt><dd>{}{}</dd><dt>Allocation failures</dt><dd>{}{}</dd><dt>GC history covers</dt><dd>{:.1} s</dd>",
        gc.collections,
        rate(gc.collections),
        gc.allocation_failures,
        rate(gc.allocation_failures),
        gc.seconds
    )
}

fn section(out: &mut String, d: usize, dump: &Dump, analysis: &Analysis, (order, listed): &(Vec<usize>, Vec<bool>)) {
    let link = |i: usize| {
        let name = Text(&dump.threads[i].name);
        if listed[i] { format!("<a href=\"#d{d}-t{i}\">{name}</a>") } else { name.to_string() }
    };
    // Lists name at most this many threads.
    let links = |threads: &[usize]| {
        let shown: Vec<String> = threads.iter().take(50).map(|i| link(*i)).collect();
        let more = threads.len() - shown.len();
        shown.join(", ") + &if more > 0 { format!(" and {more} more") } else { String::new() }
    };

    *out += &format!("<section id=\"d{d}\"><h2>{}</h2><dl>", Text(title(dump)));
    let facts = [("File", &dump.path), ("JVM", &dump.jvm)];
    for (name, value) in facts.into_iter().chain(dump.cause.as_ref().map(|c| ("Reason", c))).filter(|(_, v)| !v.is_empty()) {
        *out += &format!("<dt>{name}</dt><dd class=\"value\">{}</dd>", Text(value));
    }
    if let Some(i) = dump.current_thread {
        *out += &format!("<dt>Current thread</dt><dd>{}</dd>", link(i));
    }
    *out += "</dl><ul class=\"strip\">";
    for (severity, class, label) in SEVERITIES {
        let n = analysis.severity.iter().filter(|s| **s == severity).count();
        if n > 0 || severity != Severity::Unknown {
            *out += &format!("<li class=\"{class}\"><b>{n}</b>{label}</li>");
        }
    }
    *out += "</ul><h3>Findings</h3>";
    if analysis.findings.is_empty() {
        *out += "<p>No deadlock and no lock contention.</p>";
    }
    for f in &analysis.findings {
        *out += &format!("<h4>{}</h4><p>{}</p>", Text(&f.title), Text(&f.detail));
        *out += &format!("<p><b>What to do:</b> {}</p>", Text(f.advice));
        if let Some(holder) = f.holder {
            let blocked: Vec<usize> = f.threads.iter().copied().filter(|t| *t != holder).collect();
            *out += &format!("<p>Holds the lock: {}. Blocked: {}</p>", link(holder), links(&blocked));
        } else if !f.threads.is_empty() {
            *out += &format!("<p>{}</p>", links(&f.threads));
        }
    }

    groups(out, "Where threads are", &analysis.methods, |g| short_method(&g.label).to_string(), links);
    groups(out, "Threads with identical stacks", &analysis.stacks, |g| short_method(method(&g.label)).to_string(), links);

    let contended: Vec<_> = analysis.monitors.iter().filter(|m| !m.blocked.is_empty()).collect();
    if !contended.is_empty() {
        *out += "<h3>Locks that block threads</h3><table><thead><tr><th scope=\"col\">Lock</th><th scope=\"col\">Held by</th><th scope=\"col\">Blocked</th><th class=\"n\" scope=\"col\">Blocked in total</th></tr></thead><tbody>";
        for m in contended {
            let owner = match &m.owner {
                Owner::Thread(i) => link(*i),
                Owner::Missing(name) => format!("{}, not in this dump", Text(name)),
                Owner::Unowned => "Nobody".into(),
                Owner::Unknown => "Not shown".into(),
            };
            *out += &format!("<tr><td>{} <span class=\"value\">{}</span></td><td>{owner}</td><td>{}</td><td class=\"n\">{}</td></tr>", Text(short(&m.lock.class)), Text(&m.lock.id), links(&m.blocked), m.behind);
        }
        *out += "</tbody></table>";
    }

    memory(out, dump, analysis);

    if !dump.info.is_empty() || !dump.arguments.is_empty() || !dump.limits.is_empty() || !dump.env.is_empty() {
        // Every secret is collected before anything is written.
        let mut secrets = Vec::new();
        for a in &dump.arguments {
            mask::jvm_argument(a, &mut secrets);
        }
        for v in &dump.env {
            mask::variable(&v.name, &v.value, &mut secrets);
        }
        for (_, value) in &dump.info {
            mask::line(value, &mut secrets);
        }
        *out += "<h3>JVM</h3><dl>";
        for (name, value) in &dump.info {
            *out += &format!("<dt>{}</dt><dd class=\"value\">{}</dd>", Text(name), Text(mask::redact(value, &secrets, mask::line)));
        }
        *out += "</dl>";
        if !dump.limits.is_empty() {
            *out += "<table><thead><tr><th scope=\"col\">User limit</th><th class=\"n\" scope=\"col\">Soft</th><th class=\"n\" scope=\"col\">Hard</th></tr></thead><tbody>";
            for l in &dump.limits {
                *out += &format!("<tr><td>{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td></tr>", Text(&l.name), Text(&l.soft), Text(&l.hard));
            }
            *out += "</tbody></table>";
        }
        if !dump.arguments.is_empty() {
            let lines: Vec<String> = dump.arguments.iter().map(|a| mask::redact(a, &secrets, mask::jvm_argument)).collect();
            *out += &format!("<details><summary>{}</summary><pre>{}</pre></details>", count(lines.len(), "JVM argument"), Text(lines.join("\n")));
        }
        if !dump.env.is_empty() {
            let shown = |v: &EnvVar| mask::redact(&v.value, &secrets, |value, s| mask::variable(&v.name, value, s));
            let lines: Vec<String> = dump.env.iter().map(|v| format!("{}={}", v.name, shown(v))).collect();
            *out += &format!("<details><summary>{}</summary><pre>{}</pre></details>", count(lines.len(), "environment variable"), Text(lines.join("\n")));
        }
    }

    *out += "<h3>All threads</h3>";
    let more = dump.threads.len() - order.len();
    if more > 0 {
        *out += &format!("<p>The {LISTED} most severe threads are listed. {more} more are not.</p>");
    }
    for &i in order {
        let t = &dump.threads[i];
        let stack: Vec<&str> = t.stack.iter().map(|l| l.text.as_str()).collect();
        // Browsers open a closed <details> when a link leads to something inside it.
        let top = Text(short_method(t.top_method().unwrap_or_default()));
        *out += &format!("<details><summary>{} {} <span class=\"value\">{top}</span></summary>", tag(analysis.severity[i]), Text(&t.name));
        *out += &format!("<p id=\"d{d}-t{i}\">State: {}, native ID <span class=\"value\">{}</span></p>", Text(t.state_text()), Text(&t.native_id));
        if stack.is_empty() { *out += "</details>\n" } else { *out += &format!("<pre>{}</pre></details>\n", Text(stack.join("\n"))) }
    }
    *out += "</section>\n";
}

fn groups(out: &mut String, heading: &str, groups: &[Group], name: impl Fn(&Group) -> String, links: impl Fn(&[usize]) -> String) {
    if groups.is_empty() {
        return;
    }
    *out += &format!("<h3>{heading}</h3><table><thead><tr><th scope=\"col\">Top frame</th><th class=\"n\" scope=\"col\">Threads</th><th scope=\"col\">Names</th></tr></thead><tbody>");
    for g in groups.iter().take(20) {
        *out += &format!("<tr><td class=\"value\">{}</td><td class=\"n\">{}</td><td>{}</td></tr>", Text(name(g)), g.threads.len(), links(&g.threads));
    }
    *out += "</tbody></table>";
    if groups.len() > 20 {
        *out += &format!("<p>{} smaller groups are not listed.</p>", groups.len() - 20);
    }
}

fn memory(out: &mut String, dump: &Dump, analysis: &Analysis) {
    let usage: Vec<&Usage> = dump.heap.iter().chain(&dump.segments).collect();
    let sizes = [("Maximum heap (-Xmx)", dump.max_heap), ("Initial heap (-Xms)", dump.initial_heap)];
    if usage.is_empty() && dump.native_memory.is_empty() && analysis.gc.is_none() && sizes.iter().all(|s| s.1.is_none()) {
        return;
    }
    *out += "<h3>Memory</h3>";
    let settings: String = sizes.iter().filter_map(|(name, size)| size.map(|n| format!("<dt>{name}</dt><dd>{}</dd>", bytes(n)))).collect();
    if !settings.is_empty() {
        *out += &format!("<dl>{settings}</dl>");
    }
    if let Some(gc) = &analysis.gc {
        *out += &format!("<dl>{}</dl>", gc_facts(gc));
    }
    if !usage.is_empty() {
        *out += "<table><thead><tr><th scope=\"col\">Area</th><th class=\"n\" scope=\"col\">Used</th><th class=\"n\" scope=\"col\">Committed</th><th class=\"n\" scope=\"col\">Share</th></tr></thead><tbody>";
        for u in usage {
            let share = if u.total > 0 { format!("{}%", h_percent(u)) } else { String::new() };
            *out += &format!("<tr><td>{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{share}</td></tr>", Text(&u.name), bytes(u.used), bytes(u.total));
        }
        *out += "</tbody></table>";
    }
    if !dump.native_memory.is_empty() {
        *out += "<details><summary>Native memory</summary><table><thead><tr><th scope=\"col\">Category</th><th class=\"n\" scope=\"col\">Size</th><th class=\"n\" scope=\"col\">Allocations</th></tr></thead><tbody>";
        for n in &dump.native_memory {
            let indent = (n.depth.max(1) - 1) * 20;
            *out += &format!("<tr><td style=\"padding-left:{indent}px\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td></tr>", Text(&n.name), bytes(n.bytes), n.allocations);
        }
        *out += "</tbody></table></details>";
    }
}
