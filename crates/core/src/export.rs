//! The dumps as CSV or JSON, for other tools.

use crate::Dump;
use crate::analysis::Analysis;

/// Stub: empty.
pub fn csv(dumps: &[(&Dump, &Analysis)]) -> String {
    let _ = dumps;
    String::new()
}

/// Stub: always an error.
pub fn json(dumps: &[(&Dump, &Analysis)]) -> Result<String, String> {
    let _ = dumps;
    Err("JSON export is not available yet.".into())
}
