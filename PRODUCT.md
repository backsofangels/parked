# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Stack
Tauri 2 desktop app (chosen by the user). Rust backend; static HTML/CSS/JS frontend with no framework and no npm build. Ships for Windows (WebView2), macOS, and Linux (WebKitGTK); only Windows has been run by hand.

## Users
Engineers who diagnose Java applications from thread dumps. Two confirmed situations carry equal weight:
- a production incident: a JVM is hung or slow and they need to know within seconds who blocks whom;
- cold analysis: they study a series of dumps calmly, comparing threads over time, filtering, and reading stacks.

## Product Purpose
Read Java thread dumps, say what is wrong, and let the user verify it down to the stack frame. It replaces IBM Thread and Monitor Dump Analyzer for Java (TMDA): same jobs, new interface. Success: the diagnosis is visible as soon as a file opens, and every supporting detail is one click away.

## Positioning
Reads both IBM/OpenJ9 javacores and HotSpot thread dumps, compares threads and monitors across several dumps, and works fully offline on local files.

## Operating Context
Users open one or more files from disk: `javacore.*.txt`, `jstack`/`jcmd Thread.print` output, or application logs (stdout) that contain dumps mixed with other lines. One file may hold several dumps. A series is typically a few dumps taken seconds or minutes apart. Dumps may contain thousands of threads.

## Capabilities and Constraints
Parity with TMDA:
- dump summary: cause, JVM version, command line and user arguments, heap use, warnings;
- thread status analysis and thread method (top frame) analysis;
- thread detail with full stack, state, and locks;
- monitor detail: owners, waiters, and the tree of blocked threads;
- deadlock detection;
- compare threads across dumps, with hang suspects;
- compare monitors across dumps;
- native memory analysis (javacore `NATIVEMEMINFO` and memory segments);
- garbage collections and allocation failures per minute, derived from the GC history inside javacores;
- headless HTML report from the command line.

Constraints:
- Terminology follows the JVM: thread, monitor, owner, blocked, waiting, parked, runnable.
- Dump content is untrusted text and never rendered as markup.
- HotSpot dumps show `java.util.concurrent` lock owners only when taken with `-l`; the product says the owner is unknown rather than guessing.
- Standalone GC logs are out of scope: TMDA does not read them.

## Brand Commitments
- Name: Parked.
- Interface language: English.
- The interface must not resemble TMDA; the user finds its UI dated and tedious to use.

## Evidence on Hand
Real thread dumps generated for testing, under `crates/core/tests/fixtures/`. No customers, benchmarks, or testimonials exist; none may be invented.

## Product Principles
- Diagnosis first, evidence one click away.
- Never guess: unknown owners and missing sections are stated as unknown.
- The dump is the source of truth; the original text stays reachable.
- Fast with thousands of threads.
