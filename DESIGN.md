---
name: Parked
description: A triage tag for Java thread dumps, with every thread sorted by severity.
colors:
  shell: "#14305c"
  shell-raised: "#21457d"
  shell-text: "#c9d6ec"
  pen: "#1b4591"
  selected: "#dae6f8"
  tint: "#f0f4fa"
  deadlocked: "#17181a"
  blocked: "#c81e26"
  waiting: "#f5b700"
  runnable: "#1a7a42"
  internal: "#dfe5ee"
  track: "#dfe5ee"
  ink: "#17181a"
  muted: "#4d586b"
  card: "#ffffff"
  line: "#cfd8e6"
  control-line: "#7389ad"
  action: "#14305c"
  unknown: "#9aa6ba"
  unknown-hover: "#8793a8"
  line-soft: "#e6ebf3"
  scrollbar: "#9fb0ca"
  ring: "transparent"
  white: "#ffffff"
  print-ink: "#17181a"
  dark-ink: "#e6ebf4"
  dark-muted: "#a6b2c8"
  dark-pen: "#8fb8ff"
  dark-action: "#cfe0ff"
  dark-card: "#121823"
  dark-tint: "#1a2231"
  dark-selected: "#243654"
  dark-line: "#2e394d"
  dark-line-soft: "#232c3d"
  dark-control-line: "#66789a"
  dark-scrollbar: "#4a5b7d"
  dark-track: "#2e394d"
  dark-ring: "#7c8db0"
typography:
  display:
    fontFamily: "Atkinson Hyperlegible Next, Segoe UI, sans-serif"
    fontSize: "30px"
    fontWeight: 700
    lineHeight: 1.1
    fontFeature: "tnum"
  headline:
    fontFamily: "Atkinson Hyperlegible Next, Segoe UI, sans-serif"
    fontSize: "24px"
    fontWeight: 700
    lineHeight: 1.25
  title:
    fontFamily: "Atkinson Hyperlegible Next, Segoe UI, sans-serif"
    fontSize: "18px"
    fontWeight: 700
    lineHeight: 1.25
  body:
    fontFamily: "Atkinson Hyperlegible Next, Segoe UI, sans-serif"
    fontSize: "15px"
    fontWeight: 400
    lineHeight: 1.45
  label:
    fontFamily: "Atkinson Hyperlegible Next, Segoe UI, sans-serif"
    fontSize: "13px"
    fontWeight: 600
    lineHeight: 1.45
  value:
    fontFamily: "Atkinson Hyperlegible Mono, Consolas, monospace"
    fontSize: "13.5px"
    fontWeight: 400
rounded:
  link: "2px"
  tag: "3px"
  control: "4px"
spacing:
  xs: "4px"
  sm: "8px"
  md: "12px"
  lg: "16px"
  gutter: "28px"
