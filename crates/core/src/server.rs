//! What an application server adds: thread pools, requests in progress, and waits for pooled connections.

use crate::analysis::{Finding, Level, Severity, is_jdk, label};
use crate::*;
use std::collections::BTreeMap;

/// Threads whose names differ only in the number at the end. The dump gives no pool maximum.
#[derive(Debug, Clone, Serialize)]
pub struct Pool {
    pub name: String,
    pub total: usize,
    pub idle: usize,
    pub blocked: usize,
    /// No Java stack, labelled LISTEN or KEEP-ALIVE, or an unknown state: not known to be idle or working.
    pub other: usize,
    /// The rest.
    pub busy: usize,
    pub threads: Vec<usize>,
}

/// Request threads that run the same servlet.
#[derive(Debug, Clone, Serialize)]
pub struct Request {
    /// The servlet class, or the method `ServletWrapper.service` called.
    pub label: String,
    /// `label` is a method, not a class.
    pub is_method: bool,
    /// The most common top frame outside the container, and how many of `threads` have it.
    pub app: Option<String>,
    pub app_threads: usize,
    pub threads: Vec<usize>,
}

/// The pools that serve requests: with no idle thread, the next request has to queue.
const REQUEST_POOLS: [&str; 5] = ["WebContainer", "ORB.thread.pool", "SIBJMSRAThreadPool", "WMQJCAResourceAdapter", "Default Executor"];

/// `WebContainer : 3`, `WebContainer : DMN3` and `Default Executor-thread-3`.
fn pool_name(name: &str) -> Option<&str> {
    let number = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    name.rsplit_once(" : ")
        .filter(|(_, n)| number(n.strip_prefix("DMN").unwrap_or(n)))
        .or_else(|| name.rsplit_once("-thread-").filter(|(_, n)| number(n)))
        .map(|(pool, _)| pool)
        .filter(|pool| !pool.is_empty())
}

pub(crate) fn pools(dump: &Dump, severity: &[Severity]) -> Vec<Pool> {
    let mut found: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, t) in dump.threads.iter().enumerate() {
        if let Some(name) = pool_name(&t.name) {
            found.entry(name).or_default().push(i);
        }
    }
    let mut pools: Vec<Pool> = found
        .into_iter()
        .filter(|(_, threads)| threads.len() > 1)
        .map(|(name, threads)| {
            let labels: Vec<_> = threads.iter().map(|i| label(&dump.threads[*i], severity[*i])).collect();
            let idle = labels.iter().filter(|l| **l == Some("IDLE")).count();
            let other = threads.iter().zip(&labels).filter(|(i, l)| match l {
                Some(l) => *l != "IDLE",
                None => matches!(severity[**i], Severity::Internal | Severity::Unknown),
            }).count();
            let blocked = threads.iter().filter(|i| matches!(severity[**i], Severity::Blocked | Severity::Deadlocked)).count();
            let total = threads.len();
            Pool { name: name.into(), total, idle, blocked, other, busy: total - idle - blocked - other, threads }
        })
        .collect();
    pools.sort_by_key(|p| std::cmp::Reverse(p.total));
    pools
}

/// A frame of Java itself. Unlike `is_jdk`, `com.ibm.` does not count: it also holds drivers and applications.
fn is_java(method: &str) -> bool {
    method.starts_with("com.sun.") || is_jdk(method) && !method.starts_with("com.ibm.")
}

/// A frame of Java or of the application server, so not the application's.
fn is_container(method: &str) -> bool {
    is_java(method) || ["com.ibm.ws.", "com.ibm.jsse2.", "com.ibm.crypto.", "org.apache.tomcat.", "org.apache.catalina.", "org.apache.coyote.", "com.ibm.wsspi.", "com.ibm.ejs.", "com.ibm.io.", "com.ibm.rmi.", "com.ibm.CORBA.", "jakarta.", "org.apache.jasper."].iter().any(|p| method.starts_with(p))
}

/// The servlet, or the method the servlet wrapper called, of the outermost request on this stack.
/// True marks a method.
fn servlet(frames: &[&str]) -> Option<(String, bool)> {
    let http = |m: &str| matches!(m, "javax.servlet.http.HttpServlet.service" | "jakarta.servlet.http.HttpServlet.service");
    let class = |m: &str| m.rsplit_once('.').map_or(m, |p| p.0).to_string();
    // Top frame first, so the outermost is the last one and what it calls comes before it.
    if let Some(at) = frames.iter().rposition(|f| http(f)) {
        let above = frames[..at].iter().rev().find(|f| {
            let class = class(f);
            !class.ends_with(".servlet.http.HttpServlet") && !class.ends_with(".HttpJspBase")
        });
        return Some((class(above.unwrap_or(&frames[at])), false));
    }
    let wrapper = "com.ibm.ws.webcontainer.servlet.ServletWrapper.";
    let at = frames.iter().rposition(|f| f.strip_prefix(wrapper) == Some("service"))?;
    Some((frames[..at].iter().rev().find(|f| !f.starts_with(wrapper)).unwrap_or(&frames[at]).to_string(), true))
}

