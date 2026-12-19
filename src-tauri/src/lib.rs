// 领域模型与错误类型：阶段 2+ 的 pipeline / commands 才会消费这些类型。
// 阶段 1 只落定义与单测，故暂时允许未使用告警。
#[allow(dead_code)]
mod domain;
mod commands;
mod error;
mod pipeline;
mod validation;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
  tauri::Builder::default()
    .plugin(tauri_plugin_dialog::init())
    .manage(commands::AppState {
      projects: std::sync::Mutex::new(std::collections::HashMap::new()),
      base_dir: std::env::temp_dir().join("karaoke-packer"),
    })
    .setup(|app| {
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
      commands::decode_and_split,
      commands::transcribe_project,
      commands::get_peaks,
      commands::save_timeline,
      commands::package_project
    ])
    .run(tauri::generate_context!())
    .expect("error while running tauri application");
}
