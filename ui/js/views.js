import { clock, compared, counts, dump, pick, renderInspector, search, show, state, tag, threadButton, update, visible } from "./app.js";
import { SEVERITIES, bytes, cut, duration, fill, frame, h, icon, plural, shortClass, shortMethod } from "./dom.js";
import { table } from "./table.js";
import { flame } from "./flame.js";
import { cpu, dumpList, states } from "./figures.js";

export const heading = (text, ...rest) => h("div.heading", null, h("h2", null, text), rest);
const rank = Object.fromEntries(SEVERITIES.map(([s], i) => [s, i]));
const isPicked = (t) => state.picked?.dump === state.current && state.picked.index === t.index;

export function welcome(busy) {
  const legend = [
    ["deadlocked", "Waits in a circle. Only a restart ends it."],
    ["blocked", "Needs a lock that another thread holds."],
    ["waiting", "Waits for work, a signal, or a timer."],
    ["runnable", "Runs code or is ready to run."],
  ];
  return h(
    "div.welcome",
    null,
    h("h2", null, busy ? "Reading dumps…" : "Open a Java thread dump"),
    h("p", null, "Drop files anywhere in this window, or press Ctrl+O. IBM and OpenJ9 javacores, HotSpot dumps, and logs that contain dumps all work. Open several dumps of the same JVM to see which threads never move."),
    h("dl.legend", null, legend.map(([s, text]) => h("div", null, h(`dt.${s}`, null, SEVERITIES[rank[s]][1]), h("dd", null, text)))),
    h("h3", null, "How to take a dump"),
    h(
      "dl.howto",
      null,
      [
        ["HotSpot, any system", "jcmd <pid> Thread.print -l"],
        ["OpenJ9 and IBM Java", "jcmd <pid> Dump.java"],
        ["Linux and macOS", "kill -3 <pid>"],
      ].map(([k, v]) => h("div", null, h("dt", null, k), h("dd", null, h("code", null, v)))),
    ),
    h("p", null, "Take three dumps about ten seconds apart: one dump shows where threads are, several show whether they move."),
  );
}

// Diagnosis

function cycle(d, threads) {
  // Each thread waits for the next one and holds the lock the previous one needs.
  return h(
    "ol.chain",
    null,
    threads.map((t, i) => {
      const held = d.threads[threads.at(i - 1)].waiting.lock;
      const last = i === threads.length - 1;
      return h(
        "li",
        null,
        h("div.node", null, threadButton(t), h("span.deadlocked", null, `Holds ${shortClass(held.class)} `, h("span.id", null, held.id))),
        h("span.link", null, icon(last ? "back" : "arrow"), last ? `waits for ${d.threads[threads[0]].name}` : "waits for"),
      );
    }),
  );
}

function finding(d, f) {
  const isCycle = f.level === "critical" && d.analysis.deadlocks.some((c) => c.length === f.threads.length && c.every((t, i) => t === f.threads[i]));
  const others = f.threads.filter((t) => t !== f.holder);
  const names = h(
    "p.names",
    null,
    others.slice(0, 8).map((t) => threadButton(t)),
    others.length > 8 && h("button", { onclick: () => show("threads", { only: { label: f.title, threads: new Set(f.threads) }, torn: [] }) }, `Show all ${f.threads.length}`),
  );
  return h(
    `section.finding.${f.level}`,
    null,
    h("h2", null, f.title),
    h("p", null, f.detail),
    h("p.advice", null, h("b", null, "What to do:"), " ", f.advice),
    isCycle && f.threads.length <= 8
      ? cycle(d, f.threads)
      : f.holder !== null
        ? h("dl.facts", null, h("div", null, h("dt", null, "Holds the lock"), h("dd", null, threadButton(f.holder))), h("div", null, h("dt", null, "Blocked"), h("dd", null, names)))
        : f.threads.length > 0 && names,
  );
}