components:
  button:
    backgroundColor: "{colors.card}"
    textColor: "{colors.action}"
    rounded: "{rounded.control}"
    padding: "3px 12px"
  button-hover:
    backgroundColor: "{colors.tint}"
  button-active:
    backgroundColor: "{colors.selected}"
  button-rail-primary:
    backgroundColor: "{colors.white}"
    textColor: "{colors.shell}"
    rounded: "{rounded.control}"
    height: "38px"
  button-rail-quiet:
    backgroundColor: "{colors.shell}"
    textColor: "{colors.white}"
    rounded: "{rounded.control}"
  switch-pressed:
    backgroundColor: "{colors.action}"
    textColor: "{colors.card}"
  search-field:
    backgroundColor: "{colors.card}"
    textColor: "{colors.ink}"
    rounded: "{rounded.control}"
    height: "34px"
    padding: "0 10px 0 34px"
  filter-chip:
    backgroundColor: "{colors.selected}"
    textColor: "{colors.action}"
    rounded: "{rounded.control}"
  tab:
    textColor: "{colors.muted}"
    height: "52px"
    padding: "0 10px"
  tab-current:
    textColor: "{colors.action}"
  tag-deadlocked:
    backgroundColor: "{colors.deadlocked}"
    textColor: "{colors.white}"
    typography: "{typography.label}"
    rounded: "{rounded.tag}"
    padding: "1px 8px"
  tag-blocked:
    backgroundColor: "{colors.blocked}"
    textColor: "{colors.white}"
    typography: "{typography.label}"
    rounded: "{rounded.tag}"
    padding: "1px 8px"
  tag-waiting:
    backgroundColor: "{colors.waiting}"
    textColor: "{colors.print-ink}"
    typography: "{typography.label}"
    rounded: "{rounded.tag}"
    padding: "1px 8px"
  tag-runnable:
    backgroundColor: "{colors.runnable}"
    textColor: "{colors.white}"
    typography: "{typography.label}"
    rounded: "{rounded.tag}"
    padding: "1px 8px"
  tag-unknown:
    backgroundColor: "{colors.unknown}"
    textColor: "{colors.print-ink}"
    typography: "{typography.label}"
    rounded: "{rounded.tag}"
    padding: "1px 8px"
  tag-internal:
    backgroundColor: "{colors.internal}"
    textColor: "{colors.print-ink}"
    typography: "{typography.label}"
    rounded: "{rounded.tag}"
    padding: "1px 8px"
  strip-band:
    height: "80px"
    padding: "0 16px"
  dump-card:
    backgroundColor: "{colors.shell-raised}"
    textColor: "{colors.white}"
    rounded: "{rounded.control}"
    padding: "10px 12px"
  dump-card-current:
    backgroundColor: "{colors.card}"
    textColor: "{colors.action}"
  table-row:
    backgroundColor: "{colors.card}"
    height: "32px"
    padding: "0 8px"
  table-row-hover:
    backgroundColor: "{colors.tint}"
  table-row-selected:
    backgroundColor: "{colors.selected}"
---

# Design System: Parked

## Overview

**Creative North Star: "The Triage Tag"**

A triage tag is the card tied to a casualty. It has solid colour bands, and the bands are torn off to show how urgent the case is. Parked treats threads the same way. Every thread arrives sorted by severity, and the severity bands are the loudest thing in the window.

Everything around the bands stays quiet. A deep blue shell holds the open dumps. The rest is card (white, or near-black blue in the dark theme), printed labels, and thin lines. The layout is dense, because a dump can hold thousands of threads, and the text is chosen so that similar characters are easy to tell apart.

There are two surfaces. The desktop window is the main one. The exported HTML report uses the same colours, tags, and type roles in a plain, printable page.

**Key Characteristics:**
- Solid severity bands on the card, inside a deep blue shell, in a light and a dark theme.
- Blue for everything the user can act on or has selected.
- Values from a dump in blue monospace text, like pen on a printed form.
- One signature element: a perforated strip that tears to filter.
- Flat surfaces, thin lines, dense rows, and figures that line up.

## Colors

Four strong severity colours and two neutral ones sit on a light or a dark card, held by one family of blues. Hex values in the prose and token names without `dark-` are the light theme.

### Primary
- **Ambulance Blue** (`shell`): the fill of the rail. It does not change with the theme.
- **Action Blue** (`action`): the text of buttons, the current tab and its underline, the pressed side of a switch, lock lines, and the top line of the inspector when it sits below. In the light theme it equals `shell`; in the dark theme it is pale.
- **Raised Shell** (`shell-raised`): a dump card in the rail that is not the current one. **Shell Text** (`shell-text`) is the secondary text on it.
- **Pen Blue** (`pen`): dump values, links to threads, expandable labels, focus rings, and the fill of memory bars.
- **Selected Blue** (`selected`): the selected row, the active filter chip, and lock lines inside a stack.
- **Pale Tint** (`tint`): hover, table headers, notices, and blocks of raw text.

### Secondary
These are the severity colours, from worst to least urgent.
- **Deadlocked Black** (`deadlocked`): threads that wait for each other in a circle. White text.
- **Blocked Red** (`blocked`): threads that need a lock another thread holds. White text.
- **Waiting Yellow** (`waiting`): threads that wait for work, a signal, or a timer. Dark text (`print-ink`), never white.
- **Runnable Green** (`runnable`): threads that run or are ready to run. White text.
- **Unknown Slate** (`unknown`): threads whose dump gives no state and whose frames prove no wait. Neutral, so it raises no alarm. Dark text (`print-ink`), hover `unknown-hover`. It ranks after Runnable. Its class is `.unknown`, with `--unknown`, `--on-unknown`, `--unknown-hover` and a `button.unknown:hover:enabled` rule like the others.

