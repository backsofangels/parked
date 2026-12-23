# Parked

[![Windows build](https://github.com/backsofangels/parked/actions/workflows/windows.yml/badge.svg?branch=main)](https://github.com/backsofangels/parked/actions/workflows/windows.yml)

Parked reads Java thread dumps and tells you which threads are stuck and who is holding
them back. It is a Windows desktop app written in Rust, made to replace IBM Thread and
Monitor Dump Analyzer for Java (TMDA).

![A dump with two deadlocks, with the wait chain on the left and the selected thread's stack on the right](docs/diagnosis.png)

## Download

Get the latest version from the [releases page](https://github.com/backsofangels/parked/releases/latest):

| File | Use |
| --- | --- |
| `Parked-vX.Y.Z.exe` | The app. Runs without installing. |
| `Parked-vX.Y.Z-setup.exe` | The installer. |
| `dump-report.exe` | Writes a report from the command line. |

The files are not signed, so Windows SmartScreen may warn you the first time. The app needs
WebView2, which comes with Windows 11. The window and the installer still use the name
"Dump Analyzer".

## Take a dump

| JVM | Command |
| --- | --- |
| HotSpot | `jcmd <pid> Thread.print -l` |
| OpenJ9 and IBM Java | `jcmd <pid> Dump.java` |
| Either, on Linux and macOS | `kill -3 <pid>` |

Take three, about ten seconds apart. One dump shows where the threads are, and several show
whether they move.

Then drop the files on the window or press Ctrl+O. Parked opens javacores, HotSpot dumps, and
application logs with dumps in the middle of other lines. A file can hold more than one dump.

## What it shows

| Tab | Content |
| --- | --- |
| Diagnosis | Deadlocks, threads that hold others back, and the most common methods. |
| Threads | Every thread with its stack, its locks, and the original text of the dump. |
| Monitors | Who holds each lock, and the tree of threads waiting behind it. |
| Compare | The same thread or lock across dumps, with the threads that look hung. |
| Memory | Heap, native memory, and recent garbage collections. |
| JVM | Version, command line, and arguments. |

The strip at the top counts threads by severity. Click a band to tear it off and see only
those threads.

![The strip with the Blocked band torn off, and the list below showing four blocked threads](docs/threads.png)

Compare marks the threads that stay in the same place from one dump to the next.

![Two dumps side by side, with 13 threads that have not moved](docs/compare.png)

Everything happens on your computer, and the app makes no network requests. Be careful when
you share a javacore, because it contains the environment variables of the process, and
those may hold passwords.

## Reports

**Export report** saves the analysis as one HTML file that opens in any browser. It covers
the dumps ticked in Compare.

To do the same from a script:

```
dump-report javacore1.txt javacore2.txt report.html
```

| Exit code | Meaning |
| --- | --- |
| 0 | Every file is in the report. |
| 1 | A file could not be read, or the report could not be written. |
| 2 | The arguments are wrong. |

## Known limits

- HotSpot prints the owners of `java.util.concurrent` locks only with `-l`. Without it,
  Parked shows the owner as unknown.
- Most of Memory and JVM needs a javacore, because HotSpot dumps do not have that data.
- Garbage collection rates come from the history inside a javacore. Parked does not read
  verbose GC logs.
- The tests use real dumps from Semeru 8 and HotSpot 21. Javacores from IBM Java 5 and 6
  have a slightly different format that I have not been able to check on real files.
- Only Windows is built and tested.

## Build from source

You need Rust and the Visual Studio C++ build tools.

```
cargo run --release -p dump-analyzer -- javacore1.txt javacore2.txt
cargo test --workspace
```

`cargo build --release` puts both programs in `target/release`. For the installer, run
`cargo install tauri-cli`, then `cargo tauri build` in `crates/app`.

| Path | Content |
| --- | --- |
| `crates/core` | Parsers, analysis, comparison, and the HTML report. |
| `crates/app` | The [Tauri](https://tauri.app) window and its commands. |
| `crates/cli` | `dump-report`. |
| `ui` | The interface, in plain HTML, CSS, and JavaScript with no build step. |

To work on the interface in a browser, with the real parser behind it:

```
cargo run -p dump-core --example serve -- crates/core/tests/fixtures/openj9-1.txt
```

Features branch from `develop`, and `main` holds the releases. Pushing a tag such as `v1.2.3`
to GitHub builds the programs and publishes them as a release.

The interface uses the Atkinson Hyperlegible fonts, under the SIL Open Font License (see
`ui/fonts`).
