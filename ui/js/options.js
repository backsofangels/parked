import * as api from "./api.js";
import { apply, render, state } from "./app.js";
import { SEVERITIES, fill, h, icon, paint, plural } from "./dom.js";

let defaults;
/** The colours of app.css, read before the first override. */
function readDefaults() {
  const css = getComputedStyle(document.documentElement);
  const get = (name) => css.getPropertyValue(name).trim();
  return Object.fromEntries(SEVERITIES.map(([s]) => [s, [get(`--${s}`), get(`--on-${s}`), get(`--${s}-hover`)]]));
}

export function applyColours(colours) {
  defaults ??= readDefaults();
  for (const [s] of SEVERITIES) paint(document.documentElement, s, colours[s], defaults[s]);
}

const dark = matchMedia("(prefers-color-scheme: dark)");
let theme = "system";
export function applyTheme(value) {
  theme = value;
  document.documentElement.dataset.theme = value === "system" ? (dark.matches ? "dark" : "light") : value;
}
// Registered once: applyTheme runs on every response of the backend.
dark.addEventListener("change", () => applyTheme(theme));

/** Only frames confirmed to exist in WebSphere. Top frame first. */
const WEBSPHERE = [
  { name: "WebSphere: connection pool", description: "In the connection pool, waiting for a connection or creating one", frames: "com.ibm.ejs.j2c.FreePool.createOrWaitForConnection" },
  { name: "WebSphere: idle worker", description: "Traditional pool thread waiting for work", frames: "com.ibm.ws.util.ThreadPool.getTask" },
  { name: "WebSphere: servlet request", description: "Running a servlet", frames: "com.ibm.ws.webcontainer.servlet.ServletWrapper.service" },
];

const HINT = 'Case-sensitive plain text. Each line must appear in a Java frame, in order from the top; other frames may come between. A leading "at " is ignored, "/" matches ".", and native frames are not matched.';

