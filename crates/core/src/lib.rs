//! Reads Java thread dumps (IBM/OpenJ9 javacores and HotSpot) and explains them.

pub mod analysis;
pub mod archive;
pub mod compare;
mod dump_file;
pub mod export;
pub mod flame;
mod hotspot;
mod javacore;
mod mask;
pub mod report;
pub mod server;
pub mod session;
pub mod settings;

use serde::Serialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    HotSpot,
    Javacore,
    /// `jcmd <pid> Thread.dump_to_file`, text or JSON.
    DumpToFile,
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
    /// None when the dump does not say.
    pub daemon: Option<bool>,
    pub priority: Option<i32>,
    pub cpu_ms: Option<f64>,
    pub allocated: Option<u64>,
    pub stack: Vec<StackLine>,
    pub waiting: Option<Wait>,
    pub holds: Vec<Lock>,
    /// First and last line in the source file, 1-based.
    pub lines: (usize, usize),
    /// None when the dump does not say.
    #[serde(rename = "virtual")]
    pub is_virtual: Option<bool>,
    /// Byte range in the source file, used instead of `lines` to show the source. JSON only.
    #[serde(skip)]
    pub span: Option<(usize, usize)>,
}

impl Thread {
    fn new(name: String, line: usize) -> Self {
        Thread {
            name,
            id: String::new(),
            native_id: String::new(),
            state: State::Unknown,
            raw_state: String::new(),
            daemon: None,
            priority: None,
            cpu_ms: None,
            allocated: None,
            stack: Vec::new(),
            waiting: None,
            holds: Vec::new(),
            lines: (line, line),
            is_virtual: None,
            span: None,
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

/// The latest allocation the JVM's trace history shows as failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FailedAllocation {
    pub bytes: u64,
    pub space: String,
    /// None when the class list of the dump does not hold the address.
    pub class: Option<String>,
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
    /// `-Xmx` in bytes; None when not given, as JVM defaults are not guessed.
    pub max_heap: Option<u64>,
    /// `-Xms` in bytes.
    pub initial_heap: Option<u64>,
    /// `-Xsoftmx` in bytes: the OpenJ9 limit below `-Xmx`.
    pub soft_max_heap: Option<u64>,
    pub failed_allocation: Option<FailedAllocation>,
    pub segments: Vec<Usage>,
    pub native_memory: Vec<MemoryNode>,
    /// Newest first, as in the dump.
    pub gc_events: Vec<GcEvent>,
    /// Deadlocks the JVM itself reports, as thread names.
    pub jvm_deadlocks: Vec<Vec<String>>,
    /// False when the dump cannot show who owns `java.util.concurrent` locks.
    pub shows_synchronizers: bool,
    /// False when the dump gives no thread states.
    pub shows_states: bool,
    /// False when the dump gives no locks.
    pub shows_locks: bool,
    /// Threads of the file that are not in `threads`.
    pub omitted_threads: usize,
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
            max_heap: None,
            initial_heap: None,
            soft_max_heap: None,
            failed_allocation: None,
            segments: Vec::new(),
            native_memory: Vec::new(),
            gc_events: Vec::new(),
            jvm_deadlocks: Vec::new(),
            shows_synchronizers: false,
            shows_states: true,
            shows_locks: true,
            omitted_threads: 0,
        }
    }

