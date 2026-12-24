// 公开核心模块，供 tests/e2e.rs 集成测试直接驱动 *_in / pipeline 函数。
pub mod commands;
pub mod domain;
pub mod error;
pub mod pipeline;
pub mod validation;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
  tauri::Builder::default()
    .plugin(tauri_plugin_dialog::init())
    .setup(|app| {
      use tauri::Manager;
      let config_dir = app.path().app_config_dir().expect("获取应用配置目录失败");
      app.manage(
        commands::AppState::from_config_dir(config_dir).expect("启动恢复设置与项目列表失败"),
      );
      if cfg!(debug_assertions) {
        app.handle().plugin(
          tauri_plugin_log::Builder::default()
            .level(log::LevelFilter::Info)
            .build(),
        )?;
      }
      Ok(())
    })
    .invoke_handler(tauri::generate_handler![
      commands::create_project,
      commands::create_project_configured,
      commands::list_projects,
      commands::get_project,
      commands::update_project_config,
      commands::get_settings,
      commands::update_settings,
      commands::confirm_migration,
      commands::get_timeline,
      commands::delete_project,
      commands::decode_and_split,
      commands::transcribe_project,
      commands::get_peaks,
      commands::import_reference_lyrics,
      commands::save_timeline,
      commands::package_project
    ])
    .run(tauri::generate_context!())
    .expect("error while running tauri application");
}
