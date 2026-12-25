#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use dump_core::export;
use dump_core::report::report;
use dump_core::session::{Failure, Session};
use dump_core::settings::{Settings, Theme};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use tauri::ipc::Response;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder};

#[derive(Default)]
struct App {
    session: Mutex<Session>,
    /// The settings file exists but could not be read or set aside, so nothing may replace it.
    keep_settings_file: AtomicBool,
}

impl App {
    fn session(&self) -> MutexGuard<'_, Session> {
        // Parsing never leaves a session half changed, so a poisoned lock is still usable.
        self.session.lock().unwrap_or_else(|e| e.into_inner())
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

fn settings_failure(path: &Path, message: String) -> Failure {
    Failure { path: path.display().to_string(), message, settings: true }
}

/// A missing file means the defaults. A file with bad content is renamed, with the defaults in
/// its place. `Err`: the file is still there and must not be replaced.
fn load_settings(folder: &Path) -> Result<(Settings, Option<Failure>), Failure> {
    let path = folder.join(SETTINGS);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((Settings::default(), None)),
        Err(e) => return Err(settings_failure(&path, format!("Cannot read the settings, so the defaults apply: {e}. Saving is off until Parked can read the file: restart it to try again."))),
    };
    // `decode` accepts the byte order mark that some editors add.
    let parsed = serde_json::from_str::<Settings>(&dump_core::decode(&bytes)).map_err(|e| e.to_string()).and_then(Settings::checked);
    let e = match parsed {
        Ok(settings) => return Ok((settings, None)),
        Err(e) => e,
    };
    let message = format!("Cannot use the settings, so the defaults apply: {}.", e.trim_end_matches('.'));
    match set_aside(&path) {
        Ok(bad) => Ok((Settings::default(), Some(settings_failure(&path, format!("{message} The file is now {}.", bad.display()))))),
        Err(e) => Err(settings_failure(&path, format!("{message} It could not be renamed ({e}), so saving is off."))),
    }
}

/// Renames to `settings.json.bad`, or `.bad.1` and so on: an earlier backup is never replaced.
fn set_aside(path: &Path) -> std::io::Result<PathBuf> {
    for n in 0..1000 {
        let suffix = if n == 0 { "bad".to_string() } else { format!("bad.{n}") };
        let bad = path.with_extension(format!("json.{suffix}"));
        if !bad.try_exists()? {
            std::fs::rename(path, &bad)?;
            return Ok(bad);
        }
    }
    Err(std::io::Error::other("too many earlier backups"))
}

/// Puts the settings of the folder into the session and returns what went wrong.
fn read_settings(app: &App, session: &mut Session, folder: &Path) -> Option<Failure> {
    let (settings, problem, keep) = match load_settings(folder) {
        Ok((settings, problem)) => (settings, problem, false),
        Err(problem) => (Settings::default(), Some(problem), true),
    };
    session.settings = settings;
    app.keep_settings_file.store(keep, Ordering::Relaxed);
    problem
}

fn store_settings(app: &App, folder: &Path, settings: Settings) -> Result<Response, String> {
    // Held while writing, so that two saves do not share the temporary file.
    let mut session = app.session();
    if app.keep_settings_file.load(Ordering::Relaxed) {
        return Err(format!("{} could not be read, so it is not replaced. Restart Parked to try again.", folder.join(SETTINGS).display()));
    }
    write_settings(folder, &settings)?;
    session.settings = settings;
    opened(&session, Vec::new())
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

/// `None` follows the operating system.
fn set_theme(handle: &AppHandle, theme: Theme) {
    handle.set_theme(match theme {
        Theme::System => None,
        Theme::Light => Some(tauri::Theme::Light),
        Theme::Dark => Some(tauri::Theme::Dark),
    });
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
        Ok(folder) => read_settings(&app, &mut session, &folder),
        Err(e) => Some(settings_failure(Path::new(SETTINGS), format!("Cannot find the settings folder: {e}"))),
    };
    let mut failures = session.open(&std::env::args().skip(1).collect::<Vec<_>>());
    failures.extend(problem);
    set_theme(&handle, session.settings.theme);
    opened(&session, failures)
}

