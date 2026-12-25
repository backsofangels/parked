//! Opens gzip and zip files.

/// Calls `visit` once per entry, with `None` as the name for a plain or gzip file.
///
/// Stub: every file is passed through as it is.
#[allow(clippy::type_complexity)] // the visitor signature is the contract
pub fn unpack(bytes: Vec<u8>, visit: &mut dyn FnMut(Option<&str>, Result<Vec<u8>, String>)) -> Result<(), String> {
    visit(None, Ok(bytes));
    Ok(())
}
