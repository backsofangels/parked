#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use dump_core::report::report;
use dump_core::session::{Failure, Session};
use serde::Serialize;
use std::sync::{Mutex, MutexGuard};
use tauri::ipc::Response;
use tauri::{State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

#[derive(Default)]
struct App(Mutex<Session>);

impl App {
    fn session(&self) -> MutexGuard<'_, Session> {
        // Parsing never leaves a session half changed, so a poisoned lock is still usable.
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[derive(Serialize)]
struct Opened<T> {
    dumps: T,
    failures: Vec<Failure>,
}

fn json(value: &impl Serialize) -> Result<Response, String> {
    serde_json::to_string(value).map(Response::new).map_err(|e| e.to_string())
}

fn open(app: &App, paths: &[String]) -> Result<Response, String> {
    let mut session = app.session();
    let failures = session.open(paths);
    json(&Opened { dumps: session.dumps(), failures })
}

/// Opens the files given on the command line.
#[tauri::command(async)]
fn startup(app: State<App>) -> Result<Response, String> {
    open(&app, &std::env::args().skip(1).collect::<Vec<_>>())
}

#[tauri::command(async)]
fn open_paths(app: State<App>, paths: Vec<String>) -> Result<Response, String> {
    open(&app, &paths)
}

#[tauri::command(async)]
fn open_dialog(window: WebviewWindow, app: State<App>) -> Result<Response, String> {
    let picked = window.dialog().file().set_parent(&window).set_title("Open thread dumps").blocking_pick_files().unwrap_or_default();
    open(&app, &picked.iter().map(|f| f.to_string()).collect::<Vec<_>>())
}

#[tauri::command(async)]
fn close_dump(app: State<App>, id: usize) -> Result<Response, String> {
    app.session().close(id);
    open(&app, &[])
}

#[tauri::command(async)]
fn thread(app: State<App>, id: usize, index: usize) -> Result<Response, String> {
    json(&app.session().thread(id, index))
}

#[tauri::command(async)]
fn search(app: State<App>, id: usize, query: String) -> Vec<usize> {
    app.session().search(id, &query)
}

#[tauri::command(async)]
fn compare(app: State<App>, ids: Vec<usize>) -> Result<Response, String> {
    json(&app.session().compare(&ids))
}

/// Asks where to save the report and returns the path, or nothing when cancelled.
#[tauri::command(async)]
fn export_report(window: WebviewWindow, app: State<App>, ids: Vec<usize>) -> Result<Option<String>, String> {
    let picked = window.dialog().file().set_parent(&window).set_title("Save report").set_file_name("thread-dump-report.html").add_filter("HTML", &["html"]).blocking_save_file();
    let Some(file) = picked else { return Ok(None) };
    let path = file.into_path().map_err(|e| e.to_string())?;
    let html = report(&app.session().selection(&ids));
    std::fs::write(&path, html).map_err(|e| e.to_string())?;
    Ok(Some(path.display().to_string()))
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(App::default())
        .invoke_handler(tauri::generate_handler![startup, open_paths, open_dialog, close_dump, thread, search, compare, export_report])
        .run(tauri::generate_context!())
        .expect("the application window could not be created");
}
