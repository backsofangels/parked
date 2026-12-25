import { flame as load } from "./api.js";
import { fill, h, plural, shortMethod } from "./dom.js";

const ROW = 23; // same as the box top in flame.css
const MAX_BOXES = 3000;
const MIN_PX = 2;
const LABEL_PX = 40;
const JDK = /^(java|javax|jdk|sun|com\.sun|com\.ibm|openj9)\./;

/**
 * The boxes to draw, in preorder. zoom is a node index or -1, width the plot width in pixels and
 * total the thread count of the whole graph. x and w are fractions of the plot.
 */
export function layout(nodes, zoom, width, total) {
  const z = nodes[zoom];
  const up = []; // ancestors of the zoomed frame, outermost first
  for (let i = zoom - 1, depth = z?.depth; i >= 0 && depth > 0; i--) if (nodes[i].depth < depth) (depth--, up.unshift(i));
  const start = z?.start ?? 0;
  const span = z?.count ?? total;
  const below = [];
  let subtree = 0;
  for (let i = zoom + 1; i < nodes.length && (!z || nodes[i].depth > z.depth); i++, subtree++) if ((nodes[i].count / span) * width >= MIN_PX) below.push(i);
  // A very deep stack must not use up the cap on ancestors and leave nothing to zoom into.
  const above = up.slice(-1000);
  // Lower depth wins a tie, so a drawn box always has its callers drawn.
  const kept = below
    .sort((a, b) => nodes[b].count - nodes[a].count || nodes[a].depth - nodes[b].depth || a - b)
    .slice(0, MAX_BOXES - above.length - (z ? 1 : 0))
    .sort((a, b) => a - b);
  return {
    boxes: [
      ...above.map((i) => ({ i, x: 0, w: 1, above: true })),
      ...(z ? [{ i: zoom, x: 0, w: 1 }] : []),
      ...kept.map((i) => ({ i, x: (nodes[i].start - start) / span, w: nodes[i].count / span })),
    ],
    left: subtree - kept.length,
  };
}

{
  const n = (depth, start, count) => ({ depth, start, count });
  const nodes = [n(0, 0, 999), n(1, 0, 500), n(1, 500, 1), n(0, 999, 1)];
  const all = layout(nodes, -1, 2000, 1000);
  const one = layout(nodes, 1, 1000, 1000);
  console.assert(all.boxes.length === 4 && layout(nodes, -1, 1000, 1000).left === 2, "narrow boxes are left out");
  console.assert(one.boxes.map((b) => b.i).join() === "0,1" && one.boxes[0].above && one.boxes[1].w === 1, "zoom");
}

let turns = 0;

/**
 * The flame graph of dump d, limited to threads (indexes) when given.
 * onShow(threads, method) gets the threads of the chosen box.
 */
export function flame(d, threads, onShow) {
  const el = h("div.flame");
  const turn = ++turns;
  const say = (text) => el.replaceChildren(h("p.empty", null, text));
  const none = "No thread matches. Clear the search or put the torn bands back.";
  if (threads && !threads.length) {
    say(none);
    return el;
  }
  say("Drawing the flame graph…");
  load(d.id, threads ?? null).then(
    (data) => {
      if (turn !== turns) return; // a newer filter is on its way
      if (data?.order.length) graph(el, data, onShow);
      else say(data?.without_stack ? "No thread shown has a Java stack." : none);
    },
    (error) => turn === turns && say(`The flame graph could not be drawn: ${error}`),
  );
  return el;
}

