pub mod application;
pub mod commands;
pub mod domain;
pub mod infrastructure;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(application::AppState::default())
        .invoke_handler(tauri::generate_handler![
            commands::create_project,
            commands::open_project,
            commands::get_project_info,
            commands::close_project,
            commands::update_site_title,
            commands::save_source_index,
            commands::list_source_indexes,
            commands::delete_source_index,
            commands::preview_source_links,
            commands::download_sources,
            commands::ingest_sources,
            commands::download_and_ingest,
            commands::list_source_documents,
            commands::list_threads,
            commands::reorder_threads,
            commands::list_posts,
            commands::list_episodes,
            commands::create_episode,
            commands::update_episode,
            commands::delete_episode,
            commands::reorder_episodes,
            commands::create_episode_range,
            commands::add_episode_source_post,
            commands::delete_episode_post,
            commands::list_episode_posts,
            commands::reorder_episode_posts,
            commands::update_episode_post,
            commands::bulk_update_episode_posts,
            commands::scan_legacy_project,
            commands::import_legacy_project,
            commands::build_site,
            commands::preview_site,
            commands::published_site_path,
            commands::export_episodes_json,
            commands::import_episodes_json,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
