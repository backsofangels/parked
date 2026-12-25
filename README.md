<div align="center">

<img src="docs/header.png" alt="Parked: thread dumps sorted like triage tags, with two tags knotted in a deadlock" width="100%">

### Find the stuck threads, and who is holding them back.

A desktop thread dump analyzer for the JVM, written in Rust. An open-source alternative to IBM's TMDA.

[![CI](https://github.com/backsofangels/parked/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/backsofangels/parked/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/backsofangels/parked?color=1b4591)](https://github.com/backsofangels/parked/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/backsofangels/parked/total?color=1a7a42)](https://github.com/backsofangels/parked/releases)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)

![Rust](https://img.shields.io/badge/Rust-2024-000000?logo=rust&logoColor=white)
![Tauri](https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&logoColor=white)
![Windows](https://img.shields.io/badge/Windows-0078D4)
![macOS](https://img.shields.io/badge/macOS-000000?logo=apple&logoColor=white)
![Linux](https://img.shields.io/badge/Linux-FCC624?logo=linux&logoColor=black)

[Download](#-download) · [Take a dump](#-take-a-dump) · [Features](#-what-it-shows) · [Reports](#-reports) · [Build](#-build-from-source)

</div>

---

Parked reads Java thread dumps and tells you which threads are stuck and who is holding
them back. It is a desktop app for Windows, macOS, and Linux, an open-source alternative to IBM Thread
and Monitor Dump Analyzer for Java (TMDA).

## ✨ Highlights

| | |
| --- | --- |
| 🔒 **Deadlocks and lock chains** | Who holds each lock, and every thread waiting behind it. |
| 🚦 **Triage by severity** | Deadlocked, blocked, waiting, runnable. Click a band to filter. |
| 🔁 **Compare dumps** | Spot the threads that have not moved. |
| 🧵 **Pools and requests** | Busy and idle threads, with WebSphere and Liberty support. |
| 📄 **HTML reports** | One file, with passwords and tokens masked. Also from the command line. |
| 🏠 **Stays on your machine** | No network requests. |

![A deadlock between two threads, with the threads held back below it and the selected thread's stack on the right](docs/diagnosis.png)

## 📦 Download

Get the latest version from the [releases page](https://github.com/backsofangels/parked/releases/latest):

| System | File | Use |
| --- | --- | --- |
| Windows | `Parked-vX.Y.Z.exe` | The app. Runs without installing. |
| Windows | `Parked-cli-vX.Y.Z.exe` | Writes a report from the command line. |
| macOS | `Parked-vX.Y.Z.dmg` | The app, for Apple Silicon and Intel. |
| macOS | `Parked-cli-vX.Y.Z-macos` | Writes a report from the command line. |
| Linux x86-64 | `Parked-vX.Y.Z.AppImage` | The app. Runs without installing. |
| Linux x86-64 | `Parked-cli-vX.Y.Z-linux` | Writes a report from the command line. |

The Linux files are built on Ubuntu 22.04, so they need glibc 2.35 or later.

<details>
<summary><b>First run on Windows, macOS, and Linux</b> (the files are not signed)</summary>

**Windows.** The files are not signed, so SmartScreen may warn you the first time. The app
needs WebView2, which comes with Windows 11.

**macOS.** The app is not signed with an Apple certificate or notarized, so macOS blocks it
the first time. Drag Parked to Applications and open it. Then go to System Settings, Privacy
& Security, and click **Open Anyway**. Or remove the download mark in a terminal:

```
xattr -dr com.apple.quarantine /Applications/Parked.app
```

For the command line program:

```
chmod +x Parked-cli-vX.Y.Z-macos
xattr -d com.apple.quarantine Parked-cli-vX.Y.Z-macos
```

**Linux.** A download loses the permission to run, so give it back:

```
chmod +x Parked-vX.Y.Z.AppImage Parked-cli-vX.Y.Z-linux
```

</details>

## 📸 Take a dump

| JVM | Command |
| --- | --- |
| HotSpot | `jcmd <pid> Thread.print -l` |
| OpenJ9 and IBM Java | `jcmd <pid> Dump.java` |
| Either, on Linux and macOS | `kill -3 <pid>` |
| HotSpot, including virtual threads | `jcmd <pid> Thread.dump_to_file <file>`, or `jcmd <pid> Thread.dump_to_file -format=json <file>` for JSON |

Take three, about ten seconds apart. One dump shows where the threads are, and several show
whether they move.

Then drop the files on the window or press Ctrl+O (Cmd+O on macOS). Parked opens javacores, HotSpot dumps, and
application logs with dumps in the middle of other lines. A file can hold more than one dump.
Gzip (`.gz`) and zip files are opened directly. The limits are listed under Known limits.

## 🔍 What it shows

| Tab | Content |
| --- | --- |
| Diagnosis | Deadlocks, threads that hold others back, what to do about them, and the most common methods. |
| Threads | Every thread with its stack, its locks, and the original text of the dump. Threads that only wait for work are labelled IDLE, LISTEN, or KEEP-ALIVE. A List and Flame switch shows the stacks as a flame graph, following the current filter and search. |
| Monitors | Who holds each lock, and the tree of threads waiting behind it. Each thread in the tree shows how many wait for it, directly and in total. |
| Pools | Thread pools with their idle, blocked, busy and other threads, and the requests in progress grouped by the class that handles them. Shown only when the dump has either. |
| Compare | The same thread or lock across dumps, with the threads that look hung. |
| Dumps | One row per dump: runnable and total threads, heap, collections and lock contention. |
| States | How many threads are in each state, with shares and the words the dump uses. |
| CPU | The threads with the most CPU time since they started. |
| Memory | Maximum and initial heap when set (`-Xmx`, `-Xms`), heap use, native memory, and recent garbage collections. After a Java heap `OutOfMemoryError`, the finding also gives the last failed allocation when an OpenJ9 javacore records one. |
| JVM | Version, command line, and arguments. |

The strip at the top counts threads by severity. Click a band to tear it off and see only
those threads.

![The strip with the Blocked band torn off, and the list below showing nine blocked threads](docs/threads.png)

Compare marks the threads that stay in the same place from one dump to the next. It also
works with one dump ticked. The time covered and the hang suspect filter are then left out.

Compare also has a sortable CPU used column, with the CPU time between the first and last
compared dump, for example `1.2 s, 12% of a core`. The share appears only when the time
covered is above zero. The column is hidden with one dump, or when no thread has CPU data.
A thread whose CPU time goes down between dumps has no value.

![Three dumps side by side, with 19 threads that look hung](docs/compare.png)

Diagnosis names the current thread, the one that wrote the dump or crashed, and the inspector
marks it. The JVM section lists the user limits (`ulimit`), the environment variables and the
number of loaded classes, when the javacore has them. The app shows the variables as written,
passwords included.

Diagnosis also lists your stack patterns, with the number of threads that match each. The
Threads tab gets a Pattern column when a pattern matches.

For WebSphere Application Server, traditional and Liberty, Parked groups pool threads by name
(`WebContainer : 3`, `Default Executor-thread-3`; any `name-thread-N` works too). A dump does
not show a pool's maximum size, so Diagnosis only says when a request pool of four or more
threads has no idle one. It also reports threads that wait in `FreePool` for a pooled
connection. **Add WebSphere patterns** in Options adds three stack patterns.

![The Pools tab, with three thread pools and the requests in progress grouped by class](docs/pools.png)

Everything happens on your computer, and the app makes no network requests. Be careful when
you share a javacore, because it contains the environment variables of the process, and
those may hold passwords.

## ⚙️ Options

**Options** sets the theme, the severity colours, the default folder for Open dumps, and your
stack patterns. The theme is System (the default), Light, or Dark. System follows the operating
system. Parked saves the options to `settings.json` in the app's configuration folder:

| System | Folder |
| --- | --- |
| Windows | `%APPDATA%\io.github.backsofangels.parked` |
| macOS | `~/Library/Application Support/io.github.backsofangels.parked` |
| Linux | `~/.config/io.github.backsofangels.parked` |

A pattern has a name, an optional description, and one or more frames, one per line. A
frame can be copied from a dump, with or without the `at`. Matching is case-sensitive plain
text. Each line must appear in a Java frame of the thread, in the order written, and other
frames may come between them.

If `settings.json` cannot be read, Parked uses the defaults and renames the file to
`settings.json.bad`. The app tells you when this happens.

## 📄 Reports

**Export report** saves the analysis as one HTML file that opens in any browser. It covers
the dumps ticked in Compare. The report includes the user limits and the current thread. It
keeps the default colours and does not show patterns.

Passwords and tokens in the JVM arguments, command line and environment variables are written
as `****`, matched by name and URL shape. A short password can stay visible where it is glued to a path or other
text. Check the file before you forward it.

**Export report** also has CSV and JSON buttons, for the dumps ticked in Compare. The CSV file
has one row per thread and dump, with the thread and lock names. The JSON file has the dumps,
their threads with severity, deadlocks, monitors, and findings. The JSON file leaves out the
JVM arguments, environment variables, system information, and file path. The CSV and JSON files
contain thread names and lock names without masking. Check them before you forward them.

The command line writes only the HTML report. To do the same from a script:

```
parked-cli javacore1.txt javacore2.txt report.html
```

| Exit code | Meaning |
| --- | --- |
| 0 | Every file is in the report. |
| 1 | A file could not be read, or the report could not be written. |
| 2 | The arguments are wrong. |

## 🚧 Known limits

- HotSpot prints the owners of `java.util.concurrent` locks only with `-l`. Without it,
  Parked shows the owner as unknown.
- Most of Memory and JVM needs a javacore, because HotSpot dumps do not have that data.
- Garbage collection rates come from the history inside a javacore. Parked does not read
  verbose GC logs.
- `Thread.dump_to_file` prints no thread states and no locks before JDK 25. Park owners are
  printed only from JDK 26. On JDK 25, the threads queued on `java.util.concurrent` locks are
  not counted as blocked.
- JDK 25 and later are tested only with synthetic files that follow the JDK source, not with
  real output. The JDK 21 files are real.
- A `Thread.dump_to_file` does not capture the threads at one instant. Take a second dump before
  you trust a deadlock.
- Compare does not match threads across formats. The time between dumps is left out when a
  `Thread.dump_to_file` is mixed with other formats, because it uses UTC and the others use
  local time.
- Gzip and zip files are read in memory, and nothing is written to disk. Limits: 512 MiB per
  entry, 1 GiB per archive, and 2000 entries. Nested, encrypted, and zip64 archives are refused.
- The tests use real dumps from Semeru 8 and HotSpot 21. Javacores from IBM Java 5 and 6
  have a slightly different format that I have not been able to check on real files.
- The macOS and Linux files are built and tested by CI only. Nobody has run them by hand.

## 🛠️ Build from source

You need Rust and, depending on the system:

- Windows: the Visual Studio C++ build tools.
- macOS: the Xcode command line tools (`xcode-select --install`).
- Linux: the [Tauri system packages](https://tauri.app/start/prerequisites/#linux).

```
cargo run --release -p parked -- javacore1.txt javacore2.txt
cargo test --workspace
```

`cargo build --release` puts both programs in `target/release`. For the macOS or Linux
package, run `cargo install tauri-cli`, then `cargo tauri build` in `crates/app` with
`--bundles dmg` or `--bundles appimage`.

| Path | Content |
| --- | --- |
| `crates/core` | Parsers, analysis, comparison, and the HTML report. |
| `crates/app` | The [Tauri](https://tauri.app) window and its commands. |
| `crates/cli` | `parked-cli`. |
| `ui` | The interface, in plain HTML, CSS, and JavaScript with no build step. |

To work on the interface in a browser, with the real parser behind it:

```
cargo run -p dump-core --example serve -- crates/core/tests/fixtures/openj9-1.txt
```

Features branch from `develop`, and `main` holds the releases. Pushing a tag such as `v1.2.3`
to GitHub builds the programs and publishes them as a release.

The interface uses the Atkinson Hyperlegible fonts, under the SIL Open Font License (see
`ui/fonts`).

## ⚖️ License

Apache License 2.0, see [LICENSE](LICENSE). The fonts keep their own license.

Parked is not affiliated with or endorsed by IBM. IBM and WebSphere are trademarks of
International Business Machines Corporation.
