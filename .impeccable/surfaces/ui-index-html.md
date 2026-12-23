---
version: 1
slug: "ui-index-html"
primary_target: "ui/index.html"
related_targets: []
---

# Main window

Mode: Operate. Audience: engineers diagnosing a Java application, during an incident or calmly afterwards.
Job: see what is wrong as soon as a dump opens, then verify it down to the stack frame.
Content: real dump data only. Constraints: untrusted text, thousands of threads, keyboard use, English interface.

## Direction contract

THESIS: Every thread arrives already sorted by severity, the way casualties carry a triage tag. It refuses the usual tree of files on the left and wall of text on the right.

OWN-WORLD: White tag card, deep ambulance-blue shell (#14305c), and four solid tear bands: black deadlocked, red blocked, yellow waiting, green runnable. Those four colours mean severity and nothing else, so buttons and selection use blue. Printed labels in ink, dump values in pen blue. Atkinson Hyperlegible Next and Mono, because thread names and addresses depend on telling l, I, 1, O and 0 apart. Dense rows, tabular figures, perforated edges between bands.

STORY: The user reads the diagnosis in one sentence, follows who waits for whom, opens a thread, reads its stack, and compares it with the other dumps.

FIRST VIEWPORT: Blue rail, 248px, on the left with the open dumps in time order, each with a small severity strip. Tabs across the top: Diagnosis, Threads, Monitors, Compare, Memory, JVM. Under them the triage strip, full width, 92px high (80px bands plus 12px of tear travel), each band as wide as its share of threads, with large counts. Below: on the left the diagnosis headline with its wait chain and the stuck threads; on the right, 470px, the selected thread with its stack. The primary action, Open dumps, sits at the top of the rail.

SIGNATURE INTERACTION: Tear to filter. Clicking a band drops it from the strip along its perforation and the list below shows only those threads; clicking again puts it back. Motion grammar: 180 ms ease-out, only for state changes, none under reduced motion.

FORM: Cartellino da triage (triage tag), position 3 on the ordered list, seed:a0ed7c8752dfeb0c. The user chose the sketch at .impeccable/mocks/decision/assigned.html. One deliberate change from the sketch: the Open dumps button is white instead of yellow, because yellow means waiting.

FINISH: unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance

## Memorable moment

Tearing the red band off the strip.
