# Dump Analyzer

A Java thread dump analyzer written in Rust: a modern replacement for IBM Thread
and Monitor Dump Analyzer for Java (TMDA).

It opens IBM and OpenJ9 javacores, HotSpot dumps (`jstack`, `jcmd Thread.print`,
`kill -3`), and logs that contain dumps. For each dump it shows:

- **Diagnosis:** deadlocks, threads that hold others back, and where threads are.
- **Threads:** every thread with its stack, its locks, and the original text.
- **Monitors:** who holds each lock and the tree of threads behind it.
- **Compare:** the same thread or lock across several dumps, with hang suspects.
- **Memory and JVM:** heap, native memory, recent garbage collections, version,
  and arguments. Most of this exists only in javacores.

Dumps never leave your computer. The program makes no network requests.

## Run

You need Rust and, on Windows, the Visual Studio C++ build tools and WebView2,
which Windows 11 includes.

```
cargo run --release -p dump-analyzer -- javacore1.txt javacore2.txt
```

The file names are optional: you can also press Ctrl+O or drop files on the window.
Open two or three dumps of the same JVM, taken about ten seconds apart, to find
threads that never move.

To build the programs, run `cargo build --release`. They are in `target/release`.
To build a Windows installer, install the Tauri command line with
`cargo install tauri-cli`, then run `cargo tauri build` in `crates/app`.

GitHub Actions builds the same programs and the installer on every push to `main` and
`develop`, and for every tag such as `v1.2.3`. A tag also creates a GitHub release with
`Parked-v1.2.3.exe` and `Parked-v1.2.3-setup.exe`, which have that version inside.
Other builds are called `Parked-dev-` and the commit; download them from the page of
the run. The files are not signed, so Windows SmartScreen may warn about them.

## Report without a window

```
dump-report javacore1.txt javacore2.txt report.html
```

This writes one HTML file that needs no other files. **Export report** in the
application writes the same report for the dumps ticked in Compare. The command
exits with 0 when every file is in the report, 1 when a file could not be read or
the report could not be written, and 2 when the arguments are wrong.

## Limits

- Lock owners for `java.util.concurrent` appear in HotSpot dumps only when they are
  taken with `jstack -l` or `jcmd <pid> Thread.print -l`.
- Garbage collection rates come from the history inside a javacore. Verbose GC logs
  are not read.

## Development

| Path | Content |
| --- | --- |
| `crates/core` | Parsers, analysis, comparison, report. No interface code. |
| `crates/app` | Tauri window and its commands. |
| `crates/cli` | `dump-report`. |
| `ui` | Interface: plain HTML, CSS, and JavaScript, without a build step. |

`cargo test` runs the tests. To work on the interface in a browser, with the real
parser behind it:

```
cargo run -p dump-core --example serve -- crates/core/tests/fixtures/openj9-1.txt
```

Work follows gitflow: features branch from `develop`, and `main` holds releases.
The interface uses the Atkinson Hyperlegible fonts, under the SIL Open Font License
(see `ui/fonts`).