#[tauri::command(async)]
fn save_settings(handle: AppHandle, app: State<App>, settings: Settings) -> Result<Response, String> {
    let settings = settings.checked()?;
    let folder = handle.path().app_config_dir().map_err(|e| e.to_string())?;
    let theme = settings.theme;
    let response = store_settings(&app, &folder, settings)?;
    set_theme(&handle, theme);
    Ok(response)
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

#[tauri::command(async)]
fn flame(app: State<App>, id: usize, threads: Option<Vec<usize>>) -> Result<Response, String> {
    json(&app.session().flame(id, threads.as_deref()))
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum ExportFormat {
    Html,
    Csv,
    Json,
}

/// Asks where to save the report and returns the path, or nothing when cancelled.
#[tauri::command(async)]
fn export_report(window: WebviewWindow, app: State<App>, ids: Vec<usize>, format: ExportFormat) -> Result<Option<String>, String> {
    let (name, extension) = match format {
        ExportFormat::Html => ("HTML", "html"),
        ExportFormat::Csv => ("CSV", "csv"),
        ExportFormat::Json => ("JSON", "json"),
    };
    let picked = window.dialog().file().set_parent(&window).set_title("Save report").set_file_name(format!("thread-dump-report.{extension}")).add_filter(name, &[extension]).blocking_save_file();
    let Some(file) = picked else { return Ok(None) };
    let path = file.into_path().map_err(|e| e.to_string())?;
    let content = {
        let session = app.session();
        let dumps = session.selection(&ids);
        match format {
            ExportFormat::Html => report(&dumps),
            ExportFormat::Csv => export::csv(&dumps),
            ExportFormat::Json => export::json(&dumps)?,
        }
    };
    std::fs::write(&path, content).map_err(|e| e.to_string())?;
    Ok(Some(path.display().to_string()))
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(App::default())
        .invoke_handler(tauri::generate_handler![startup, save_settings, pick_folder, open_paths, open_dialog, close_dump, thread, search, compare, flame, export_report])
        .run(tauri::generate_context!())
        .expect("the application window could not be created");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("parked-{name}-{}", std::process::id()))
    }

    #[test]
    fn settings_survive_a_save_and_every_broken_file_is_kept() {
        let folder = folder("settings");
        let (settings, problem) = load_settings(&folder).ok().unwrap();
        assert!(settings == Settings::default() && problem.is_none(), "no file yet");

        let saved = Settings { directory: Some("C:\\dumps".into()), ..Settings::default() };
        write_settings(&folder, &saved).unwrap();
        write_settings(&folder, &saved).unwrap(); // replaces the file
        assert!(load_settings(&folder).ok().unwrap().0 == saved);

        let broken = ["{ not json", r#"{"colors":{"blocked":"red"}}"#, r#"{"patterns":[{"frames":"a"}]}"#];
        for text in broken {
            std::fs::write(folder.join(SETTINGS), text).unwrap();
            let (settings, problem) = load_settings(&folder).ok().unwrap();
            let problem = problem.unwrap();
            assert!(settings == Settings::default() && problem.settings, "{text}");
            assert!(!problem.message.contains(".."), "{}", problem.message);
            assert!(!folder.join(SETTINGS).exists());
        }
        for (name, text) in ["settings.json.bad", "settings.json.bad.1", "settings.json.bad.2"].iter().zip(broken) {
            assert_eq!(std::fs::read_to_string(folder.join(name)).unwrap(), text);
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn an_unreadable_settings_file_is_left_alone() {
        let folder = folder("unreadable");
        // A directory in place of the file: reading fails, and not with NotFound.
        std::fs::create_dir_all(folder.join(SETTINGS)).unwrap();
        let app = App::default();
        let problem = read_settings(&app, &mut app.session(), &folder).unwrap();
        assert!(problem.settings);
        assert!(store_settings(&app, &folder, Settings::default()).is_err());
        assert!(folder.join(SETTINGS).is_dir() && !folder.join("settings.json.bad").exists());

        std::fs::remove_dir(folder.join(SETTINGS)).unwrap();
        assert!(read_settings(&app, &mut app.session(), &folder).is_none());
        assert!(store_settings(&app, &folder, Settings::default()).is_ok());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