let expanded = null;
function diagnosis(d) {
  const { findings, methods, stacks } = d.analysis;
  const limit = expanded === d ? MAX_GROUPS : 6;
  const stuck = d.threads.map((t, index) => ({ ...t, index })).filter((t) => rank[t.severity] < 2).sort((a, b) => rank[a.severity] - rank[b.severity]);
  return h(
    "div.page",
    null,
    findings.length
      ? findings.slice(0, limit).map((f) => finding(d, f))
      : h("section.finding", null, h("h2", null, "No deadlock and no lock contention"), h("p", null, "No thread waits for a lock that another thread holds. If the application is still slow, look for many threads in the same method, or compare several dumps.")),
    expanded === d
      ? unlisted(findings, "finding")
      : findings.length > limit && h("button", { "data-key": "more", onclick: () => ((expanded = d), update({})) }, `Show ${Math.min(findings.length, MAX_GROUPS) - limit} more findings`),
    (d.cause || d.current_thread !== null) &&
      h(
        "div.cause",
        null,
        d.cause && h("p", null, "Taken because: ", h("span.value", null, d.cause)),
        d.current_thread !== null && h("p", null, "Current thread: ", threadButton(d.current_thread)),
      ),
    stuck.length > 0 && [
      heading("Stuck threads", stuck.length > 12 && h("button", { onclick: () => show("threads", { torn: ["deadlocked", "blocked"], only: null }) }, `Show all ${stuck.length}`)),
      h("table.plain", null, h("tbody", null, stuck.slice(0, 12).map((t) => h("tr", null, h("td", null, tag(t.severity)), h("td", null, threadButton(t.index)), h("td.value", null, shortMethod(t.top)))))),
    ],
    d.patterns.length > 0 && [heading("Your patterns"), patterns(d)],
    heading("Where threads are"),
    groups(d, methods.slice(0, 12), (g) => g.label),
    stacks.length > 0 && [heading("Threads with identical stacks"), groups(d, stacks.slice(0, 8), (g) => g.label.split("\n")[0].split("(")[0], "Same stack: ")],
  );
}

function patterns(d) {
  return h(
    "ul.groups.patterns",
    null,
    d.patterns.map((p, i) =>
      h(
        "li",
        null,
        h(
          "button",
          { "data-key": `pattern-${i}`, onclick: () => show("threads", { only: { label: `Pattern: ${p.name}`, threads: new Set(p.threads), pattern: true }, torn: [] }) },
          h("span", null, p.name),
          h("span", null, p.description),
          h("b", null, p.threads.length.toLocaleString("en")),
        ),
      ),
    ),
  );
}

/** Bars of threads per method, coloured by severity on one shared scale. */
function groups(d, list, name, prefix = "") {
  const most = list[0]?.threads.length ?? 1;
  return h(
    "ul.groups",
    null,
    list.map((g) => {
      const n = counts({ threads: g.threads.map((i) => d.threads[i]) });
      const label = name(g);
      return h(
        "li",
        null,
        h(
          "button",
          { title: label, onclick: () => show("threads", { only: { label: prefix + shortMethod(label), threads: new Set(g.threads) }, torn: [] }) },
          h("span.value", null, shortMethod(label)),
          h("span.bars", { "aria-hidden": "true", vars: { width: `${(g.threads.length / most) * 100}%` } }, SEVERITIES.map(([s]) => n[s] > 0 && h(`i.${s}`, { vars: { "flex-grow": n[s] } }))),
          h("b", null, g.threads.length.toLocaleString("en")),
        ),
      );
    }),
  );
}

// Threads

const waitText = (d, t) => {
  if (!t.waiting) return "";
  const { owner, lock } = t.waiting;
  return owner.kind === "thread" && t.severity !== "waiting" ? d.threads[owner.value].name : shortClass(lock.class);
};

// A new graph loses the zoom, so one is built only when the dump or its threads change.
let graph = {};
function flameOf(d, threads) {
  const key = threads.join();
  if (graph.d !== d || graph.key !== key) graph = { d, key, el: flame(d, threads, showFrame) };
  return graph.el;
}