### Neutral
- **No-Stack Grey** (`internal`): threads without a Java stack. It is the last band, but it is not a severity alarm. The empty part of a memory bar has the same default colour but its own token (`track`), so an override never changes it.
- **Ink** (`ink`): body text, headings, and printed labels. It has the same value as Deadlocked Black; the difference is use.
- **Muted Slate** (`muted`): secondary text, field labels, table headers, and JDK frames in a stack.
- **Card** (`card`): the main background. It flips with the theme, so it is never used as fixed white text.
- **White** (`white`) and **Print Ink** (`print-ink`): fixed text colours on fills that do not change with the theme (the rail and the severity fills).
- **Hairline** (`line`): dividers between rows, sections, and panels.
- **Control Line** (`control-line`): the edge of buttons and the search field, 3.6:1 on white and 4:1 on the dark card.
- **Soft Line** (`line-soft`): the line under a virtual table row.
- **Scrollbar** (`scrollbar`): the thumb in the main area. The rail keeps its own.
- **Ring** (`ring`): a 1px inset edge on severity fills. Transparent in light, visible in dark.

### User Colours
The six severity colours above are defaults, and the user can replace any of them in Options. Text on a custom colour is white when the contrast is at least 4.5:1, and black otherwise. Hover moves 15% away from the text colour. Each severity has three CSS properties that change together: the fill, `--on-*` for text, and `--*-hover`. The exported report keeps the default colours.

### Dark Theme

The token `dark-x` is the value of `--x` under `:root[data-theme="dark"]`. That is the only dark block in the stylesheet: it sets these properties and `color-scheme: dark` (the default is `color-scheme: light`). No component has a dark selector of its own; a component that needs to differ reads a token.

`--shell`, `--shell-raised`, `--shell-text`, every severity fill, its `--on-*` and its `--*-hover` are the same in both themes. So `--on-waiting`, `--on-internal` and `--on-unknown` are the literal `#17181a`, not `var(--ink)`. All other defaults stay plain 6-digit hex, except `--ring`.

Contrast in dark, text on `card` / `tint` / `selected`: ink 14.9 / 13.3 / 10.1, muted 8.3 / 7.5 / 5.7, pen 8.9 / 8.0 / 6.1, action 13.4 / 12.0 / 9.1. Keep every new text pair at 4.5:1 or more.

Where the light theme used a fixed colour:

| Place | Value in both themes |
|---|---|
| `::selection` | `background: var(--pen); color: var(--card)` |
| `.switch [aria-pressed="true"]` | `background` and `border-color: var(--action)`, `color: var(--card)` (`--shell` on the dark card would nearly vanish) |
| `#rail li.current` | `background: var(--card); color: var(--action); box-shadow: inset 0 0 0 2px var(--ring)` |
| `#rail .primary` | `#fff` with `#14305c` text; hover `#f0f4fa`, pressed `#dae6f8`. Literal, because the rail does not change |
| `.legend` half-holes, the gap in `.history [aria-current]` | `var(--card)` |
| `.table td` bottom line | `var(--line-soft)` |
| `body` scrollbar | `var(--scrollbar)` |
| `#tabs` hover and current, `.table th button:hover`, `.stack .lock`, `#inspector` top line | `var(--action)` |

The ring is `box-shadow: inset 0 0 0 1px var(--ring)` on `.tag`, `.band:enabled`, `.node > span`, `.legend dt` and `.history button`. Without it Deadlocked Black is lost on the dark card, and so can a user's colour be. Three cases:
- `.band:disabled` keeps its `var(--line)` hairline instead.
- `.history [aria-current]` lists both: `inset 0 0 0 1px var(--ring), 0 3px var(--card), 0 6px var(--pen)`.
- `.groups .bars i` uses `inset 0 1px var(--ring), inset 0 -1px var(--ring)`, so a narrow segment keeps its colour. `.mini i` has no ring; `.figures .bars i` and `.split i` already have an outline.

The exported report has no dark theme.

### Named Rules
**The Severity Only Rule.** Red, yellow, green, and solid black fills mean thread severity and nothing else. Ink text and ink outlines are allowed, because they are not fills.

