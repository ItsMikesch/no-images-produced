#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod browser;
mod db;
mod pdf_notice;
mod scan;
mod urls;

use std::sync::Mutex;
use tauri::{Manager, State};

struct Workspace {
    db: Mutex<rusqlite::Connection>,
    scan: tokio::sync::Mutex<()>,
}

impl Workspace {
    fn db(&self) -> Result<std::sync::MutexGuard<'_, rusqlite::Connection>, String> {
        self.db
            .lock()
            .map_err(|_| "Database is unavailable.".into())
    }
}

#[tauri::command]
async fn sync_panes(
    app: tauri::AppHandle,
    browser: Option<browser::PaneBounds>,
    preview: Option<browser::PaneBounds>,
    preview_url: Option<String>,
    change_preview: bool,
) -> Result<(), String> {
    browser::sync_panes(
        &app,
        browser,
        preview,
        preview_url.as_deref(),
        change_preview,
    )
}

#[tauri::command]
async fn browser_navigation(app: tauri::AppHandle, action: String) -> Result<(), String> {
    browser::navigate(&app, &action)
}

#[tauri::command]
async fn import_page(
    app: tauri::AppHandle,
    state: State<'_, Workspace>,
) -> Result<db::Import, String> {
    let links = browser::page_links(&app).await?;
    let mut conn = state.db()?;
    db::import(&mut conn, links, "DOJ browser page")
}

#[tauri::command]
fn import_text(state: State<'_, Workspace>, text: String) -> Result<db::Import, String> {
    if text.len() > 4_000_000 {
        return Err("Import up to 4 MB of link text at a time.".into());
    }
    let mut conn = state.db()?;
    db::import(&mut conn, urls::extract(&text), "Pasted or uploaded links")
}

#[tauri::command]
fn load_library(state: State<'_, Workspace>) -> Result<db::Library, String> {
    let conn = state.db()?;
    db::load(&conn)
}

#[tauri::command]
fn set_pdf_favorite(state: State<'_, Workspace>, id: i64, favorite: bool) -> Result<(), String> {
    let conn = state.db()?;
    db::set_pdf_favorite(&conn, id, favorite)
}

#[tauri::command]
fn set_pdf_verified(state: State<'_, Workspace>, id: i64, verified: bool) -> Result<(), String> {
    let conn = state.db()?;
    db::set_pdf_verified(&conn, id, verified)
}

#[tauri::command]
fn save_summary(state: State<'_, Workspace>, id: i64, summary: String) -> Result<(), String> {
    let conn = state.db()?;
    db::save_summary(&conn, id, &summary)
}

#[tauri::command]
fn get_extension_groups() -> std::collections::BTreeMap<&'static str, &'static [&'static str]> {
    scan::extension_groups()
}

#[tauri::command]
async fn scan_record(
    app: tauri::AppHandle,
    state: State<'_, Workspace>,
    id: i64,
    groups: Vec<String>,
    custom_extensions: Option<scan::CustomExtensions>,
    first_hit: bool,
    progress: tauri::ipc::Channel<scan::Progress>,
) -> Result<(), String> {
    let _scan = state
        .scan
        .try_lock()
        .map_err(|_| "A scan is already running.")?;
    let extensions = scan::extensions(&groups, &custom_extensions.unwrap_or_default())?;
    let source = {
        let conn = state.db()?;
        db::source_for_scan(&conn, id)?
    };
    let (run, attempts) = scan::run(&app, &source, extensions, first_hit, progress).await;
    let mut conn = state.db()?;
    db::save_scan(&mut conn, id, run, &attempts)
}

#[tauri::command]
async fn open_record_link(app: tauri::AppHandle, url: String) -> Result<(), String> {
    browser::open_file(&app, urls::file_url(&url).ok_or("Invalid DOJ file link.")?)
}

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let conn = db::connect(&dir.join("research.sqlite3"))?;
            app.manage(Workspace {
                db: Mutex::new(conn),
                scan: tokio::sync::Mutex::new(()),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            sync_panes,
            browser_navigation,
            import_page,
            import_text,
            load_library,
            save_summary,
            set_pdf_verified,
            set_pdf_favorite,
            scan_record,
            get_extension_groups,
            open_record_link
        ])
        .run(tauri::generate_context!())
        .expect("could not run No Images Produced");
}