function threads(d) {
  const holder = h("div.fill");
  VIEWS.threads.refresh = (top) => {
    const now = dump();
    const rows = visible(now);
    count.textContent = (rows.length < now.threads.length ? `${rows.length.toLocaleString("en")} of ` : "") + plural(now.threads.length, "thread");
    // An empty list stays empty: without a list the graph would draw every thread.
    if (state.flame) return fill(holder, flameOf(now, rows.map((t) => t.index)));
    const scroll = top ? 0 : (holder.querySelector(".table")?.scrollTop ?? 0);
    const scrollSide = holder.querySelector(".table")?.scrollLeft ?? 0;
    const matched = [...now.patterns].sort((a, b) => a.name.localeCompare(b.name, "en", { numeric: true }));
    const found = new Map(); // thread index to the patterns it matches, by name
    matched.forEach((p, i) => p.threads.forEach((t) => found.set(t, [...(found.get(t) ?? []), i])));
    const patternText = (t) => (found.get(t.index) ?? []).map((i) => matched[i].name).join(", ");
    // Another dump may have no matches, and so no column to sort by.
    const sort = state.sort && (state.sort.key !== "pattern" || matched.length) ? state.sort : { key: "severity" };
    const el = table({
      label: "Threads",
      rows,
      sort,
      onsort: (sort) => ((state.sort = sort), VIEWS.threads.refresh()),
      onpick: (t) => pick(now.id, t.index),
      isPicked,
      empty: "No thread matches. Clear the search or put the torn bands back.",
      columns: [
        { key: "severity", label: "Severity", width: "116px", cell: (t) => tag(t.severity), value: (t) => rank[t.severity] },
        { key: "name", label: "Thread", width: matched.length ? "24%" : "29%", cell: named, value: (t) => t.name },
        { key: "top", label: "Top frame", cell: (t) => frame(t.top), value: (t) => shortMethod(t.top) },
        matched.length > 0 && { key: "pattern", label: "Pattern", width: "16%", cell: (t) => h("span", { title: patternText(t) }, patternText(t)), value: (t) => found.get(t.index)?.[0] ?? matched.length },
        { key: "wait", label: "Waits for", width: matched.length ? "14%" : "16%", cell: (t) => (t.severity === "waiting" ? waitText(now, t) : cut(waitText(now, t))), value: (t) => waitText(now, t) },
        { key: "cpu", label: "CPU time", width: "86px", numeric: true, cell: (t) => (t.cpu_ms === null ? "" : h("span.value", null, duration(t.cpu_ms))), value: (t) => t.cpu_ms ?? -1 },
      ].filter(Boolean),
    });
    el.classList.toggle("matched", matched.length > 0);
    fill(holder, el);
    el.scrollTop = scroll;
    el.scrollLeft = scrollSide;
  };
  const count = h("span.count", { role: "status" });
  const field = h("input", { type: "search", "data-key": "search", placeholder: "Name, class, method, or lock", "aria-label": "Search threads", value: state.query, oninput: (e) => search(e.target.value) });
  VIEWS.threads.refresh();
  const mode = (label, on) => h("button", { "data-key": `flame-${on}`, "aria-pressed": String(state.flame === on), onclick: () => (update({ flame: on }), renderInspector()) }, label);
  return [
    h(
      "div.toolbar",
      null,
      h("div.switch", { role: "group", "aria-label": "Threads as" }, mode("List", false), mode("Flame", true)),
      h("label.search", null, icon("search"), field),
      state.only && h("button.chip", { "data-key": "only", title: `Remove this filter: ${state.only.label}`, onclick: () => update({ only: null }) }, h("span", null, state.only.label), icon("close")),
      count,
    ),
    holder,
  ];
}

function named(t) {
  const labels = [t.virtual === true && "virtual", t.label].filter(Boolean);
  return labels.length ? h("span.named", null, h("span", null, cut(t.name)), labels.map((l) => h("span.state-label", null, l))) : cut(t.name);
}

/** "Show these threads" of the flame graph. */
function showFrame(threads, method) {
  state.flame = false;
  show("threads", { only: { label: method ? shortMethod(method) : "Flame graph frame", threads: new Set(threads) }, torn: [] });
}

// Monitors

/** A dump_to_file with locks but no park owner (all of JDK 25) shows no j.u.c. contention. */
export const noParkOwners = (d) => d.format === "dumptofile" && d.shows_locks && !d.shows_synchronizers;

