// Figures: the list of dumps, thread states, and CPU time.
import { choose, clock, counts, manyDays, pick, show, state, tag } from "./app.js";
import { SEVERITIES, bytes, cut, duration, h, plural } from "./dom.js";
import { heading, meter, noParkOwners, perMinute, percent } from "./views.js";

const missing = () => h("span.none", null, "Not given");
const th = (label, numeric) => h(numeric ? "th.numeric" : "th", { scope: "col" }, label);
const head = (...cells) => h("thead", null, h("tr", null, cells));

// Dumps

export function dumpList() {
  const days = manyDays();
  const rows = state.dumps.map((d) => {
    const contended = d.analysis.monitors.filter((m) => m.blocked.length);
    const gc = d.analysis.gc;
    const rate = (n) => (perMinute(gc, n) === null ? null : `${perMinute(gc, n)} per minute`);
    const open = () => {
      choose(d.id);
      show("diagnosis");
    };
    const heap = () => {
      if (!d.heap) return missing();
      const used = h("span.value", null, bytes(d.heap.used));
      // The same limit as the heap finding in analysis.rs.
      const soft = d.soft_max_heap != null && (d.max_heap == null || d.soft_max_heap < d.max_heap);
      const limit = soft ? d.soft_max_heap : d.max_heap;
      return limit
        ? [used, h("small", null, `${percent(d.heap.used, limit)} of ${bytes(limit)}${soft ? " soft maximum" : ""}`), meter(Math.min(d.heap.used, limit), limit)]
        : [used, h("small", null, "Maximum not given")];
    };
    // dump_to_file has no -l to add.
    const withoutL = !d.shows_synchronizers && d.format !== "dumptofile";
    return h(
      "tr",
      { "data-row": true, class: d.id === state.current && "current", onclick: open },
      h(
        "td",
        null,
        h("button.thread", { "data-key": `open-${d.id}`, "aria-label": `${days && d.time ? `${d.time.slice(0, 10)} ` : ""}${clock(d)}, ${d.label}`, "aria-current": d.id === state.current && "true", title: d.path }, clock(d)),
        h("small", null, days && d.time ? `${d.time.slice(0, 10)}, ${d.label}` : d.label),
      ),
      h("td.numeric", null, d.shows_states ? h("span.value", null, `${counts(d).runnable.toLocaleString("en")}/${d.threads.length.toLocaleString("en")}`) : [missing(), h("small", null, plural(d.threads.length, "thread"))]),
      h("td", null, heap()),
      h("td.numeric", null, gc ? [h("span.value", null, gc.collections.toLocaleString("en")), h("small", null, rate(gc.collections)), gc.seconds >= 1 && h("small", null, `in ${duration(gc.seconds * 1000)}`)] : missing()),
      h("td.numeric", null, gc ? [h("span.value", null, gc.allocation_failures.toLocaleString("en")), h("small", null, rate(gc.allocation_failures))] : missing()),
      // Without -l HotSpot does not name lock owners, so these two can be too low.
      h("td.numeric", null, d.shows_locks ? [h("span.value", null, new Set(contended.flatMap((m) => m.blocked)).size.toLocaleString("en")), withoutL && h("small", null, "without -l"), noParkOwners(d) && h("small", null, "j.u.c. owners not given")] : missing()),
      h("td.numeric", null, d.shows_locks ? h("span.value", null, contended.length.toLocaleString("en")) : missing()),
    );
  });
  return h(
    "div.page.wide",
    null,
    heading("Dumps side by side"),
    h(
      "p",
      null,
      "Runnable counts the Runnable severity, as on the severity strip. Blocked on a lock counts threads queued on a lock the dump names, as in Monitors, so it can differ from the strip. Collections and allocation failures come from the recent history each dump keeps, so the time they cover differs.",
      state.dumps.some((d) => !d.shows_synchronizers && d.format !== "dumptofile") && " A dump taken without jstack -l does not name some lock owners, so its lock figures can be too low.",
      state.dumps.some(noParkOwners) && " A dump_to_file that names no j.u.c. owners does not count the threads queued on those locks as blocked.",
    ),
    h(
      "table.plain.figures.dumps",
      null,
      head(th("Dump"), th("Runnable / threads", true), th("Heap used"), th("GC collections", true), th("Allocation failures", true), th("Blocked on a lock", true), th("Contended locks", true)),
      h("tbody", null, rows),
    ),
  );
}

// States

/** The states of the backend, in the order shown. */
const STATES = [
  ["runnable", "Runnable"],
  ["blocked", "Blocked"],
  ["waiting", "Waiting"],
  ["parked", "Parked"],
  ["sleeping", "Sleeping"],
  ["suspended", "Suspended"],
  ["terminated", "Terminated"],
  ["unknown", "Unknown"],
];

