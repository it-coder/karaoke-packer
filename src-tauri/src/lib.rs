// 领域模型与错误类型：阶段 2+ 的 pipeline / commands 才会消费这些类型。
// 阶段 1 只落定义与单测，故暂时允许未使用告警。
#[allow(dead_code)]
mod domain;
mod error;
#[allow(dead_code)]
mod pipeline;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
  tauri::Builder::default()
    .plugin(tauri_plugin_dialog::init())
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
    .run(tauri::generate_context!())
    .expect("error while running tauri application");
}