function monitors(d) {
  if (!d.shows_locks) return h("div.page", null, h("p.empty", null, "This dump does not record locks."));
  const all = d.analysis.monitors;
  const contended = all.filter((m) => m.blocked.length);
  const list = state.allMonitors ? all : contended;
  // For each thread, the locks it holds that others need.
  const held = new Map();
  for (const m of contended) if (m.owner.kind === "thread") held.set(m.owner.value, [...(held.get(m.owner.value) ?? []), m]);

  const behind = (t) => {
    const { waiters, waiters_total } = d.threads[t];
    return h("span.behind", null, waiters ? `${plural(waiters, "direct waiter")}, ${waiters_total.toLocaleString("en")} in total` : "no waiters");
  };
  // Long chains and wide queues would freeze the page or overflow the stack.
  const MAX_DEPTH = 20;
  const MAX_ROWS = 500;
  const more = (n, what) => h("li.behind", null, `${n.toLocaleString("en")} more ${what}${n === 1 ? "" : "s"} not shown`);
  let left = 0; // rows the current tree may still draw
  const waiters = (list, path) => {
    const items = [];
    for (const t of list) {
      if (left <= 0) break;
      items.push(waiter(t, path));
    }
    if (items.length < list.length) items.push(more(list.length - items.length, "direct waiter"));
    return items;
  };
  const tree = (m) => ((left = MAX_ROWS), waiters(m.blocked, m.owner.kind === "thread" ? [m.owner.value] : []));
  const waiter = (t, path) => {
    left--;
    const loop = path.includes(t);
    const next = loop ? [] : (held.get(t) ?? []).flatMap((m) => m.blocked);
    return h(
      "li",
      null,
      h("div.leaf", null, tag(d.threads[t].severity), threadButton(t), behind(t), loop && h("span.loop", null, icon("back"), "back to the start of the circle")),
      next.length > 0 && h("ul", null, path.length < MAX_DEPTH ? waiters(next, [...path, t]) : more(d.threads[t].waiters_total, "deeper thread")),
    );
  };
  const owner = (m) =>
    m.owner.kind === "thread" ? ["held by ", threadButton(m.owner.value)] : m.owner.kind === "unowned" ? "not held" : m.owner.kind === "missing" ? `held by ${m.owner.value}` : "owner not shown";

  // In a circle `behind` counts the holder too; the header leaves it out, as the holder's node does.
  const behindOthers = (m) => {
    const blocked = new Set(m.blocked);
    const seen = new Set();
    for (let t = m.owner.kind === "thread" ? m.owner.value : null; t !== null && !seen.has(t); ) {
      if (blocked.has(t)) return m.behind - 1;
      seen.add(t);
      const w = d.threads[t].waiting;
      t = w && w.kind !== "notify" && w.owner.kind === "thread" ? w.owner.value : null;
    }
    return m.behind;
  };

  return h(
    "div.page",
    null,
    h(
      "div.toolbar",
      null,
      h("label.check", null, h("input", { type: "checkbox", "data-key": "all-monitors", checked: state.allMonitors, onchange: (e) => update({ allMonitors: e.target.checked }) }), "Include locks that block nobody"),
      h("span.count", null, plural(list.length, "lock")),
    ),
    noParkOwners(d) && h("p", null, "j.u.c. owners not given: threads queued on a java.util.concurrent lock are not counted as blocked here."),
    list.length === 0 && h("p.empty", null, noParkOwners(d) ? "No thread is blocked on a monitor in this dump." : "No thread is blocked on a lock in this dump."),
    list.slice(0, 300).map((m) =>
      h(
        "section.monitor",
        null,
        h("h2", null, shortClass(m.lock.class), " ", h("span.value", null, m.lock.id)),
        h("p", null, owner(m), m.blocked.length > 0 && `. ${plural(m.blocked.length, "thread")} blocked directly, ${behindOthers(m).toLocaleString("en")} in total.`),
        m.blocked.length > 0 && h("ul.tree", null, tree(m)),
        m.waiting.length > 0 && h("details", null, h("summary", null, `${plural(m.waiting.length, "thread")} waiting for a signal`), h("p.names", null, m.waiting.slice(0, 200).map((t) => threadButton(t)))),
      ),
    ),
    list.length > 300 && h("p.empty", null, `The ${list.length - 300} least contended locks are not listed.`),
  );
}

