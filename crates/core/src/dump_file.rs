//! `jcmd <pid> Thread.dump_to_file`, text and JSON.

use crate::Dump;

/// Stub: recognises nothing yet.
pub fn parse(path: &str, text: &str) -> Vec<Dump> {
    let _ = (path, text);
    Vec::new()
}