**The Blue Acts Rule.** Buttons, selection, focus, and navigation use the blues or white; the flame graph uses blues and neutrals only. The main action in the rail is white, because yellow already means waiting.

**The Error Is Not Red Rule.** An error notice uses an ink border, a warning icon, and clear words. Red would say that a thread is blocked.

**The Named Colour Rule.** A severity colour is explained by a word next to it. Where the colour stands alone, as in the small bars, the same information is available in text nearby or in the thread list.

## Typography

**Display Font:** Atkinson Hyperlegible Next (with Segoe UI)
**Body Font:** Atkinson Hyperlegible Next (with Segoe UI)
**Label/Mono Font:** Atkinson Hyperlegible Mono (with Consolas)

**Character:** Clear and practical. The family was chosen because thread names and addresses depend on telling l, I, 1, O, and 0 apart. The desktop app ships both fonts, so it needs no network.

### Hierarchy
- **Display** (700, 30px, 1.1): the count in each severity band. Only numbers.
- **Headline** (700, 24px, 1.25): the first finding, which is the diagnosis.
- **Title** (700, 18px, 1.25): other findings and section headings. The application name and the thread name in the inspector use 20px.
- **Body** (400, 15px, 1.45): normal text, up to 72 characters per line. Secondary text and field labels use 14px.
- **Label** (600, 13px, 1.45): severity tags and table headers, in sentence case.
- **Value** (400, 13.5px, monospace): values, stacks, commands, and raw dump text. Stack lines use a looser line height (1.75). Summary figures use the same style at 18px.

### Named Rules
**The Pen on Print Rule.** Printed labels are sans in ink or slate. Values read or worked out from a dump, such as addresses, method names, sizes, and times, are monospace in Pen Blue.

**The Underline Opens Rule.** Pen Blue sans text with an underline is a thread you can open. Pen Blue monospace text without an underline is a value to read.

**The Aligned Figures Rule.** Counts, times, and numeric columns use tabular figures. Numeric columns align right.

Known exceptions: thread names in table rows are plain ink, because the whole row is the control. In a stack, application frames are bold ink, JDK and native frames are slate, and lock lines are Action Blue on Selected Blue. When a dump gives no state for a thread, the inspector says "State not given" in the value style.

## Layout

The window is fixed and does not scroll as a whole. A 248px rail on the left lists the open dumps in time order. The main column has 52px tabs, then the severity strip, then the work area. The work area is a flexible list beside a 470px inspector. Each panel scrolls by itself.

The inspector is 380px wide on the Compare view. States, Dumps, Memory, and JVM have no inspector, and their content stops growing at about 1120px. The severity strip appears only on Diagnosis and Threads. The Flame mode of Threads has no inspector.

- **Up to 1240px:** the rail becomes 208px and the inspector 380px.
- **Up to 1020px:** the inspector moves below the list, takes at most 45% of the height, and gets a 2px blue line on top.

The main column uses a 28px side gutter and the inspector uses 24px. Small gaps are 4, 8, 12, and 16px. Table rows are 32px high, and only the visible rows are drawn, so the row height must not change.

The report is a single column, at most 1180px wide with a 28px gutter. Wide tables scroll sideways inside their own box.

## Elevation & Depth

The system is flat. There are no drop shadows. Depth comes from the blue shell against the card, from pale blue tints, and from 1px lines. The few inset shadows in the code only draw lines.

### Named Rules
**The Flat Card Rule.** Separate panels with a tone or a hairline, not with a shadow.

## Shapes

Corners are nearly square, like cut card: 4px for controls and cards, 3px for tags, and 2px for the focus shape of text links. Joined pieces round only their outer corners, as in the strip and the switch.

The perforation is the one special shape. Every inner edge of a band has half-holes cut out of it (2.4px radius, one every 8px). Two bands side by side make a column of whole round holes. When a band is torn off, the two edges move apart and each shows its own half-holes. The outer ends of the strip are straight. The holes are real cut-outs made with masks, so the background shows through.

A dashed outline with struck-through text means that a thread is missing from that dump.

Icons are 24-unit line drawings shown at 18px, with a 1.75 stroke, round ends, and the colour of the nearby text.

## Components