// Pools

const hasPools = (d) => !!d && d.analysis.pools.length + d.analysis.requests.length > 0;

// As in Monitors, a dump with very many rows would freeze the page.
const MAX_GROUPS = 300;
const unlisted = (list, noun) => list.length > MAX_GROUPS && h("p.empty", null, `${(list.length - MAX_GROUPS).toLocaleString("en")} more ${noun}s not shown.`);

function pools(d) {
  const { pools, requests } = d.analysis;
  const filter = (key, label, text, threads) =>
    h("button.thread", { "data-key": key, title: `Show these threads`, onclick: () => show("threads", { only: { label, threads: new Set(threads) }, torn: [] }) }, text);
  const number = (n) => h("td.numeric.value", null, n.toLocaleString("en"));
  // Without states a thread may be blocked or busy: a 0 would claim it is neither.
  const stated = (n) => (d.shows_states ? number(n) : h("td.numeric", null, h("span.none", null, "Not given")));
  const head = (names, numbers) => h("thead", null, h("tr", null, names.map((n) => h("th", { scope: "col" }, n)), numbers.map((n) => h("th.numeric", { scope: "col" }, n))));
  return h(
    "div.page.wide",
    null,
    pools.length > 0 && [
      heading("Thread pools"),
      h("p", null, "Threads whose names differ only in the number at the end. The dump does not show a pool's maximum size. Other: no Java stack, waiting for connections (LISTEN, KEEP-ALIVE), or a state the dump does not give."),
      h("table.plain", null, head(["Pool"], ["Threads", "Idle", "Blocked", "Busy", "Other"]), h("tbody", null, pools.slice(0, MAX_GROUPS).map((p, i) => h("tr", null, h("td", null, filter(`pool-${i}`, `Pool: ${p.name}`, p.name, p.threads)), number(p.total), number(p.idle), stated(p.blocked), stated(p.busy), number(p.other))))),
      unlisted(pools, "pool"),
    ],
    requests.length > 0 && [
      heading("Requests in progress"),
      h("p", null, "Grouped by the class that handles the request, so servlets that share a base class appear together. The frame is the top one outside the Java runtime and the server that most threads of a group share."),
      h(
        "table.plain",
        null,
        head(["Servlet or method", "Top frame outside the container"], ["Threads"]),
        h(
          "tbody",
          null,
          requests.slice(0, MAX_GROUPS).map((r, i) =>
            h(
              "tr",
              null,
              h("td", null, filter(`request-${i}`, `Request: ${(r.is_method ? shortMethod : shortClass)(r.label)}`, r.label, r.threads)),
              h("td.value", null, r.app ? [r.app, r.app_threads < r.threads.length && ` (${r.app_threads} of ${r.threads.length})`] : "None"),
              number(r.threads.length),
            ),
          ),
        ),
      ),
      unlisted(requests, "group"),
    ],
  );
}

// Compare

/** CPU time used between the first and the last dump, and its share of one core. */
function cpuUsed(ms, seconds) {
  if (!(seconds > 0)) return duration(ms);
  const share = ms / (seconds * 10);
  return `${duration(ms)}, ${share > 0 && Math.round(share) === 0 ? "<1" : Math.round(share)}% of a core`;
}

export const perMinute = (gc, n) => (gc && gc.seconds >= 1 ? ((n * 60) / gc.seconds).toLocaleString("en", { maximumFractionDigits: 1 }) : null);

const UNMATCHED = "Threads cannot be matched between these formats. Compare dumps of one format: untick the dumps of the other format in the list on the left.";

