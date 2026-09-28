#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use desktopbox_native::config::{self, AppConfig, AppSettings, BoxConfig};
use std::{env, path::PathBuf};
#[cfg(target_os = "windows")]
use windows::{
    Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW},
    core::{PCWSTR, w},
};

fn main() {
    let explicit_path = config_argument();
    let config_path = explicit_path.clone().or_else(default_config_path);
    let config = match load_or_demo_config(config_path, explicit_path.is_some()) {
        Ok(config) => config,
        Err(error) => {
            report_startup_error(&error);
            return;
        }
    };

    #[cfg(target_os = "windows")]
    if let Err(error) = desktopbox_native::platform::run(config) {
        report_startup_error(&format!("DesktopBox Native 启动失败：{error}"));
    }
}

fn load_or_demo_config(path: Option<PathBuf>, explicit: bool) -> Result<AppConfig, String> {
    let Some(path) = path else {
        return Ok(demo_config(None));
    };
    match path.try_exists() {
        Ok(true) => config::load(&path),
        Ok(false) if !explicit => Ok(demo_config(Some(path))),
        Ok(false) => Err(format!("指定的配置文件不存在：{}", path.display())),
        Err(error) => Err(format!("检查配置文件 {} 失败：{error}", path.display())),
    }
}

fn report_startup_error(message: &str) {
    eprintln!("{message}");
    #[cfg(target_os = "windows")]
    {
        let wide: Vec<u16> = message.encode_utf16().chain(Some(0)).collect();
        unsafe {
            MessageBoxW(
                None,
                PCWSTR(wide.as_ptr()),
                w!("DesktopBox 启动失败"),
                MB_OK | MB_ICONERROR,
            );
        }
    }
}

fn config_argument() -> Option<PathBuf> {
    let mut arguments = env::args_os().skip(1);
    while let Some(argument) = arguments.next() {
        if argument == "--config" {
            return arguments.next().map(PathBuf::from);
        }
    }
    None
}

fn default_config_path() -> Option<PathBuf> {
    let beside_executable = env::current_exe().ok()?.parent()?.join("boxes.json");
    Some(beside_executable)
}

fn demo_config(source_path: Option<PathBuf>) -> AppConfig {
    AppConfig {
        boxes: vec![BoxConfig {
            id: "native-preview".into(),
            name: "DesktopBox Native".into(),
            custom_name: None,
            key: None,
            x: 96.0,
            y: 96.0,
            width: 460.0,
            height: 360.0,
            expanded_height: 360.0,
            is_collapsed: false,
            view_mode: 0,
            items: Vec::new(),
            tabs: Vec::new(),
            placement: None,
        }],
        settings: AppSettings::default(),
        source_path,
        source_document: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_default_config_uses_demo_but_missing_explicit_config_errors() {
        let path = std::env::temp_dir().join(format!(
            "desktopbox-nonexistent-config-{}.json",
            std::process::id()
        ));
        assert!(load_or_demo_config(Some(path.clone()), false).is_ok());
        assert!(load_or_demo_config(Some(path), true).is_err());
    }

    #[test]
    fn malformed_existing_config_is_not_replaced_by_demo() {
        let path = std::env::temp_dir().join(format!(
            "desktopbox-malformed-config-{}.json",
            std::process::id()
        ));
        let original = b"{ not valid json";
        std::fs::write(&path, original).unwrap();
        let result = load_or_demo_config(Some(path.clone()), false);
        assert!(result.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), original);
        std::fs::remove_file(path).unwrap();
    }
}
