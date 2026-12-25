import * as api from "./api.js";
import { clock, cellOf, compared, dump, pick, renderInspector, state, tag, threadButton } from "./app.js";
import { SEVERITY, breakable, bytes, duration, fill, h, icon, shortClass } from "./dom.js";

const JDK = /^(java|javax|jdk|sun|com\.sun|com\.ibm|openj9)\./;

let turn = 0;
export async function inspector(panel) {
  if (!state.picked) return fill(panel, h("p.empty", null, "Choose a thread to read its stack."));
  const { dump: id, index } = state.picked;
  const mine = ++turn;
  const t = await api.thread(id, index);
  if (mine !== turn || !t) return; // another thread was chosen meanwhile
  fill(panel, header(t, dump(id).current_thread === index), history(id, index), facts(t, id, index), stack(t));
  panel.scrollTop = 0;
}

function header(t, current) {
  const marker = current && h("span.current", { title: "The JVM names this thread as current in this dump" }, "Current thread");
  return h("header", null, h("h2", null, t.name), h("p", null, tag(t.severity), t.virtual === true && h("span.state-label", null, "virtual"), h("span.value", null, t.raw_state ? t.state_text : "State not given"), marker));
}

/** The same thread in every compared dump: colour is severity, a joined edge is the same stack. */
function history(id, index) {
  const dumps = compared();
  const row = dumps.length > 1 && state.comparison?.threads.find((r) => r.cells[cellOf(id)]?.thread === index);
  if (!row) return null;
  return h(
    "div.history",
    null,
    row.suspect && h("p", null, h("b", null, "Hang suspect. "), `${row.suspect} in ${dumps.length === 2 ? "both" : `all ${dumps.length}`} dumps.`),
    h(
      "ol",
      null,
      row.cells.map((c, i) => {
        const d = dumps[i];
        if (!c) return h("li.gone", null, h("span", { title: `Not in the dump of ${clock(d)}` }, clock(d)));
        const same = c.unchanged ? ", same stack as before" : "";
        return h("li", { class: c.unchanged && "same" }, h(`button.${c.severity}`, { "data-key": `history-${d.id}`, "aria-current": d.id === id && "true", title: `${SEVERITY[c.severity]}${same}`, "aria-label": `${clock(d)}, ${SEVERITY[c.severity]}${same}`, onclick: () => pick(d.id, c.thread) }, clock(d)));
      }),
    ),
  );
}

function facts(t, id, index) {
  const d = dump(id);
  const monitors = d.analysis.monitors;
  const same = (a, b) => a.id === b.id && a.class === b.class;
  const lockText = (l) => [h("b", null, shortClass(l.class)), " ", h("span.value", null, l.id)];
  const w = t.waiting;
  const verb = w && { enter: "Needs", park: "Parked on", notify: "Waits on" }[w.kind];
  const owner = w && {
    thread: () => ["held by ", threadButton(w.owner.value, id)],
    missing: () => `held by ${w.owner.value}, which is not in this dump`,
    unowned: () => "not held by any thread",
    unknown: () => (w.kind === "park" && !d.shows_synchronizers && d.format !== "dumptofile" ? "owner not shown: take the dump with jstack -l" : "the dump names no owner"),
  }[w.owner.kind]();
  const row = (label, ...value) => h("div", null, h("dt", null, label), h("dd", null, value));
  return h(
    "dl.facts",
    null,
    d.threads[index].label && row("Label", h("b", null, d.threads[index].label)),
    d.patterns.filter((p) => p.threads.includes(index)).map((p) => row("Pattern", h("b", null, p.name), p.description && ` ${p.description}`)),
    w && row(verb, lockText(w.lock), ", ", owner),
    t.holds.map((l) => {
      const blocked = monitors.find((m) => same(m.lock, l))?.blocked ?? [];
      return row("Holds", lockText(l), blocked.length > 0 && [", needed by ", blocked.slice(0, 5).map((i, n, all) => [h("span.joined", null, threadButton(i, id), n < all.length - 1 && ","), " "]), blocked.length > 5 && ` and ${blocked.length - 5} more`]);
    }),
    t.cpu_ms !== null && row("CPU time", h("span.value", null, duration(t.cpu_ms))),
    t.allocated !== null && row("Allocated since last GC", h("span.value", null, bytes(t.allocated))),
    row("Native ID", h("span.value", null, t.native_id || "not given"), t.priority !== null && [", priority ", h("span.value", null, t.priority)], t.daemon && ", daemon"),
  );
}

function stack(t) {
  const toggle = (label, on) => h("button", { "data-key": `source-${on}`, "aria-pressed": String(state.source === on), onclick: () => ((state.source = on), renderInspector()) }, label);
  const copy = h("button.copy", { "data-key": "copy", onclick: () => copyText(copy, t.source) }, icon("copy"), "Copy");
  const lines = t.stack.map((l) =>
    l.kind === "frame"
      ? h("li", { class: JDK.test(l.text) ? "jdk" : "app" }, breakable(l.text))
      : h(`li.${l.kind}`, null, breakable(l.text)),
  );
  return h(
    "div.stack",
    null,
    h("div.bar", null, h("div.switch", { role: "group", "aria-label": "Stack format" }, toggle("Stack", false), toggle("Original text", true)), copy),
    state.source
      ? [h("p.where", null, `Lines ${t.lines[0]} to ${t.lines[1]} of ${dump(state.picked.dump).path}`), h("pre", { tabindex: 0 }, t.source)]
      : lines.length
        ? h("ol", null, lines)
        : h("p.empty", null, "This thread runs no Java code."),
  );
}

async function copyText(button, text) {
  let label = "Copied";
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    label = "Copy failed";
  }
  button.lastChild.textContent = label;
  setTimeout(() => (button.lastChild.textContent = "Copy"), 1500);
}