function compareView() {
  const dumps = compared();
  const c = state.comparison;
  if (!c || !dumps.length) {
    return h("div.page", null, h("section.finding", null, h("h2", null, "No dump is ticked"), h("p", null, "Tick at least one dump in the list on the left.")));
  }
  const single = dumps.length === 1;
  const suspects = c.threads.filter((r) => r.suspect).length;
  const gcs = perMinute(c.gc, c.gc?.collections);
  const failures = perMinute(c.gc, c.gc?.allocation_failures);
  // Over all rows: "Hang suspects only" hides busy threads whose stack changes.
  const top = single ? null : c.threads.reduce((best, r) => (r.cpu_delta_ms !== null && (!best || r.cpu_delta_ms > best.cpu_delta_ms) ? r : best), null);
  const last = top?.cells.findLastIndex(Boolean);
  const facts = [
    !single && c.seconds !== null && ["Time covered", duration(c.seconds * 1000)],
    !single && !c.mixed_formats && ["Hang suspects", suspects],
    gcs !== null && ["Collections per minute", gcs],
    failures !== null && ["Allocation failures per minute", failures],
  ];
  const busiest = top && h("div", null, h("dt", null, "Most CPU between dumps"), h("dd", null, threadButton(top.cells[last].thread, dumps[last].id), " ", h("span.value", null, duration(top.cpu_delta_ms))));
  const mode = (label, on) => h("button", { "data-key": `mode-${on}`, "aria-pressed": String(state.compareMonitors === on), onclick: () => update({ compareMonitors: on }) }, label);
  const shown = facts.filter(Boolean);
  return [
    (shown.length > 0 || busiest) && h("dl.numbers", null, shown.map(([k, v]) => h("div", null, h("dt", null, k), h("dd.value", null, v))), busiest),
    h(
      "div.toolbar",
      null,
      h("div.switch", { role: "group", "aria-label": "Compare" }, mode("Threads", false), mode("Monitors", true)),
      !state.compareMonitors && !single && h("label.check", null, h("input", { type: "checkbox", "data-key": "suspects", checked: state.suspectsOnly, onchange: (e) => update({ suspectsOnly: e.target.checked }) }), "Hang suspects only"),
    ),
    // With "Hang suspects only", the empty table already says it.
    c.mixed_formats && (state.compareMonitors || !state.suspectsOnly) && h("p.empty", null, UNMATCHED),
    h("div.fill", null, state.compareMonitors ? compareMonitors(c, dumps) : compareThreads(c, dumps)),
  ];
}

const dumpColumn = (cell) => (d, i) => ({ key: `dump-${d.id}`, label: clock(d), width: "214px", cell: (r) => cell(r.cells[i], r, i) });

function compareThreads(c, dumps) {
  const single = dumps.length === 1;
  const rows = !single && state.suspectsOnly ? c.threads.filter((r) => r.suspect) : c.threads.filter((r) => r.cells.some((x) => x && x.severity !== "internal"));
  const cell = (x, r, i) => {
    if (!x) return h("span.void", null, c.mixed_formats ? "" : r.cells.slice(0, i).some(Boolean) ? "ended" : "not started");
    return h("span.cell", { class: x.unchanged && "same", "data-pick": String(i) }, tag(x.severity), x.unchanged ? h("span.value", { title: x.top }, "same stack") : frame(x.top));
  };
  const timed = !single && c.threads.some((r) => r.cpu_delta_ms !== null);
  return table({
    label: "Threads by dump",
    rows,
    sort: timed ? state.compareSort : null,
    onsort: (compareSort) => update({ compareSort }),
    onpick: (r, column) => {
      const i = column ? Number(column) : r.cells.findLastIndex(Boolean);
      pick(dumps[i].id, r.cells[i].thread);
    },
    isPicked: (r) => state.picked && r.cells[dumps.findIndex((d) => d.id === state.picked.dump)]?.thread === state.picked.index,
    empty: single ? "No thread in this dump has a Java stack." : c.mixed_formats ? UNMATCHED : "No thread keeps the same suspicious stack in every dump.",
    columns: [
      { key: "name", label: "Thread", width: "176px", cell: (r) => cut(r.name) },
      timed && { key: "cpu", label: "CPU used", width: "232px", numeric: true, cell: (r) => (r.cpu_delta_ms === null ? "" : h("span.value", null, cpuUsed(r.cpu_delta_ms, c.seconds))), value: (r) => r.cpu_delta_ms ?? -1 },
      ...dumps.map(dumpColumn(cell)),
      !single && { key: "suspect", label: "Why suspect", width: "208px", cell: (r) => r.suspect ?? "" },
    ].filter(Boolean),
  });
}