Motion is short: 180ms with an ease-out curve, `cubic-bezier(0.2, 0.8, 0.2, 1)`. It is used only when a state changes. With reduced motion, changes are instant.

### Buttons
Plain and compact.
- **Shape:** 4px corners, 1px edge, at least 30px high, 600 weight.
- **Default:** card with Action Blue text and 3px 12px padding.
- **Hover / Active / Focus:** Pale Tint with a Pen Blue edge on hover, Selected Blue when pressed, and a 2px Pen Blue outline with a 2px gap for keyboard focus. The outline is white on the rail.
- **Rail primary:** "Open dumps" is white, 38px high, and full width.
- **Rail quiet:** "Options", "Export report", "CSV" and "JSON" are an outline on the shell with white text.
- **Disabled:** 55% opacity.

### Switch
Two joined buttons choose between two views of the same data. The active side is an Action Blue fill with card-coloured text.

### Chips
- **Severity tag:** a small solid label with the severity word inside. It is not a control.
- **Filter chip:** Selected Blue with a Pen Blue edge and a close icon. Clicking it removes the filter.
- **Current thread:** a Pen Blue outline with the words "Current thread" beside the state in the inspector. It is not a control.

### User Patterns
Patterns the user names are printed labels: sans, never shortened like method names, and never in severity colours. Diagnosis lists them with a thread count. The thread table has a Pattern column only when the dump has a match.

### Pools
Two plain tables, thread pools and requests in progress, with no severity colours. The first cell of a row is a link that filters Threads to the row's threads. The tab is shown only when the current dump has pools or requests; ten tabs must still fit at 900px.

### State Labels
IDLE, LISTEN, and KEEP-ALIVE mark threads that only wait for work. `virtual`, in lower case because it is a property and not a wait, marks a virtual thread. They are slate text without a fill (`.state-label`), never severity colours. In the thread table the labels sit after the thread name in `.named`, so the table is no wider: `virtual` first, then the waiting label. In the inspector header `virtual` follows the severity tag. It appears only when `virtual === true`; `false` and `null` show nothing, and no label ever says "platform". In the monitor tree, each thread shows its direct and total waiters in slate.

### Cards / Containers
- **Dump card:** time, file name, thread count, and a small severity bar. The current card uses the card colour (with the ring in dark); the others are Raised Shell.
- **Wait-chain card:** 192px wide with an ink outline. The thread link is on top and the lock it holds is on a black base. Arrows with the words "waits for" join the cards.
- **Findings** are not cards. They are plain sections with a hairline between them.

### Inputs / Fields
- **Search:** 34px high, card fill, 4px corners, with a search icon on the left and slate placeholder text.
- **Focus:** the same 2px Pen Blue outline as buttons.
- **Checkbox:** the native control at 16px, coloured Pen Blue, always with a text label.
- **Text field and text area:** the same edge and corners as search, with the label above. Stack frames use the monospace face in ink.
- **Colour:** the native control at 48 by 30px, beside a sample tag and a Reset button.

### Dialog
Options is the only dialog. It is centred, at most 640px wide, with 4px corners, a Control Line edge, a shell-tinted backdrop, and no shadow. The title and the buttons stay in place while the middle scrolls. A save error sits above the buttons with an ink border and a warning icon, and typed text is kept.

**Theme** is the first section: `h3` "Theme", the hint "System follows your operating system.", and three native radios named `theme` (values `system`, `light`, `dark`) in `div.themes` with `role="radiogroup"` and `aria-label="Theme"`, each a `label.check` reading System, Light, Dark. `.themes { display: flex; flex-wrap: wrap; gap: 8px 24px }`. It applies on Save, like every other option, and Save must send `theme`. Autofocus goes to the checked radio.

JavaScript turns the setting into `data-theme="light"` or `"dark"` on `<html>`. While the setting is `system` it follows `matchMedia("(prefers-color-scheme: dark)")`, including later changes. Apply `system` before the first render, so that a dark desktop gets no white flash.

### Navigation
Tabs are text buttons in slate. The current tab is Action Blue with a 3px line below it. Hover shows a pale line. Tabs are disabled until a dump is open.