    fn read_heap_sizes(&mut self) {
        let options: Vec<&str> = if self.arguments.is_empty() {
            self.info.iter().find(|i| i.0 == "Command line").map_or(Vec::new(), |i| jvm_options(&i.1))
        } else {
            self.arguments.iter().map(String::as_str).collect()
        };
        // Unreadable values are skipped: OpenJ9 also has `-Xmxcl25` and `-Xmso256k`.
        let last = |flags: [&str; 2]| options.iter().filter_map(|o| flags.iter().find_map(|f| o.strip_prefix(f)).and_then(size)).next_back();
        let max = last(["-Xmx", "-XX:MaxHeapSize="]);
        let initial = last(["-Xms", "-XX:InitialHeapSize="]);
        let soft = last(["-Xsoftmx", "-Xsoftmx"]);
        (self.max_heap, self.initial_heap, self.soft_max_heap) = (max, initial, soft);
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

/// `256m` in bytes. Zero and values too large for 64 bits give None.
fn size(text: &str) -> Option<u64> {
    let shift = match text.bytes().last()? {
        b'k' | b'K' => 10,
        b'm' | b'M' => 20,
        b'g' | b'G' => 30,
        b't' | b'T' => 40,
        _ => 0,
    };
    let digits = &text[..text.len() - usize::from(shift > 0)];
    digits.parse::<u64>().ok()?.checked_mul(1 << shift).filter(|n| *n > 0)
}

/// The JVM options of a command line, without the arguments of the program.
fn jvm_options(line: &str) -> Vec<&str> {
    let words: Vec<&str> = line.split_whitespace().collect();
    // The path of the launcher may contain spaces.
    let launcher = words.iter().position(|w| {
        let file = w.trim_matches('"').rsplit(['/', '\\']).next().unwrap_or("");
        ["java", "javaw", "java.exe", "javaw.exe"].contains(&file)
    });
    let mut rest = words.into_iter().skip(launcher.map_or(1, |i| i + 1));
    let mut options = Vec::new();
    while let Some(word) = rest.next() {
        match word {
            "-jar" | "-m" | "--module" => break,
            "-cp" | "-classpath" | "--class-path" | "-p" | "--module-path" | "--upgrade-module-path" | "--add-modules" | "--add-opens" | "--add-exports" | "--add-reads" => {
                rest.next();
            }
            // The main class.
            _ if !word.starts_with('-') => break,
            _ => options.push(word),
        }
    }
    options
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

/// Stack lines and threads each parser keeps per file, as each costs heap memory. The rest is
/// counted in `omitted_threads`: a few hundred KB of gzip can otherwise expand to many GB.
const MAX_LINES: usize = 5_000_000;

/// Parses every dump in a file. An empty result means the file holds none.
pub fn parse(path: &str, text: &str) -> Vec<Dump> {
    parse_capped(path, text, &mut { MAX_LINES })
}

/// `room` is what is left of `MAX_LINES`, shared by all entries of an archive.
fn parse_capped(path: &str, text: &str, room: &mut usize) -> Vec<Dump> {
    let mut dumps = javacore::parse_capped(path, text, room);
    dumps.extend(hotspot::parse_capped(path, text, room));
    dumps.extend(dump_file::parse_capped(path, text, room));
    // A dump whose threads are all over the limit still says how many there were.
    dumps.retain(|d| !d.threads.is_empty() || d.omitted_threads > 0);
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let many = dumps.len() > 1;
    for (i, dump) in dumps.iter_mut().enumerate() {
        dump.read_heap_sizes();
        dump.label = if many { format!("{file} #{}", i + 1) } else { file.to_string() };
    }
    dumps
}

/// The path of an archive entry, as `Dump::path` shows it.
fn entry_path(file: &str, entry: Option<&str>) -> String {
    entry.map_or_else(|| file.to_string(), |name| format!("{file}!/{name}"))
}

/// Reads and parses one file or archive. An entry that cannot be read fails the whole call.
pub fn load(path: &std::path::Path) -> Result<Vec<Dump>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Cannot read the file: {e}"))?;
    let file = path.to_string_lossy();
    let (mut dumps, mut failure) = (Vec::new(), None);
    let mut room = MAX_LINES;
    archive::unpack(bytes, &mut |name, data| match data {
        Ok(bytes) => dumps.extend(parse_capped(&entry_path(&file, name), &decode(&bytes), &mut room)),
        Err(e) => {
            failure.get_or_insert(format!("{}: {e}", entry_path(&file, name)));
        }
    })?;
    if let Some(e) = failure {
        return Err(e);
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_share_the_line_budget_and_omitted_dumps_stay() {
        let text = "Full thread dump X:\n\n\"a\" tid=0x1 nid=0x1 runnable\n\tat a.B.c\n";
        let mut room = 2;
        assert_eq!(parse_capped("1", text, &mut room)[0].threads.len(), 1);
        let second = parse_capped("2", text, &mut room).remove(0);
        assert_eq!((second.threads.len(), second.omitted_threads), (0, 1));
        let analysis = analysis::analyze(&second);
        assert!(report::report(&[(&second, &analysis)]).contains("1 thread not shown"));
    }
}