function graph(el, { order, nodes, without_stack, hidden_nodes }, onShow) {
  let zoom = -1;
  let chosen = -1;
  let width = 0;
  let drawn = []; // { i, el } in preorder, which is left to right within one depth

  const share = (count) => {
    const percent = (count / order.length) * 100;
    return percent < 1 ? "<1%" : `${Math.round(percent)}%`;
  };
  const name = h("span.value.flame-name");
  const counted = h("span.flame-count", null, "Select a frame to see its full name.");
  const showButton = h("button.flame-show", { hidden: true, onclick: () => onShow(order.slice(nodes[chosen].start, nodes[chosen].start + nodes[chosen].count), nodes[chosen].name) }, "Show these threads");
  const reset = h("button.flame-reset", { hidden: true, onclick: () => (zoomTo(-1), tabStop()?.el.focus()) }, "Zoom out");
  const plot = h("div.flame-plot", { role: "group", "aria-label": "Flame graph. Use the arrow keys to move between frames." });
  const note = h("p.flame-note");

  const tabStop = () => drawn.find((b) => b.i === chosen) ?? drawn.find((b) => b.i === zoom) ?? drawn[0];

  function mark() {
    const stop = tabStop();
    for (const b of drawn) {
      b.el.tabIndex = b === stop ? 0 : -1;
      if (b.i === chosen) b.el.setAttribute("aria-current", "true");
      else b.el.removeAttribute("aria-current");
    }
  }

  function choose(i) {
    chosen = i;
    const node = nodes[i];
    name.textContent = node.name;
    counted.textContent = `${plural(node.count, "thread")}, ${share(node.count)} of ${order.length.toLocaleString("en")}`;
    showButton.hidden = false;
    mark();
  }

  function zoomTo(i) {
    zoom = i;
    reset.hidden = zoom < 0;
    draw();
  }

  function draw() {
    const { boxes, left } = layout(nodes, zoom, width, order.length);
    drawn = boxes.map(({ i, x, w, above }) => {
      const { name: method, depth, count } = nodes[i];
      const label = `${method}, ${plural(count, "thread")}, ${share(count)}`;
      const box = h(
        `button.flame-box.${JDK.test(method) ? "jdk" : "app"}`,
        {
          type: "button",
          class: above && "above",
          title: label,
          "aria-label": label,
          "data-key": `flame-${i}`,
          vars: { "--x": `${x * 100}%`, "--w": `${w * 100}%`, "--d": depth },
          // Not for the mouse: a new info line could move the box before the click lands.
          onfocus: (e) => e.target.matches(":focus-visible") && choose(i),
          // WebKit does not focus a button on click.
          onclick: () => (choose(i), zoomTo(i), tabStop()?.el.focus()),
        },
        w * width >= LABEL_PX ? shortMethod(method) : "",
      );
      return { i, el: box };
    });
    const focused = plot.contains(document.activeElement);
    mark();
    fill(plot, drawn.map((b) => b.el));
    if (focused && !plot.contains(document.activeElement)) tabStop()?.el.focus();

    const notes = [
      without_stack && `${plural(without_stack, "thread")} without a Java stack ${without_stack === 1 ? "is" : "are"} not drawn.`,
      hidden_nodes && `${plural(hidden_nodes, "rare frame")} ${hidden_nodes === 1 ? "is" : "are"} not included.`,
      left && "Zoom in to see the frames not drawn.",
    ].filter(Boolean);
    note.textContent = notes.join(" ");
    note.hidden = !notes.length;
  }

  plot.addEventListener("keydown", (e) => {
    const at = drawn.findIndex((b) => b.el === e.target);
    if (at < 0) return;
    const node = nodes[drawn[at].i];
    const level = (list, depth) => list.find((b) => nodes[b.i].depth === depth);
    let to;
    if (e.key === "ArrowUp") to = level(drawn.slice(0, at).reverse(), node.depth - 1);
    // Preorder puts the widest callee right after its caller.
    else if (e.key === "ArrowDown") to = drawn[at + 1] && nodes[drawn[at + 1].i].depth > node.depth ? drawn[at + 1] : null;
    else if (e.key === "ArrowLeft") to = level(drawn.slice(0, at).reverse(), node.depth);
    else if (e.key === "ArrowRight") to = level(drawn.slice(at + 1), node.depth);
    else if (e.key === "Home") to = drawn[0];
    else if (e.key === "Escape" && zoom >= 0) {
      e.preventDefault();
      e.stopPropagation();
      let parent = zoom - 1;
      while (parent >= 0 && nodes[parent].depth >= nodes[zoom].depth) parent--;
      zoomTo(nodes[zoom].depth ? parent : -1);
      return;
    } else return;
    e.preventDefault();
    to?.el.focus();
    if (to) choose(to.i); // :focus-visible may be off after a click
  });

  el.replaceChildren(h("div.flame-info", null, name, counted, showButton, reset), plot, note);
  // The element is not in the page yet, so the first draw comes from here too.
  new ResizeObserver(() => {
    if (!plot.clientWidth || plot.clientWidth === width) return;
    width = plot.clientWidth;
    draw();
  }).observe(plot);
}
