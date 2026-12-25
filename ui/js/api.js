// The only place that talks to the Rust side.
const { invoke } = window.__TAURI__.core;

export const startup = () => invoke("startup");
export const openDialog = () => invoke("open_dialog");
export const openPaths = (paths) => invoke("open_paths", { paths });
export const closeDump = (id) => invoke("close_dump", { id });
export const thread = (id, index) => invoke("thread", { id, index });
export const search = (id, query) => invoke("search", { id, query });
export const compare = (ids) => invoke("compare", { ids });
export const flame = (id, threads = null) => invoke("flame", { id, threads });
export const exportReport = (ids, format = "html") => invoke("export_report", { ids, format });
export const saveSettings = (settings) => invoke("save_settings", { settings });
export const pickFolder = () => invoke("pick_folder");

export function onDrag({ enter, leave, drop }) {
  const { listen } = window.__TAURI__.event;
  listen("tauri://drag-enter", enter);
  listen("tauri://drag-leave", leave);
  listen("tauri://drag-drop", (e) => drop(e.payload.paths));
}
