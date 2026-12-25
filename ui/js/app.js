import * as api from "./api.js";
import { SEVERITIES, SEVERITY, fill, h, icon, plural } from "./dom.js";
import { inspector } from "./inspector.js";
import { applyColours, applyTheme, openOptions } from "./options.js";
import { VIEWS, welcome } from "./views.js";

/** Everything the interface shows follows from this object. */
export const state = {
  dumps: [],
  current: null,
  view: "diagnosis",
  torn: new Set(), // severities pulled off the strip; empty means all
  only: null, // { label, threads: Set } from a finding or a group
  query: "",
  hits: null, // Set of thread indexes, or null without a query
  picked: null, // { dump, index }
  sort: null,
  compareSort: null, // its own: the columns of Compare are not those of Threads
  flame: false, // Threads as a flame graph
  excluded: new Set(), // dumps left out of the comparison
  comparison: null,
  compareMonitors: false,
  suspectsOnly: true,
  allMonitors: false,
  source: false, // inspector shows the original text
  busy: false,
  failures: [],
  message: null,
  settings: null, // null until the backend answers, so that Save cannot overwrite what was never read
};

const $ = (id) => document.getElementById(id);
export const dump = (id = state.current) => state.dumps.find((d) => d.id === id);
export const compared = () => state.dumps.filter((d) => !state.excluded.has(d.id));

export const tag = (severity, text) => h(`span.tag.${severity}`, null, text ?? SEVERITY[severity]);

export function threadButton(index, dumpId = state.current) {
  const t = dump(dumpId).threads[index];
  return h("button.thread", { onclick: () => pick(dumpId, index) }, t.name);
}

/** Threads that pass the strip, the search, and the chosen group. */
export function visible(d) {
  return d.threads
    .map((t, index) => ({ ...t, index }))
    .filter((t) => (state.torn.size ? state.torn.has(t.severity) : t.severity !== "internal") || state.only?.threads.has(t.index))
    .filter((t) => (!state.hits || state.hits.has(t.index)) && (!state.only || state.only.threads.has(t.index)));
}

export function pick(dumpId, index) {
  state.picked = { dump: dumpId, index };
  if (dumpId !== state.current) {
    state.current = dumpId;
    state.only = null;
    refreshSearch();
    renderRail();
    renderTabs();
    renderStrip();
    if (state.view !== "compare") renderView();
  }
  document.querySelectorAll("#view .table").forEach((t) => t.redraw());
  // Rows outside the virtual table mark the picked thread themselves.
  document.querySelectorAll("#view tr[data-thread]").forEach((row) => (Number(row.dataset.thread) === index ? row.setAttribute("aria-current", "true") : row.removeAttribute("aria-current")));
  renderInspector();
}

export function show(view, filter = {}) {
  state.view = view;
  if ("only" in filter) state.only = filter.only;
  if ("torn" in filter) state.torn = new Set(filter.torn);
  render();
}

export function update(change) {
  Object.assign(state, change);
  renderView();
}

let searches = 0;
export async function search(query) {
  state.query = query;
  await refreshSearch();
}
async function refreshSearch() {
  const turn = ++searches;
  const hits = state.query.trim() ? new Set(await api.search(state.current, state.query.trim())) : null;
  if (turn !== searches) return; // a newer query is on its way
  state.hits = hits;
  if (state.view === "threads") VIEWS.threads.refresh(true);
}

export async function recompare() {
  const ids = compared().map((d) => d.id);
  state.comparison = ids.length ? await api.compare(ids) : null;
}

/** Takes a response of the backend: every one carries the settings and all the dumps. */
export function apply({ dumps, failures, settings }) {
  state.dumps = dumps;
  state.failures = failures;
  if (failures.length) state.message = null; // the newest notice shows
  state.settings = settings;
  applyTheme(settings.theme);
  applyColours(settings.colors);
}

async function load(request) {
  state.busy = true;
  state.message = null;
  renderRail();
  try {
    const before = new Set(state.dumps.map((d) => d.id));
    apply(await request);
    const { dumps } = state;
    const added = dumps.filter((d) => !before.has(d.id));
    if (!dump() || added.length) {
      state.current = (added[0] ?? dumps[0])?.id ?? null;
      state.only = null;
      state.torn.clear();
      state.query = "";
      state.hits = null;
      state.picked = null;
    }
    state.excluded = new Set([...state.excluded].filter((id) => dumps.some((d) => d.id === id)));
    await recompare();
    state.picked ??= firstPick();
  } catch (error) {
    state.message = { kind: "error", text: `Something went wrong: ${error}` };
  }
  state.busy = false;
  render();
}