### Tables
Headers are slate on Pale Tint and stay in view. Rows are 32px with a light line below. Hover uses Pale Tint and selection uses Selected Blue. Arrow keys, Page Up, Page Down, Home, and End move the selection. Long names are cut in the middle, because names in a thread pool differ at the end, and the full name is in the tooltip.

### Compare: CPU used
A column right after Thread, so that it is visible without scrolling sideways: header "CPU used", 232px, `numeric`, sortable, `span.value`. The text is `1.2 s, 12% of a core`: the time used between the first and last compared dump, then its share. The share appears only when `seconds > 0`; a share above zero that rounds to 0 reads `<1% of a core`. A thread without data has an empty cell, never `0 ms`. The column is absent with one dump or when no row has data. Compare keeps its own sort state (not the one of Threads), and passes it to the table only while the column exists.

Above the toolbar, in `dl.numbers`, "Most CPU between dumps" shows the top thread over all rows, even the ones that "Hang suspects only" hides: a `button.thread` with its name, then the time in `span.value`. It picks the thread in the last dump that has it. It is absent with one dump or when no row has CPU data, and stays in Monitors mode otherwise.

### Export Formats
`div.formats` sits under "Export report" in the rail and holds two quiet buttons, "CSV" and "JSON" (`aria-label` "Export as CSV" and "Export as JSON"). `#rail .formats { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; margin-top: -8px }`, so that the three read as one group. Each is `button.quiet`. They appear, are disabled, and follow the ticked dumps exactly as "Export report" does. The CSV tooltip reads "One row per thread and dump". Notices: "CSV saved to {path}", "The CSV file was not saved: {error}", and the same for JSON.

### Flame Graph
The second view of Threads, not a tab. A `.switch` (`role="group"`, `aria-label="Threads as"`) with "List" and "Flame" is the first item of the Threads toolbar. The graph shows the same threads as the list, so the strip, search and group filter all apply.

```
div.flame                 column, fills .fill
  div.flame-info          the chosen frame, one wrapping line
    span.value.flame-name, span.flame-count, button.flame-show, button.flame-reset
  div.flame-plot          scrolls; holds the boxes
    button.flame-box.app | .jdk
  p.flame-note            only when something is left out
```

- **Plot:** `.flame-plot { position: relative; flex: 1; min-height: 0; margin: 0 28px; overflow: auto }`, with no side padding, because percentages of absolute children ignore it. It has `role="group"` and `aria-label="Flame graph. Use the arrow keys to move between frames."`
- **Order:** outermost frame at the top, callees below. Width is the share of the drawn threads. `--x` and `--w` are percentages, `--d` is the depth, set with `vars`.
- **Box:** absolute, `left: var(--x)`, `width: var(--w)`, `top: calc(var(--d) * 23px)`, 22px high, 2px radius, 13px/22px mono, `text-indent: 4px`, `white-space: nowrap`, `overflow: hidden`. Reset the button defaults (`min-height: 0; min-width: 0; padding: 0; border: 0; display: block; text-align: left`). The edge is `inset 0 0 0 1px var(--control-line)`.
- **Label:** `Class.method`, only on boxes 40px or wider. `title` and `aria-label` always give the full method, thread count and share.
- **Fills:** `.app` is `--selected` with `--ink` at 600 weight. `.jdk` is `--tint` with `--muted` at 400. A frame is JDK under the same rule as the stack: `^(java|javax|jdk|sun|com\.sun|com\.ibm|openj9)\.`. No other hues.
- **States:** hover and the chosen frame (`aria-current`) get `inset 0 0 0 2px var(--pen)`. Keyboard focus is the 2px pen outline at offset -2px, above its neighbours.
- **Zoom:** a click makes the frame full width. Its ancestors stay above as full-width boxes with class `.above` (card fill, muted text); clicking one zooms to it. "Zoom out" (`.flame-reset`, shown only when zoomed) returns to the whole graph.
- **Info line:** follows focus and click, not hover, so that its button does not change under the pointer. It reads the full method, then `1,204 threads, 38% of 3,160`, then "Show these threads", which filters and switches to List. Before a choice it reads "Select a frame to see its full name."
- **Keyboard:** one box is in the tab order. Up goes to the caller, Down to the widest callee, Left and Right to the neighbours, Home to the first outermost frame. Enter and Space zoom. Escape zooms out one level.
- **Limits:** at most 3,000 boxes, widest first with ties to the lower depth (ancestors stay connected), none narrower than 2px; redraw when the plot resizes. Notes, as needed: "{n} threads without a Java stack are not drawn.", "{n} rare frames are not included.", "Zoom in to see the frames not drawn."
- **Messages** (`p.empty`): "Drawing the flame graph…"; "No thread matches. Clear the search or put the torn bands back."; "No thread shown has a Java stack."; "The flame graph could not be drawn: {error}".

