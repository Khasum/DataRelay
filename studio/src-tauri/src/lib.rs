use datarelay_engine::{load_config, validate_config, Config};
use serde_json::Value;
use std::path::Path;

#[tauri::command]
fn read_config(path: String) -> Result<String, String> {
    std::fs::read_to_string(&path).map_err(|error| format!("read {path}: {error}"))
}

#[tauri::command]
fn check_config(path: String) -> Result<String, String> {
    load_config(&path)
        .map(|_| format!("CONFIG_OK path={path}"))
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn save_config(path: String, json: String) -> Result<String, String> {
    let value: Value =
        serde_json::from_str(&json).map_err(|error| format!("config JSON: {error}"))?;
    let config: Config =
        serde_json::from_value(value.clone()).map_err(|error| format!("config schema: {error}"))?;
    validate_config(&config).map_err(|error| error.to_string())?;
    let destination = Path::new(&path);
    if let Some(parent) = destination.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("create {}: {error}", parent.display()))?;
        }
    }
    let output = serde_json::to_string_pretty(&value)
        .map_err(|error| format!("serialize config: {error}"))?;
    std::fs::write(destination, format!("{output}\n"))
        .map_err(|error| format!("write {path}: {error}"))?;
    Ok(format!("CONFIG_SAVED path={path}"))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            read_config,
            check_config,
            save_config
        ])
        .run(tauri::generate_context!())
        .expect("error while running DataRelay Studio");
}
