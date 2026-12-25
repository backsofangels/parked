// Dump content is untrusted: text always goes through text nodes, never markup.

const SVG = "http://www.w3.org/2000/svg";
const ICONS = {
  open: "M3 6h6l2 2h10v11H3zM12 11v5M9.5 13.5h5",
  close: "M6 6l12 12M18 6L6 18",
  arrow: "M4 12h15M13 6l6 6-6 6",
  back: "M20 7v5a4 4 0 0 1-4 4H4M9 11l-5 5 5 5",
  copy: "M9 9h11v11H9zM5 15H4V4h11v1",
  search: "M10.5 4a6.5 6.5 0 1 0 0 13 6.5 6.5 0 0 0 0-13zM15.5 15.5L20 20",
  warning: "M12 4L2.5 20h19zM12 10v5M12 17.5v.1",
  report: "M6 3h9l4 4v14H6zM9 12h7M9 16h7M14 3v5h5",
  up: "M6 15l6-6 6 6",
  down: "M6 9l6 6 6-6",
  options: "M4 7h10M18 7h2M14 5h4v4h-4zM4 17h2M10 17h10M6 15h4v4H6z",
};

export function icon(name) {
  const svg = document.createElementNS(SVG, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  svg.classList.add("icon");
  const path = document.createElementNS(SVG, "path");
  path.setAttribute("d", ICONS[name]);
  svg.append(path);
  return svg;
}

/** Worst first. */
export const SEVERITIES = [
  ["deadlocked", "Deadlocked"],
  ["blocked", "Blocked"],
  ["waiting", "Waiting"],
  ["runnable", "Runnable"],
  ["unknown", "Unknown"],
  ["internal", "No Java stack"],
];
export const SEVERITY = Object.fromEntries(SEVERITIES);

const lum = (hex) =>
  [1, 3, 5]
    .map((i) => parseInt(hex.slice(i, i + 2), 16) / 255)
    .map((c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4))
    .reduce((sum, c, i) => sum + c * [0.2126, 0.7152, 0.0722][i], 0);
// Black, not --ink: ink can fall below 4.5:1 where white stops passing.
export const onColour = (hex) => (1.05 / (lum(hex) + 0.05) >= 4.5 ? "#fff" : "#000");
console.assert(onColour("#767676") === "#fff" && onColour("#777777") === "#000", "contrast threshold");

/** Sets fill, text, and hover of one severity on el. fallback is that triple in app.css. */
export function paint(el, severity, value, fallback) {
  const custom = /^#[0-9a-f]{6}$/i.test(value) && value.toLowerCase() !== fallback[0].toLowerCase();
  const on = custom && onColour(value);
  // Hover moves away from the text colour, except near black, which can only get lighter.
  const triple = custom ? [value, on, `color-mix(in srgb, ${value} 85%, ${on === "#fff" && lum(value) > 0.03 ? "#000" : "#fff"})`] : fallback;
  [`--${severity}`, `--on-${severity}`, `--${severity}-hover`].forEach((name, i) => el.style.setProperty(name, triple[i]));
}

/** h("button.primary", { onclick }, "Open") */
export function h(tag, props, ...children) {
  const [name, ...classes] = tag.split(".");
  const el = document.createElement(name);
  el.classList.add(...classes);
  for (const [key, value] of Object.entries(props ?? {})) {
    if (value === undefined || value === null || value === false) continue;
    if (key.startsWith("on")) el.addEventListener(key.slice(2), value);
    else if (key === "class") el.classList.add(value);
    else if (key === "vars") for (const [k, v] of Object.entries(value)) el.style.setProperty(k, v);
    else el.setAttribute(key, value === true ? "" : value);
  }
  el.append(...children.flat(Infinity).filter((c) => c !== null && c !== undefined && c !== false));
  return el;
}

/** Replaces a region and keeps keyboard focus on the control with the same data-key. */
export function fill(el, ...children) {
  const key = el.contains(document.activeElement) ? document.activeElement.dataset.key : null;
  el.replaceChildren(...children.flat(Infinity).filter(Boolean));
  if (key) el.querySelector(`[data-key="${CSS.escape(key)}"]`)?.focus({ preventScroll: true });
}

/** Names in a pool differ at the end, so a long name is cut in the middle. */
export const cut = (name) => (name.length < 16 ? name : h("span.cut", { title: name }, h("span", null, name.slice(0, -8)), h("span", null, name.slice(-8))));

/** Class.method where a lack of space shortens the class first. */
export function frame(method) {
  if (!method) return "No Java stack";
  const text = shortMethod(method);
  const dot = text.lastIndexOf(".") + 1;
  if (dot < 5) return h("span.value", { title: method }, text); // nothing worth shortening
  return h("span.value.cut", { title: method }, h("span", null, text.slice(0, dot)), h("span", null, text.slice(dot)));
}

/** Lets a long stack line break between names instead of inside them. */
export function breakable(text) {
  const end = text.includes("(") ? text.indexOf("(") : text.length;
  const parts = [...text.slice(0, end).split(/(?<=[./@])/), ...text.slice(end).split(/(?<=:)(?=0x)/)];
  return parts.flatMap((p, i) => (i ? [h("wbr"), p] : [p]));
}

export const plural = (n, noun) => `${n.toLocaleString("en")} ${noun}${n === 1 ? "" : "s"}`;

/** Class.method for package.Class.method */
// Lambda and hidden classes carry an address ("Lab$$Lambda$4/0x00007f.run") that would push the class out.
const HIDDEN = /(?<=\$\$Lambda)\$\d+|[./]0x[0-9a-f]+(?=\.)|\/\d+(?=\.)/g;
export const shortMethod = (m) => (m ? m.replace(HIDDEN, "").split(".").slice(-2).join(".") : "No Java stack");
console.assert(shortMethod("app.Lab$$Lambda$4.0x0000000000000000.run") === "Lab$$Lambda.run" && shortMethod("app.Lab$$Lambda/0x00007f.run") === "Lab$$Lambda.run", "lambda frame");

/** ReentrantLock for java.util.concurrent.locks.ReentrantLock$NonfairSync */
export const shortClass = (c) => c.split(".").pop().replace(/\$(Nonf|F)airSync$/, "") || "Unknown lock";

export function bytes(n) {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  while (Math.abs(n) >= 1024 && i < units.length - 1) [n, i] = [n / 1024, i + 1];
  return `${n.toLocaleString("en", { maximumFractionDigits: i && Math.abs(n) < 100 ? 1 : 0 })} ${units[i]}`;
}

export function duration(ms) {
  // Each unit is rounded before it is split, or 119,600 ms reads "1 min 60 s".
  if (Math.round(ms) < 1000) return `${Math.round(ms)} ms`;
  const tenths = Math.round(ms / 100) / 10;
  if (tenths < 60) return `${tenths.toLocaleString("en")} s`;
  const s = Math.round(ms / 1000);
  if (s < 3600) return `${Math.floor(s / 60)} min ${s % 60} s`;
  const min = Math.round(ms / 60_000);
  return `${Math.floor(min / 60)} h ${min % 60} min`;
}