### Unknown State
Where a number depends on something the dump does not record, write "Not given", not 0: the Runnable count in Dumps when `shows_states` is false, and the lock counts there when `shows_locks` is false. Without locks the Monitors view says "This dump does not record locks." The inspector keeps "State not given" beside the Unknown tag.

### Figures
Three views show numbers with simple bars drawn in CSS. Every bar has its value in text beside it, and every figure is a real table.
- **Dumps:** one row per open dump in time order, so that the same number lines up between dumps. The rail stays a list; it is too narrow to compare. A row opens that dump. Heap use has a memory bar when the maximum is known.
- **States:** one row per state, as Parked groups what the dump says. The bar's length is relative to the largest state (the share column gives the percentage), and it is split by severity, with 2px gaps, the severity colours (including the user's), and the names and counts written below it. The raw state from the dump is beside it.
- **CPU:** the 15 threads with the most CPU time as Pen Blue bars on one scale, then the sum of the others and the total as text. A bar of the sum would flatten the scale. The text says that the time is cumulative and is not usage.

Rows that act have the same hover and selection as table rows, and hold one real button for the keyboard.

### Triage Strip (signature)
- **Bands:** 80px bands in severity order, from Deadlocked to No Java stack. Each shows a large count and the severity name. A band grows with its share of threads, but never gets narrower than its label needs (122px, or 108px in a narrow window). An empty severity stays in place as a card-coloured, disabled band.
- **Sixth band:** Unknown sits between Runnable and No Java stack, and exists only when the dump has such a thread; unlike the others it is not shown empty. When the current dump has none, also drop Unknown from the torn set, or the list is empty with no band to put back. Six bands do not fit 900px at the usual minimums, so up to 1240px use `#strip:has(.unknown) .band { min-width: max-content; padding: 0 10px }`, written after the `.band.internal` rule. Measured at 900px, the six labels with this padding need 533px, plus 50px when all are torn, out of 636px. The rest is room for large counts.
- **Tear:** clicking a band drops it by 12px and opens a 5px gap on each inner side. Nothing else about the band changes, because its edges are already perforated. The list then shows only the threads of the torn bands. Several bands can be torn at once. Clicking again puts a band back.
- **States:** hover uses a slightly darker shade, or a lighter one for black. Focus is an outline inside the band. The pressed state is also given to screen readers.
- **Other uses:** the first-run legend shows the four severities with the same perforation, without the tear. It draws whole card-coloured holes of the same size over the joins. The report shows a flat strip with counts and no perforation.

### Dump Text
Dump text is untrusted. In the app it always goes into the page as text nodes or attribute values set through the DOM, never as markup. The report is built as an HTML string, so every dump value is escaped first.

## Do's and Don'ts

### Do:
- **Do** use the severity order Deadlocked, Blocked, Waiting, Runnable, Unknown, No Java stack everywhere.
- **Do** take colours from tokens, and check every new surface in both themes.
- **Do** write the severity word on every tag and band.
- **Do** use Pen Blue monospace for values from a dump and sans for labels.
- **Do** keep the perforation and the tear for the severity strip and its legend.
- **Do** put dump text in the app through text nodes, and escape it in the report.
- **Do** keep table rows at 32px, because the table draws only the visible rows.
- **Do** say in words when something is unknown or missing.
- **Do** keep the default severity colours the same in the app and in the report.

### Don't:
- **Don't** use red, yellow, green, or a solid black fill for anything except thread severity, including errors, success messages, and buttons.
- **Don't** put white text on Waiting Yellow.
- **Don't** add drop shadows.
- **Don't** animate anything except a change of state.
- **Don't** build markup from dump text.
- **Don't** cut a thread name at the end, because that hides the part that makes it different.