/** The thread to look at first: the worst one. */
function firstPick() {
  const d = dump();
  if (!d) return null;
  const index = d.analysis.findings.find((f) => f.threads.length)?.threads[0] ?? d.threads.findIndex((t) => t.severity !== "internal");
  return index < 0 ? null : { dump: d.id, index };
}

export function choose(id) {
  if (id === state.current) return;
  const before = state.picked && dump(state.picked.dump)?.threads[state.picked.index];
  state.current = id;
  state.only = null;
  // Stay on the same thread when the other dump has it.
  const row = before && state.comparison?.threads.find((r) => r.cells[cellOf(state.picked.dump)]?.thread === state.picked.index);
  const cell = row?.cells[cellOf(id)];
  state.picked = cell ? { dump: id, index: cell.thread } : firstPick();
  refreshSearch();
  render();
}
export const cellOf = (id) => compared().findIndex((d) => d.id === id);

export const counts = (d) => {
  const n = Object.fromEntries(SEVERITIES.map(([s]) => [s, 0]));
  for (const t of d.threads) n[t.severity]++;
  return n;
};

const miniStrip = (n) => h("span.mini", { "aria-hidden": "true" }, SEVERITIES.map(([s]) => n[s] > 0 && h(`i.${s}`, { vars: { "flex-grow": n[s] } })));

export const clock = (d) => d.time?.slice(11) ?? "No time";
export const manyDays = () => new Set(state.dumps.filter((d) => d.time).map((d) => d.time.slice(0, 10))).size > 1;

function renderRail() {
  fill(
    $("rail"),
    h("h1", null, "Parked"),
    h("button.primary", { "data-key": "open", disabled: state.busy, onclick: () => load(api.openDialog()) }, icon("open"), state.busy ? "Reading dumps…" : "Open dumps"),
    h(
      "ul",
      { "aria-busy": String(state.busy) },
      state.dumps.map((d) => {
        const n = counts(d);
        return h(
          "li",
          { class: d.id === state.current && "current" },
          h(
            "button.dump",
            { "data-key": `dump-${d.id}`, "aria-current": d.id === state.current && "true", title: d.path, onclick: () => choose(d.id) },
            h("b", null, clock(d)),
            manyDays() && d.time && h("span", null, d.time.slice(0, 10)),
            h("span.file", null, d.label),
            h("span", null, plural(d.threads.length, "thread")),
            miniStrip(n),
          ),
          state.view === "compare" &&
            h("label", null, h("input", { type: "checkbox", "data-key": `include-${d.id}`, checked: !state.excluded.has(d.id), onchange: (e) => include(d.id, e.target.checked) }), "Compare"),
          h("button.close", { "aria-label": `Close ${d.label}`, title: "Close", onclick: () => load(api.closeDump(d.id)) }, icon("close")),
        );
      }),
    ),
    state.dumps.length > 0 && [
      h("button.quiet", { "data-key": "report", disabled: !compared().length, onclick: () => report("html") }, icon("report"), compared().length < state.dumps.length ? `Export ${compared().length} of ${state.dumps.length}` : "Export report"),
      h(
        "div.formats",
        null,
        ["CSV", "JSON"].map((name) =>
          h("button.quiet", { "data-key": `report-${name}`, "aria-label": `Export as ${name}`, title: name === "CSV" && "One row per thread and dump", disabled: !compared().length, onclick: () => report(name.toLowerCase()) }, name),
        ),
      ),
    ],
    h("button.quiet", { "data-key": "options", disabled: state.busy || !state.settings, onclick: openOptions }, icon("options"), "Options"),
  );
}

async function include(id, on) {
  state.excluded[on ? "delete" : "add"](id);
  renderRail();
  await recompare();
  renderView();
  renderInspector();
}

const EXPORTS = { html: ["Report", "The report"], csv: ["CSV", "The CSV file"], json: ["JSON", "The JSON file"] };
let exporting = false; // one save dialog at a time
async function report(format) {
  if (exporting) return;
  exporting = true;
  const [saved, unsaved] = EXPORTS[format];
  try {
    const path = await api.exportReport(compared().map((d) => d.id), format);
    if (path) state.message = { kind: "done", text: `${saved} saved to ${path}` };
  } catch (error) {
    state.message = { kind: "error", text: `${unsaved} was not saved: ${error}` };
  } finally {
    exporting = false;
  }
  renderNotice();
}