function compareMonitors(c, dumps) {
  const cell = (x, r, i) => {
    if (!dumps[i].shows_locks) return h("span.behind", null, "Not given");
    if (!x) return h("span.void", null, "not in use");
    return h("span.cell", null, x.blocked ? tag("blocked", `${x.blocked} blocked`) : tag("waiting", `${x.waiting} waiting`), h("span", { title: x.owner }, x.owner ?? "no owner"));
  };
  return table({
    label: "Monitors by dump",
    rows: c.monitors,
    onpick: () => {},
    isPicked: () => false,
    empty: dumps.every((d) => !d.shows_locks)
      ? `${dumps.length === 1 ? "This dump does" : "These dumps do"} not record locks.`
      : dumps.length === 1
        ? "No thread waits on a monitor in this dump."
        : `No thread waits on a monitor in these dumps.${dumps.some((d) => !d.shows_locks) ? " Some do not record locks." : ""}`,
    columns: [
      { key: "class", label: "Lock", width: "190px", cell: (r) => h("span", { title: r.lock.class }, shortClass(r.lock.class)) },
      ...dumps.map(dumpColumn(cell)),
      { key: "id", label: "Address", width: "190px", cell: (r) => h("span.value", null, r.lock.id) },
    ],
  });
}

// Memory

export const meter = (used, total) => h("span.meter", { "aria-hidden": "true" }, total > 0 && used > 0 && h("i", { vars: { width: `${(used / total) * 100}%` } })); // zero draws nothing
export const percent = (used, total) => (total ? `${Math.round((used / total) * 100)}%` : "");

/** Native memory by path, so that the same category lines up between dumps. */
function nativePaths(d) {
  const path = [];
  return new Map(
    d.native_memory.map((n) => {
      path.length = n.depth - 1;
      path.push(n.name);
      return [path.join(" / "), n];
    }),
  );
}

function memory(d) {
  const native = nativePaths(d);
  const position = state.dumps.indexOf(d);
  const previous = state.dumps.slice(0, position).findLast((o) => o.native_memory.length);
  const before = previous && nativePaths(previous);
  const root = d.native_memory[0]?.bytes;
  const gc = d.analysis.gc;
  const usage = [d.heap, ...d.segments].filter(Boolean);
  const sizes = [["Maximum heap (-Xmx)", d.max_heap], ["Initial heap (-Xms)", d.initial_heap]].filter(([, n]) => n != null);
  if (!usage.length && !native.size && !gc && !sizes.length) {
    return h("div.page", null, h("section.finding", null, h("h2", null, "This dump has no memory data"), h("p", null, "IBM and OpenJ9 javacores include native memory, heap, and recent garbage collections. HotSpot dumps include the heap only when taken with kill -3.")));
  }
  const change = (path, n) => {
    const old = before?.get(path);
    if (!old) return "";
    const delta = n.bytes - old.bytes;
    return delta ? `${delta > 0 ? "+" : ""}${bytes(delta)}` : "0";
  };
  const rates = gc && [
    ["Collections", gc.collections, perMinute(gc, gc.collections)],
    ["Allocation failures", gc.allocation_failures, perMinute(gc, gc.allocation_failures)],
  ];
  return h(
    "div.page.wide",
    null,
    sizes.length > 0 && [
      heading("Heap settings"),
      h("dl.numbers", null, sizes.map(([k, n]) => h("div", null, h("dt", null, k), h("dd.value", null, bytes(n))))),
    ],
    usage.length > 0 && [
      heading("Heap and memory segments"),
      h(
        "table.plain",
        null,
        h("thead", null, h("tr", null, h("th", { scope: "col" }, "Area"), h("th", { scope: "col" }, "In use"), h("th.numeric", { scope: "col" }, "Used"), h("th.numeric", { scope: "col" }, "Committed"), h("th.numeric", { scope: "col" }, "Share"))),
        h("tbody", null, usage.map((u) => h("tr", null, h("td", null, u.name), h("td.bar-cell", null, meter(u.used, u.total)), h("td.numeric.value", null, bytes(u.used)), h("td.numeric.value", null, bytes(u.total)), h("td.numeric.value", null, percent(u.used, u.total))))),
      ),
    ],
    gc && [
      heading("Garbage collection"),
      h("p", null, `The JVM keeps only recent events. They cover ${duration(gc.seconds * 1000)}.`),
      h("dl.numbers", null, rates.map(([k, n, rate]) => h("div", null, h("dt", null, k), h("dd.value", null, n, rate !== null && h("small", null, ` ${rate} per minute`))))),
      h("details", null, h("summary", null, `Show ${plural(d.gc_events.length, "event")}`), h("pre", { tabindex: 0 }, d.gc_events.map((e) => `${new Date(e.at).toISOString().slice(11, 23)}  ${e.text}`).join("\n"))),
    ],
    native.size > 0 && [
      heading("Native memory"),
      previous && h("p", null, `Change is measured from the dump of ${clock(previous)}.`),
      h(
        "table.plain",
        null,
        h("thead", null, h("tr", null, h("th", { scope: "col" }, "Category"), h("th", { scope: "col" }, "Share of total"), h("th.numeric", { scope: "col" }, "Size"), previous && h("th.numeric", { scope: "col" }, "Change"), h("th.numeric", { scope: "col" }, "Allocations"))),
        h(
          "tbody",
          null,
          [...native].map(([path, n]) =>
            h("tr", null, h("td", { vars: { "padding-left": `${(n.depth - 1) * 20 + 8}px` } }, n.name), h("td.bar-cell", null, meter(n.bytes, root)), h("td.numeric.value", null, bytes(n.bytes)), previous && h("td.numeric.value", null, change(path, n)), h("td.numeric.value", null, n.allocations.toLocaleString("en"))),
          ),
        ),
      ),
    ],
  );
}

