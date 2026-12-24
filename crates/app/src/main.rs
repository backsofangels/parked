#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use dump_core::report::report;
use dump_core::session::{Failure, Session};
use dump_core::settings::Settings;
use serde::Serialize;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use tauri::ipc::Response;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder};

#[derive(Default)]
struct App(Mutex<Session>);

impl App {
    fn session(&self) -> MutexGuard<'_, Session> {
        // Parsing never leaves a session half changed, so a poisoned lock is still usable.
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[derive(Serialize)]
struct Opened<'a, T> {
    settings: &'a Settings,
    dumps: T,
    failures: Vec<Failure>,
}

fn json(value: &impl Serialize) -> Result<Response, String> {
    serde_json::to_string(value).map(Response::new).map_err(|e| e.to_string())
}

fn opened(session: &Session, failures: Vec<Failure>) -> Result<Response, String> {
    json(&Opened { settings: &session.settings, dumps: session.dumps(), failures })
}

fn open(app: &App, paths: &[String]) -> Result<Response, String> {
    let mut session = app.session();
    let failures = session.open(paths);
    opened(&session, failures)
}

const SETTINGS: &str = "settings.json";

/// A missing file means the defaults. A file that cannot be used is set aside, never overwritten.
fn load_settings(folder: &Path) -> (Settings, Option<Failure>) {
    let path = folder.join(SETTINGS);
    let read = match std::fs::read(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Settings::default(), None),
        Err(e) => Err(e.to_string()),
        // `decode` accepts the byte order mark that some editors add.
        Ok(bytes) => serde_json::from_str::<Settings>(&dump_core::decode(&bytes)).map_err(|e| e.to_string()).and_then(Settings::checked),
    };
    match read {
        Ok(settings) => (settings, None),
        Err(e) => {
            let bad = folder.join("settings.json.bad");
            let kept = match std::fs::rename(&path, &bad) {
                Ok(()) => format!("The file is now {}.", bad.display()),
                Err(e) => format!("It could not be renamed ({e}): copy it before you save settings, which replaces it."),
            };
            let message = format!("Cannot use the settings, so the defaults apply: {e}. {kept}");
            (Settings::default(), Some(Failure { path: path.display().to_string(), message }))
        }
    }
}

/// Writes beside the file and renames, so that a failed write leaves the old settings.
fn write_settings(folder: &Path, settings: &Settings) -> Result<(), String> {
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    let temporary = folder.join("settings.json.tmp");
    std::fs::create_dir_all(folder)
        .and_then(|()| std::fs::write(&temporary, text))
        .and_then(|()| std::fs::rename(&temporary, folder.join(SETTINGS)))
        .map_err(|e| format!("Cannot save the settings: {e}"))
}

/// Starts the dialog in the user's directory, if it is still there.
fn start_in<R: tauri::Runtime>(dialog: FileDialogBuilder<R>, app: &App) -> FileDialogBuilder<R> {
    // The lock is released at the end of this statement, before any dialog blocks.
    let directory = app.session().settings.directory.clone();
    match directory.filter(|d| Path::new(d).is_dir()) {
        Some(d) => dialog.set_directory(d),
        None => dialog,
    }
}

/// Loads the settings and opens the files given on the command line.
#[tauri::command(async)]
fn startup(handle: AppHandle, app: State<App>) -> Result<Response, String> {
    let mut session = app.session();
    let problem = match handle.path().app_config_dir() {
        Ok(folder) => {
            let (settings, problem) = load_settings(&folder);
            session.settings = settings;
            problem
        }
        Err(e) => Some(Failure { path: SETTINGS.into(), message: format!("Cannot find the settings folder: {e}") }),
    };
    let mut failures = session.open(&std::env::args().skip(1).collect::<Vec<_>>());
    failures.extend(problem);
    opened(&session, failures)
}

#[tauri::command(async)]
fn save_settings(handle: AppHandle, app: State<App>, settings: Settings) -> Result<Response, String> {
    let settings = settings.checked()?;
    let folder = handle.path().app_config_dir().map_err(|e| e.to_string())?;
    // Held while writing, so that two saves do not share the temporary file.
    let mut session = app.session();
    write_settings(&folder, &settings)?;
    session.settings = settings;
    opened(&session, Vec::new())
}

#[tauri::command(async)]
fn pick_folder(window: WebviewWindow, app: State<App>) -> Option<String> {
    let dialog = window.dialog().file().set_parent(&window).set_title("Choose a folder");
    start_in(dialog, &app).blocking_pick_folder().map(|f| f.to_string())
}

#[tauri::command(async)]
fn open_paths(app: State<App>, paths: Vec<String>) -> Result<Response, String> {
    open(&app, &paths)
}

#[tauri::command(async)]
fn open_dialog(window: WebviewWindow, app: State<App>) -> Result<Response, String> {
    let dialog = window.dialog().file().set_parent(&window).set_title("Open thread dumps");
    let picked = start_in(dialog, &app).blocking_pick_files().unwrap_or_default();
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
        .invoke_handler(tauri::generate_handler![startup, save_settings, pick_folder, open_paths, open_dialog, close_dump, thread, search, compare, export_report])
        .run(tauri::generate_context!())
        .expect("the application window could not be created");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_save_and_a_broken_file_is_kept() {
        let folder = std::env::temp_dir().join(format!("parked-settings-{}", std::process::id()));
        let (settings, problem) = load_settings(&folder);
        assert!(settings == Settings::default() && problem.is_none(), "no file yet");

        let saved = Settings { directory: Some("C:\\dumps".into()), ..Settings::default() };
        write_settings(&folder, &saved).unwrap();
        write_settings(&folder, &saved).unwrap(); // replaces the file
        assert!(load_settings(&folder).0 == saved);

        for broken in ["{ not json", r#"{"colors":{"blocked":"red"}}"#] {
            std::fs::write(folder.join(SETTINGS), broken).unwrap();
            let (settings, problem) = load_settings(&folder);
            assert!(settings == Settings::default() && problem.is_some(), "{broken}");
            assert!(!folder.join(SETTINGS).exists());
            assert_eq!(std::fs::read_to_string(folder.join("settings.json.bad")).unwrap(), broken);
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}
