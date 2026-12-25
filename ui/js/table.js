import { h, icon } from "./dom.js";

const ROW = 32;
// One for all comparisons: localeCompare with options is slow on 100k rows.
const collator = new Intl.Collator("en", { numeric: true });

/**
 * Table that only draws the visible rows, so ten thousand threads scroll freely.
 * columns: { key, label, width, cell(row), value(row), numeric }
 */
export function table({ label, columns, rows, sort, onsort, onpick, isPicked, empty }) {
  const body = h("tbody");
  const heads = columns.map((c) => {
    const active = sort?.key === c.key;
    const content = c.value
      ? h("button", { "data-key": `sort-${c.key}`, onclick: () => onsort({ key: c.key, down: active ? !sort.down : !!c.numeric }) }, c.label, active && icon(sort.down ? "down" : "up"))
      : c.label;
    return h("th", { scope: "col", class: c.numeric && "numeric", "aria-sort": active && (sort.down ? "descending" : "ascending") }, content);
  });
  const el = h(
    "div.table",
    { tabindex: 0, role: "group", "aria-label": `${label}. Use the arrow keys to move between rows.`, "data-key": `table-${label}` },
    h("table", { "aria-rowcount": rows.length + 1 }, h("colgroup", null, columns.map((c) => h("col", { vars: { width: c.width ?? "auto" } }))), h("thead", null, h("tr", null, heads)), body),
    rows.length ? null : h("p.empty", null, empty),
  );

  if (sort) {
    const { value } = columns.find((c) => c.key === sort.key);
    const sign = sort.down ? -1 : 1;
    const compare = (a, b) => (typeof a === "string" ? collator.compare(a, b) : a - b);
    rows = [...rows].sort((a, b) => sign * compare(value(a), value(b)));
  }

  const spacer = (n) => h("tr.spacer", { "aria-hidden": "true" }, h("td", { colspan: columns.length, vars: { height: `${n * ROW}px` } }));
  let from = -1;
  function draw(force) {
    const first = Math.max(0, Math.floor(el.scrollTop / ROW) - 10);
    if (!force && first === from) return;
    from = first;
    const last = Math.min(rows.length, first + Math.ceil((el.clientHeight || 800) / ROW) + 20);
    body.replaceChildren(
      spacer(first),
      ...rows.slice(first, last).map((row, i) =>
        h("tr", { "aria-rowindex": first + i + 2, "aria-selected": String(!!isPicked(row)), onclick: (e) => onpick(row, e.target.closest("[data-pick]")?.dataset.pick) }, columns.map((c) => h("td", { class: c.numeric && "numeric" }, c.cell(row)))),
      ),
      spacer(rows.length - last),
    );
  }
  el.addEventListener("scroll", () => draw(false), { passive: true });
  el.addEventListener("keydown", (e) => {
    const step = { ArrowDown: 1, ArrowUp: -1, PageDown: 15, PageUp: -15, Home: -rows.length, End: rows.length }[e.key];
    if (!step || e.target !== el || !rows.length) return;
    e.preventDefault();
    const now = rows.findIndex(isPicked);
    const next = Math.min(rows.length - 1, Math.max(0, now + step));
    onpick(rows[next]);
    const top = next * ROW;
    if (top < el.scrollTop) el.scrollTop = top;
    else if (top + 2 * ROW > el.scrollTop + el.clientHeight) el.scrollTop = top + 2 * ROW - el.clientHeight;
    draw(true);
  });
  new ResizeObserver(() => draw(true)).observe(el);
  draw(true);
  el.redraw = () => draw(true);
  return el;
}