// JVM

function jvm(d) {
  const facts = [["File", d.path], ["Taken", d.time], ["Reason", d.cause], ["JVM", d.jvm], ...d.info].filter(([, v]) => v);
  return h(
    "div.page.wide",
    null,
    heading("About this dump"),
    h("dl.facts", null, facts.map(([k, v]) => h("div", null, h("dt", null, k), h("dd.value", null, v)))),
    d.arguments.length > 0 && [heading("JVM arguments"), h("ul.arguments", null, d.arguments.map((a) => h("li.value", null, a)))],
    d.limits.length > 0 && [
      heading("Resource limits (ulimit)"),
      h("p", null, "Bytes, except NOFILE and NPROC"),
      h(
        "table.plain",
        null,
        h("thead", null, h("tr", null, h("th", { scope: "col" }, "Name"), h("th.numeric", { scope: "col" }, "Soft"), h("th.numeric", { scope: "col" }, "Hard"))),
        h("tbody", null, d.limits.map((l) => h("tr", null, h("td.value", null, l.name), h("td.numeric.value", null, l.soft ?? "Not given"), h("td.numeric.value", null, l.hard ?? "Not given")))),
      ),
    ],
    d.env.length > 0 && [
      heading("Environment variables"),
      h(
        "table.plain",
        null,
        h("thead", null, h("tr", null, h("th", { scope: "col", vars: { width: "30%" } }, "Name"), h("th", { scope: "col" }, "Value"))),
        h("tbody", null, d.env.map((v) => h("tr", null, h("td.value", null, v.name), h("td.value", null, v.value)))),
      ),
    ],
  );
}

export const VIEWS = {
  diagnosis: { label: "Diagnosis", render: diagnosis, strip: true, inspector: true },
  threads: { label: "Threads", render: threads, strip: true, inspector: true },
  states: { label: "States", render: states },
  cpu: { label: "CPU", render: cpu, inspector: true },
  monitors: { label: "Monitors", render: monitors, inspector: true },
  pools: { label: "Pools", render: pools, shown: hasPools },
  dumps: { label: "Dumps", render: dumpList },
  compare: { label: "Compare", render: compareView, inspector: true },
  memory: { label: "Memory", render: memory },
  jvm: { label: "JVM", render: jvm },
};
