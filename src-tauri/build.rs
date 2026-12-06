fn main() {
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "sync_panes",
            "browser_navigation",
            "import_page",
            "import_text",
            "load_library",
            "save_summary",
            "set_pdf_verified",
            "set_pdf_favorite",
            "scan_record",
            "get_extension_groups",
            "open_record_link",
        ]),
    ))
    .expect("failed to build Tauri application");
}