pub(crate) fn requests(dump: &Dump) -> Vec<Request> {
    // Per servlet: its threads, and how many have each top application frame.
    type Threads<'a> = (Vec<usize>, BTreeMap<&'a str, usize>);
    let mut found: BTreeMap<(String, bool), Threads> = BTreeMap::new();
    for (i, t) in dump.threads.iter().enumerate() {
        let frames: Vec<&str> = t.frames().map(method).collect();
        let Some(key) = servlet(&frames) else { continue };
        let (threads, tops) = found.entry(key).or_default();
        threads.push(i);
        if let Some(top) = frames.iter().find(|f| !is_container(f)) {
            *tops.entry(top).or_default() += 1;
        }
    }
    let mut requests: Vec<Request> = found
        .into_iter()
        .map(|((label, is_method), (threads, tops))| {
            // Ties go to the first name, so the answer does not change between runs.
            let top = tops.into_iter().min_by_key(|(name, n)| (std::cmp::Reverse(*n), *name));
            Request { label, is_method, app: top.map(|t| t.0.to_string()), app_threads: top.map_or(0, |t| t.1), threads }
        })
        .collect();
    requests.sort_by_key(|r| std::cmp::Reverse(r.threads.len()));
    requests
}

/// The frame that asked for a connection, if this thread is waiting in the pool for one.
/// With other code above the pool, such as a driver, it may be creating a connection instead.
fn connection_wait(t: &Thread) -> Option<Option<&str>> {
    let mut frames = t.frames().map(method).skip_while(|f| is_java(f)).peekable();
    // The pool's own helpers, such as `queueRequest`, may sit above the method that asked for them.
    let mut asked = false;
    while let Some(f) = frames.next_if(|f| f.starts_with("com.ibm.ejs.j2c.FreePool.")) {
        asked |= f == "com.ibm.ejs.j2c.FreePool.createOrWaitForConnection";
    }
    if !asked {
        return None;
    }
    // Also `waitImpl` of OpenJ9 and `wait0` of newer HotSpot.
    t.top_method().filter(|top| top.starts_with("java.lang.Object.wait"))?;
    Some(frames.find(|f| !is_container(f)))
}

pub(crate) fn findings(dump: &Dump, severity: &[Severity], pools: &[Pool]) -> Vec<Finding> {
    const LISTED: usize = 8;
    let mut found = Vec::new();
    let waits: Vec<(usize, Option<&str>)> = dump
        .threads
        .iter()
        .enumerate()
        .filter(|(i, _)| severity[*i] == Severity::Waiting)
        .filter_map(|(i, t)| connection_wait(t).map(|from| (i, from)))
        .collect();
    if !waits.is_empty() {
        let listed: Vec<String> = waits.iter().take(LISTED).map(|(i, from)| format!("{}: {}", dump.threads[*i].name, from.unwrap_or("no application frame"))).collect();
        let more = match waits.len().saturating_sub(LISTED) {
            0 => String::new(),
            n => format!("; and {n} more"),
        };
        found.push(Finding {
            level: Level::Warning,
            title: format!("{} for a connection from a pool", if waits.len() == 1 { "1 thread waits".into() } else { format!("{} threads wait", waits.len()) }),
            detail: format!("Requested by {}{more}.", listed.join("; ")),
            advice: "A wait that times out is logged as J2CA0045E in SystemOut.log (messages.log on Liberty). Find out why connections are not returned to the pool sooner, such as slow statements or connections that are never closed, before you raise the pool's maximum.",
            threads: waits.iter().map(|w| w.0).collect(),
            holder: None,
        });
    }
    for p in pools {
        // A thread without a Java stack, or one that listens, means the pool may not be full of work.
        if p.total >= 4 && p.idle == 0 && p.other == 0 && REQUEST_POOLS.contains(&p.name.as_str()) {
            let blocked = if p.blocked > 0 { format!(" and {} blocked", p.blocked) } else { String::new() };
            found.push(Finding {
                level: Level::Warning,
                title: format!("No idle thread in pool {}", p.name),
                detail: format!("No idle thread: {} of {} busy{blocked}; the dump does not show the pool's maximum.", p.busy, p.total),
                advice: "Look at what these threads are doing: if many are in the same method, start there. Take two more dumps a few seconds apart, and compare the number of threads with the pool's configured maximum.",
                threads: p.threads.clone(),
                holder: None,
            });
        }
    }
    found
}