export function states(d) {
  const groups = STATES.map(([key, label]) => ({ label, threads: d.threads.flatMap((t, i) => (t.state === key ? [i] : [])) })).filter((g) => g.threads.length);
  const most = Math.max(...groups.map((g) => g.threads.length));
  const rows = groups.map((g) => {
    const n = counts({ threads: g.threads.map((i) => d.threads[i]) });
    const written = new Map();
    for (const i of g.threads) written.set(d.threads[i].raw_state, (written.get(d.threads[i].raw_state) ?? 0) + 1);
    const present = SEVERITIES.filter(([s]) => n[s]);
    return h(
      "tr",
      { "data-row": true, onclick: () => show("threads", { only: { label: `State: ${g.label}`, threads: new Set(g.threads) }, torn: [] }) },
      h("td", null, h("button.thread", { "data-key": `state-${g.label}` }, g.label)),
      h("td.numeric.value", null, g.threads.length.toLocaleString("en")),
      h("td.numeric.value", null, (g.threads.length / d.threads.length).toLocaleString("en", { style: "percent", maximumFractionDigits: 1 })),
      h(
        "td",
        null,
        h("span.bars", { "aria-hidden": "true", vars: { width: `${(g.threads.length / most) * 100}%` } }, present.map(([s, label]) => h(`i.${s}`, { title: `${label}: ${n[s]}`, vars: { "flex-grow": n[s] } }))),
        h("span.split", null, present.map(([s, label]) => h("span", null, h(`i.${s}`, { "aria-hidden": "true" }), `${label} ${n[s].toLocaleString("en")}`))),
      ),
      h("td", null, h("ul", null, [...written].sort((a, b) => b[1] - a[1]).map(([raw, count]) => h("li", null, h("span.value", null, raw || "not given"), ` ${count.toLocaleString("en")}`)))),
    );
  });
  return h(
    "div.page.wide",
    null,
    heading("Thread states"),
    h("p", null, "State is Parked's grouping of what the dump says; the last column shows the dump's own words. A javacore writes CW for a sleeping thread too, so Parked counts it as Sleeping when its top Java frame is in Thread.sleep. Severity is what Parked concludes from the state, the stack, and the locks, so the two can differ. A thread that needs a lock another thread holds is Blocked, even if its state is Parked or Waiting. A thread with no Java stack counts as No Java stack, whatever its state. Threads in a deadlock are Deadlocked. Unknown means the dump gives no state and the stack proves no wait: the thread may be running or blocked."),
    h(
      "table.plain.figures.states",
      null,
      head(th("State"), th("Threads", true), th(`Share of ${d.threads.length.toLocaleString("en")}`, true), th("By severity"), th("Written in the dump as")),
      h("tbody", null, rows),
    ),
  );
}

// CPU time

const TOP = 15;

export function cpu(d) {
  const timed = d.threads.flatMap((t, index) => (t.cpu_ms === null ? [] : [{ ...t, index }])).sort((a, b) => b.cpu_ms - a.cpu_ms);
  if (!timed.length) {
    return h("div.page", null, h("section.finding", null, h("h2", null, "This dump has no CPU times"), h("p", null, "IBM and OpenJ9 javacores record the CPU time of each thread. HotSpot dumps from jstack or jcmd Thread.print include it from JDK 11." + (d.format === "dumptofile" ? " Thread.dump_to_file does not." : ""))));
  }
  const top = timed.slice(0, TOP);
  const rest = timed.slice(TOP);
  const sum = (list) => list.reduce((total, t) => total + t.cpu_ms, 0);
  const without = d.threads.length - timed.length;
  const time = (ms) => h("td.numeric.value", null, duration(ms));
  const total = (label, ms) => h("tr", null, h("td", { colspan: 3 }, label), time(ms));
  const rows = top.map((t) =>
    h(
      "tr",
      { "data-row": true, "data-thread": t.index, "aria-current": state.picked?.dump === d.id && state.picked.index === t.index && "true", onclick: () => pick(d.id, t.index) },
      h("td", null, h("button.thread", { "data-key": `cpu-${t.index}`, title: t.name }, cut(t.name))),
      h("td", null, tag(t.severity)),
      h("td", null, meter(t.cpu_ms, top[0].cpu_ms)),
      time(t.cpu_ms),
    ),
  );
  return h(
    "div.page",
    null,
    heading("CPU time by thread"),
    h("p", null, "The total each thread has used since it started. It is not current usage: an old thread can lead this list and be idle now."),
    without > 0 && h("p", null, `${plural(without, "thread")} without a CPU time in this dump ${without === 1 ? "is" : "are"} not counted.`),
    h(
      "table.plain.figures.cpu",
      null,
      h("colgroup", null, ["36%", "128px", "auto", "112px"].map((width) => h("col", { vars: { width } }))),
      head(th("Thread"), th("Severity"), th(rest.length ? `Top ${TOP}` : "Compared with the highest"), th("CPU time", true)),
      h("tbody", null, rows),
      h("tfoot", null, rest.length > 0 && total(`All other threads (${rest.length.toLocaleString("en")})`, sum(rest)), total(`Total of ${plural(timed.length, "thread")}`, sum(timed))),
    ),
  );
}