function renderTabs() {
  // A view with a condition leaves the bar, and is left, when the dump has nothing for it.
  const shown = Object.entries(VIEWS).filter(([, v]) => !v.shown || v.shown(dump()));
  if (!shown.some(([key]) => key === state.view)) state.view = "diagnosis";
  fill(
    $("tabs"),
    shown.map(([key, v]) =>
      h("button", { "data-key": `tab-${key}`, "aria-current": state.view === key && "page", disabled: !state.dumps.length, onclick: () => show(key) }, v.label),
    ),
  );
}

function renderNotice() {
  const dismiss = () => {
    state.failures = [];
    state.message = null;
    renderNotice();
  };
  const { failures, message } = state;
  const group = (title, list) => list.length > 0 && [h("b", null, title), list.map((f) => h("p", null, h("span.value", null, f.path), " ", f.message))];
  const files = failures.filter((f) => !f.settings);
  // apply() drops the message when new failures arrive, so a message is always the newer one.
  const text = !message && failures.length
    ? h("div", null, group(`${plural(files.length, "file")} could not be opened`, files), group("Problem with the settings", failures.filter((f) => f.settings)))
    : message && h("p", null, message.text);
  $("notice").className = message ? message.kind : failures.length ? "error" : "";
  fill($("notice"), $("notice").className === "error" && icon("warning"), text, text && h("button.icon-only", { "aria-label": "Dismiss", onclick: dismiss }, icon("close")));
}

let stripFor = null;
function renderStrip() {
  const strip = $("strip");
  const d = dump();
  strip.hidden = !d || !VIEWS[state.view].strip;
  if (strip.hidden) return;
  if (stripFor !== d) {
    // Built once per dump, so that tearing a band can be animated.
    const n = counts(d);
    stripFor = d;
    // A band without threads cannot be clicked, so leaving it torn would empty the list for good.
    for (const [s] of SEVERITIES) if (!n[s]) state.torn.delete(s);
    // Unknown has a band only when the dump has such a thread.
    fill(
      strip,
      SEVERITIES.filter(([s]) => s !== "unknown" || n[s]).map(([s, label]) =>
        h(`button.band.${s}`, { "data-severity": s, "data-key": `band-${s}`, disabled: !n[s], vars: { "flex-grow": n[s] }, onclick: () => tear(s) }, h("b", null, n[s].toLocaleString("en")), h("span", null, label)),
      ),
    );
  }
  for (const band of strip.children) {
    const torn = state.torn.has(band.dataset.severity);
    band.setAttribute("aria-pressed", String(torn));
  }
}

function tear(severity) {
  if (!state.torn.delete(severity)) state.torn.add(severity);
  state.only = null;
  if (state.view === "diagnosis" && state.torn.size) state.view = "threads";
  renderTabs();
  renderStrip();
  renderView();
  renderInspector(); // the view may have become Threads in Flame mode
}

function renderView() {
  const view = VIEWS[state.view];
  document.body.dataset.view = state.dumps.length ? state.view : "welcome";
  fill($("view"), state.dumps.length ? view.render(dump()) : welcome(state.busy));
}

export function renderInspector() {
  const panel = $("inspector");
  panel.hidden = !state.dumps.length || !VIEWS[state.view].inspector || (state.view === "threads" && state.flame);
  if (!panel.hidden) inspector(panel);
}

export function render() {
  renderRail();
  renderTabs();
  renderNotice();
  renderStrip();
  renderView();
  renderInspector();
}

const dropZone = (on) => document.body.classList.toggle("dragging", on);
const modal = () => document.querySelector("dialog[open]");
api.onDrag({
  enter: () => dropZone(!modal()),
  leave: () => dropZone(false),
  drop: (paths) => {
    dropZone(false);
    if (!modal()) load(api.openPaths(paths));
  },
});

document.addEventListener("keydown", (e) => {
  if (!(e.ctrlKey || e.metaKey)) return;
  if (e.key === "o") {
    e.preventDefault();
    if (!state.busy && !modal()) load(api.openDialog());
  } else if (e.key === "f" && state.dumps.length) {
    e.preventDefault();
    if (modal()) return;
    if (state.view !== "threads") show("threads");
    document.querySelector("#view input[type=search]")?.focus();
  }
});

applyTheme("system"); // before the settings arrive, so a dark desktop gets no white flash
render();
load(api.startup());