/** The form itself is the draft: it is built on each opening and read on Save. */
export function openOptions() {
  const dialog = document.getElementById("options");
  let { directory } = state.settings;
  let saving = false;

  const error = h("div.error", { role: "alert" });
  const fail = (text) => fill(error, icon("warning"), h("p", null, text));

  const colours = SEVERITIES.map(([s, label]) => {
    const sample = h(`span.tag.${s}`, null, label);
    const input = h("input", { type: "color", id: `colour-${s}`, name: s, value: state.settings.colors[s] ?? defaults[s][0], oninput: () => preview() });
    const reset = h("button", { type: "button", "aria-label": `Reset ${label} colour`, onclick: () => ((input.value = defaults[s][0]), preview(), input.focus()) }, "Reset");
    function preview() {
      paint(sample, s, input.value, defaults[s]);
      reset.disabled = input.value === defaults[s][0];
    }
    preview();
    return h("div.colour", null, h("label", { for: input.id }, label), input, h("span", null, sample), reset);
  });

  const themes = [["system", "System"], ["light", "Light"], ["dark", "Dark"]].map(([value, label]) => {
    const current = state.settings.theme === value;
    return h("label.check", null, h("input", { type: "radio", name: "theme", value, checked: current, autofocus: current }), label);
  });

  const path = h("p.folder");
  const choose = h("button", { type: "button", onclick: pickFolder }, "Choose…");
  const clear = h("button", { type: "button", onclick: () => ((directory = null), showFolder(), choose.focus()) }, "Clear");
  function showFolder() {
    path.textContent = directory ?? "Not set";
    path.classList.toggle("value", directory !== null);
    clear.disabled = directory === null;
  }
  async function pickFolder() {
    try {
      const picked = await api.pickFolder();
      if (picked !== null) ((directory = picked), showFolder());
    } catch (e) {
      fail(`The folder could not be chosen: ${e}`);
    }
  }
  showFolder();

  const list = h("div");
  const none = h("p.hint", null, "No patterns yet.");
  const add = h("button", { type: "button", onclick: () => (list.append(patternRow({ name: "", description: "", frames: "" })), number(), list.lastChild.querySelector("input").focus()) }, "Add pattern");
  const added = h("p.hint", { role: "status" });
  const websphere = h("button", { type: "button", onclick: addWebsphere }, "Add WebSphere patterns");
  function addWebsphere() {
    const names = new Set([...list.querySelectorAll('[name="name"]')].map((i) => i.value.trim()));
    const rows = WEBSPHERE.filter((p) => !names.has(p.name)).map(patternRow);
    list.append(...rows);
    number();
    added.textContent = rows.length ? `${plural(rows.length, "pattern")} added. Save to keep them.` : "These patterns are already in the list.";
    rows[0]?.querySelector("input").focus();
  }
  function number() {
    none.hidden = list.children.length > 0;
    [...list.children].forEach((row, i) => {
      row.querySelector("legend").textContent = `Pattern ${i + 1}`;
      row.querySelector(".remove").setAttribute("aria-label", `Remove pattern ${row.querySelector("input").value.trim() || i + 1}`);
    });
  }
  function patternRow(p) {
    // "required" alone accepts a field that holds only spaces.
    const check = (field) => field.setCustomValidity(field.value.trim() ? "" : "Fill in this field.");
    const name = h("input", { type: "text", name: "name", value: p.name, oninput: () => (check(name), number()) });
    const frames = h("textarea", { name: "frames", rows: 4, wrap: "off", spellcheck: "false", "aria-describedby": "frames-hint", oninput: () => check(frames) });
    frames.value = p.frames;
    check(name);
    check(frames);
    const remove = h(
      "button.remove",
      {
        type: "button",
        onclick: () => {
          const next = row.nextElementSibling;
          row.remove();
          number();
          (next?.querySelector("input") ?? add).focus();
        },
      },
      "Remove",
    );
    const row = h(
      "fieldset.pattern",
      null,
      h("legend.sr"),
      h("label", null, "Name", name),
      h("label", null, "Description (optional)", h("input", { type: "text", name: "description", value: p.description })),
      h("label", null, "Stack frames", frames),
      remove,
    );
    return row;
  }
  list.append(...state.settings.patterns.map(patternRow));
  number();

  const values = () => ({
    patterns: [...list.children].map((row) => {
      const field = (name) => row.querySelector(`[name="${name}"]`).value.trim();
      const frames = field("frames").split("\n").map((l) => l.trim()).filter(Boolean).join("\n");
      return { name: field("name"), description: field("description"), frames };
    }),
    colors: Object.fromEntries(SEVERITIES.map(([s]) => [s, dialog.querySelector(`#colour-${s}`).value]).filter(([s, v]) => v !== defaults[s][0])),
    directory,
    theme: dialog.querySelector('[name="theme"]:checked').value,
  });

  const fields = h(
    "fieldset",
    null,
    h("section", null, h("h3", null, "Theme"), h("p.hint", null, "System follows your operating system."), h("div.themes", { role: "radiogroup", "aria-label": "Theme" }, themes)),
    h("section", null, h("h3", null, "Severity colours"), h("p.hint", null, "Text turns white or black to stay readable."), colours),
    h("section", null, h("h3", null, "Default folder"), h("p.hint", null, "Where Open dumps starts."), path, h("div.actions", null, choose, clear)),
    h("section", null, h("h3", null, "Stack patterns"), h("p.hint", { id: "frames-hint" }, HINT), none, list, h("div.actions", null, add, websphere), added),
  );
  const cancel = h("button", { type: "button", onclick: () => dialog.close() }, "Cancel");
  const save = h("button", { type: "submit" }, "Save");
  const busy = (on) => {
    saving = on;
    fields.disabled = cancel.disabled = save.disabled = on;
    save.textContent = on ? "Saving…" : "Save";
  };

  async function submit(event) {
    event.preventDefault();
    const settings = values();
    error.replaceChildren();
    busy(true);
    dialog.focus(); // keeps Escape inside the dialog while every control is disabled
    try {
      const response = await api.saveSettings(settings);
      apply(response);
      if (state.only?.pattern) state.only = null; // its threads may no longer match
      dialog.close(); // first, so that focus returns to the Options button before the rail is rebuilt
      render();
    } catch (e) {
      busy(false);
      const text = `The options were not saved: ${e}`;
      if (!dialog.open) return ((state.message = { kind: "error", text }), render());
      fail(text);
      save.focus();
    }
  }

  // Braces matter: an on* handler that returns false cancels the event.
  dialog.oncancel = (e) => {
    if (saving) e.preventDefault();
  };
  dialog.onkeydown = (e) => {
    if (saving && e.key === "Escape") e.preventDefault();
  };
  fill(dialog, h("h2", { id: "options-title" }, "Options"), h("form", { onsubmit: submit }, h("div.body", null, fields), h("footer", null, error, h("div.actions", null, cancel, save))));
  dialog.showModal();
  dialog.querySelector(".body").scrollTop = 0;
}
