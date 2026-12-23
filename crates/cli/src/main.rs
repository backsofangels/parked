use dump_core::{report::report, session::Session};
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut files: Vec<String> = std::env::args().skip(1).collect();
    // The extension keeps a forgotten output name from overwriting a dump.
    let Some(output) = files.pop_if(|f| f.to_lowercase().ends_with(".html")).filter(|_| !files.is_empty()) else {
        eprintln!("Usage: dump-report <dump file>... <report.html>");
        return ExitCode::from(2);
    };
    let mut session = Session::default();
    let failures = session.open(&files);
    for f in &failures {
        eprintln!("{}: {}", f.path, f.message);
    }
    let dumps = session.selection(&[]);
    if dumps.is_empty() {
        eprintln!("No report written.");
        return ExitCode::FAILURE;
    }
    if let Err(e) = std::fs::write(&output, report(&dumps)) {
        eprintln!("{output}: {e}");
        return ExitCode::FAILURE;
    }
    println!("Report written to {output}");
    // The report is there, but not every file is in it.
    if failures.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
