//! Reads Java thread dumps (IBM/OpenJ9 javacores and HotSpot) and explains them.

pub mod analysis;
pub mod compare;
mod hotspot;
mod javacore;
mod mask;
pub mod report;
pub mod session;
pub mod settings;

use serde::Serialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    HotSpot,
    Javacore,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Runnable,
    Blocked,
    Waiting,
    Parked,
    Sleeping,
    Suspended,
    Terminated,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct Lock {
    /// Address as printed in the dump, or empty when the dump gives none.
    pub id: String,
    pub class: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum WaitKind {
    /// Wants to enter a `synchronized` block.
    Enter,
    /// Called `Object.wait()` and has released the monitor.
    Notify,
    /// Parked by `java.util.concurrent`.
    Park,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase", tag = "kind", content = "value")]
pub enum Owner {
    /// Index into `Dump::threads`.
    Thread(usize),
    /// The dump names an owner that is not among its threads.
    Missing(String),
    Unowned,
    Unknown,
}

impl Owner {
    pub fn thread(&self) -> Option<usize> {
        match self {
            Owner::Thread(i) => Some(*i),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Wait {
    pub lock: Lock,
    pub kind: WaitKind,
    pub owner: Owner,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LineKind {
    Frame,
    Lock,
    Native,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StackLine {
    pub kind: LineKind,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Thread {
    pub name: String,
    /// VM thread address: stable for the life of the thread.
    pub id: String,
    pub native_id: String,
    pub state: State,
    /// The state exactly as the dump words it.
    pub raw_state: String,
    pub daemon: bool,
    pub priority: Option<i32>,
    pub cpu_ms: Option<f64>,
    pub allocated: Option<u64>,
    pub stack: Vec<StackLine>,
    pub waiting: Option<Wait>,
    pub holds: Vec<Lock>,
    /// First and last line in the source file, 1-based.
    pub lines: (usize, usize),
}

impl Thread {
    fn new(name: String, line: usize) -> Self {
        Thread {
            name,
            id: String::new(),
            native_id: String::new(),
            state: State::Unknown,
            raw_state: String::new(),
            daemon: false,
            priority: None,
            cpu_ms: None,
            allocated: None,
            stack: Vec::new(),
            waiting: None,
            holds: Vec::new(),
            lines: (line, line),
        }
    }

    pub fn frames(&self) -> impl Iterator<Item = &str> {
        self.stack.iter().filter(|l| l.kind == LineKind::Frame).map(|l| l.text.as_str())
    }

    /// The state as the dump words it, with the letters of a javacore explained.
    pub fn state_text(&self) -> String {
        match self.raw_state.len() {
            0 => "not given".into(),
            1 | 2 => format!("{} ({})", self.raw_state, format!("{:?}", self.state).to_lowercase()),
            _ => self.raw_state.clone(),
        }
    }

    /// `package.Class.method` of the top Java frame.
    pub fn top_method(&self) -> Option<&str> {
        self.frames().next().map(method)
    }

    fn hold(&mut self, lock: Lock) {
        if !self.holds.iter().any(|l| l.id == lock.id) {
            self.holds.push(lock);
        }
    }
}

/// `package.Class.method` of a frame such as `a.B.c(B.java:1)`.
pub fn method(frame: &str) -> &str {
    frame.split('(').next().unwrap_or(frame)
}

#[derive(Debug, Clone, Serialize)]
pub struct Usage {
    pub name: String,
    pub total: u64,
    pub used: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct MemoryNode {
    pub depth: usize,
    pub name: String,
    pub bytes: u64,
    pub allocations: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GcEvent {
    /// Milliseconds since midnight GMT; the dump does not give the date.
    pub at: i64,
    pub text: String,
}

/// One `ulimit` row, as printed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Limit {
    pub name: String,
    pub soft: String,
    pub hard: String,
}

/// One environment variable, unmasked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EnvVar {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Dump {
    /// File name, plus the position when the file holds several dumps.
    pub label: String,
    pub path: String,
    pub format: Format,
    pub time: Option<String>,
    /// Local wall-clock time in milliseconds, only meaningful between dumps.
    #[serde(skip)]
    pub at: Option<i64>,
    pub jvm: String,
    pub cause: Option<String>,
    /// Environment facts in dump order.
    pub info: Vec<(String, String)>,
    pub arguments: Vec<String>,
    pub limits: Vec<Limit>,
    pub env: Vec<EnvVar>,
    /// The thread that wrote the dump, or that crashed. Index into `threads`.
    pub current_thread: Option<usize>,
    pub threads: Vec<Thread>,
    pub heap: Option<Usage>,
    pub segments: Vec<Usage>,
    pub native_memory: Vec<MemoryNode>,
    /// Newest first, as in the dump.
    pub gc_events: Vec<GcEvent>,
    /// Deadlocks the JVM itself reports, as thread names.
    pub jvm_deadlocks: Vec<Vec<String>>,
    /// False when the dump cannot show who owns `java.util.concurrent` locks.
    pub shows_synchronizers: bool,
}

impl Dump {
    fn new(format: Format, path: &str) -> Self {
        Dump {
            label: String::new(),
            path: path.to_string(),
            format,
            time: None,
            at: None,
            jvm: String::new(),
            cause: None,
            info: Vec::new(),
            arguments: Vec::new(),
            limits: Vec::new(),
            env: Vec::new(),
            current_thread: None,
            threads: Vec::new(),
            heap: None,
            segments: Vec::new(),
            native_memory: Vec::new(),
            gc_events: Vec::new(),
            jvm_deadlocks: Vec::new(),
            shows_synchronizers: false,
        }
    }

    /// Index of the only thread with this name.
    fn unique_name(&self, name: &str) -> Option<usize> {
        let mut hits = self.threads.iter().enumerate().filter(|(_, t)| t.name == name);
        match (hits.next(), hits.next()) {
            (Some((i, _)), None) => Some(i),
            _ => None,
        }
    }

    fn by_id(&self) -> HashMap<String, usize> {
        self.threads.iter().enumerate().map(|(i, t)| (t.id.clone(), i)).collect()
    }
}

/// Decodes a dump file. Windows PowerShell redirection writes UTF-16.
pub fn decode(bytes: &[u8]) -> String {
    let utf16 = |unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes[2..].as_chunks().0.iter().map(|c| unit(*c)).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, ..] => utf16(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => utf16(u16::from_be_bytes),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// Parses every dump in a file. An empty result means the file holds none.
pub fn parse(path: &str, text: &str) -> Vec<Dump> {
    let mut dumps = javacore::parse(path, text);
    dumps.extend(hotspot::parse(path, text));
    dumps.retain(|d| !d.threads.is_empty());
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let many = dumps.len() > 1;
    for (i, dump) in dumps.iter_mut().enumerate() {
        dump.label = if many { format!("{file} #{}", i + 1) } else { file.to_string() };
    }
    dumps
}

/// Reads and parses one file.
pub fn load(path: &std::path::Path) -> Result<Vec<Dump>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Cannot read the file: {e}"))?;
    let dumps = parse(&path.to_string_lossy(), &decode(&bytes));
    if dumps.is_empty() {
        return Err("No Java thread dump found in this file.".into());
    }
    Ok(dumps)
}

/// Reads `2026-12-23 23:10:03` and `2026/12/23 at 23:11:15:271`.
/// Returns the text as shown to people and a comparable millisecond value.
fn parse_time(text: &str) -> Option<(String, i64)> {
    let n: Vec<i64> = text
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().ok())
        .collect::<Option<_>>()?;
    let [y, mo, d, h, mi, s, ..] = n[..] else { return None };
    if !(1990..2200).contains(&y) || !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || s > 60 {
        return None;
    }
    let ms = n.get(6).copied().filter(|ms| *ms < 1000).unwrap_or(0);
    // Days from civil date (Howard Hinnant).
    let (yy, mm) = if mo <= 2 { (y - 1, mo + 9) } else { (y, mo - 3) };
    let days = yy * 365 + yy / 4 - yy / 100 + yy / 400 + (mm * 153 + 2) / 5 + d;
    let at = (((days * 24 + h) * 60 + mi) * 60 + s) * 1000 + ms;
    Some((format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}"), at))
}

/// Text between `start` and the next `end`.
fn between<'a>(text: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let rest = &text[text.find(start)? + start.len()..];
    Some(rest[..rest.find(end).unwrap_or(rest.len())].trim())
}
