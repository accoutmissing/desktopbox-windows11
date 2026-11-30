use crate::theme::MaterialStyle;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    #[serde(default)]
    pub boxes: Vec<BoxConfig>,
    #[serde(default)]
    pub settings: AppSettings,
    #[serde(skip)]
    pub source_path: Option<PathBuf>,
    #[serde(skip)]
    pub source_document: Option<Value>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoxConfig {
    #[serde(default)]
    pub id: String,
    #[serde(default = "default_box_name")]
    pub name: String,
    #[serde(default)]
    pub custom_name: Option<String>,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default = "default_x")]
    pub x: f64,
    #[serde(default = "default_y")]
    pub y: f64,
    #[serde(default = "default_width")]
    pub width: f64,
    #[serde(default = "default_height")]
    pub height: f64,
    #[serde(default = "default_height")]
    pub expanded_height: f64,
    #[serde(default)]
    pub is_collapsed: bool,
    #[serde(default)]
    pub view_mode: i32,
    #[serde(default)]
    pub items: Vec<BoxItemConfig>,
    #[serde(default)]
    pub tabs: Vec<BoxTabConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placement: Option<BoxPlacement>,
}

/// Canonical, monitor-relative placement. Absolute x/y remain for older builds,
/// but must not replace this when a monitor is temporarily missing or smaller.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoxPlacement {
    pub monitor_device: String,
    pub x_fraction: f64,
    pub y_fraction: f64,
    pub width: i32,
    pub height: i32,
}

impl BoxConfig {
    pub fn display_name(&self) -> &str {
        self.custom_name
            .as_deref()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(&self.name)
    }

    pub fn portal_root(&self) -> Option<&str> {
        self.key
            .as_deref()
            .and_then(|k| k.strip_prefix("portal:"))
            .filter(|p| !p.trim().is_empty())
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoxItemConfig {
    #[serde(default)]
    pub id: String,
    #[serde(default, rename = "type")]
    pub item_type: i32,
    #[serde(default)]
    pub target_path: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub icon_cache_path: Option<String>,
    #[serde(default)]
    pub order: i32,
    #[serde(default)]
    pub modified_text: Option<String>,
    #[serde(default)]
    pub size_text: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoxTabConfig {
    #[serde(default)]
    pub id: String,
    #[serde(default = "default_tab_name")]
    pub name: String,
    #[serde(default)]
    pub custom_name: Option<String>,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub header: Option<String>,
    #[serde(default)]
    pub items: Vec<BoxItemConfig>,
}

impl BoxTabConfig {
    pub fn display_name(&self) -> &str {
        self.custom_name
            .as_deref()
            .filter(|name| !name.trim().is_empty())
            .or_else(|| {
                self.header
                    .as_deref()
                    .filter(|name| !name.trim().is_empty())
            })
            .unwrap_or(&self.name)
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material_style: Option<MaterialStyle>,
    #[serde(default = "enabled")]
    pub use_acrylic_style: bool,
    #[serde(default = "enabled")]
    pub enable_box_snap: bool,
    #[serde(default = "enabled")]
    pub enable_resize_follow: bool,
    #[serde(default)]
    pub enable_live_acrylic_interaction: bool,
    #[serde(default = "default_acrylic_blur_radius")]
    pub acrylic_blur_radius: f32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub theme_mode: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub language: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub edge_click_to_reveal: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub idle_fade_enabled: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub organize_rules: Vec<OrganizeRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locked_box_ids: Vec<String>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrganizeRule {
    #[serde(default)]
    pub pattern: String,
    #[serde(default)]
    pub tab_name: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            material_style: None,
            use_acrylic_style: true,
            enable_box_snap: true,
            enable_resize_follow: true,
            enable_live_acrylic_interaction: false,
            acrylic_blur_radius: default_acrylic_blur_radius(),
            theme_mode: String::new(),
            language: String::new(),
            edge_click_to_reveal: false,
            idle_fade_enabled: false,
            organize_rules: Vec::new(),
            locked_box_ids: Vec::new(),
        }
    }
}

impl AppSettings {
    pub fn effective_material_style(&self) -> MaterialStyle {
        match self.material_style {
            Some(
                style
                @ (MaterialStyle::Acrylic | MaterialStyle::Solid | MaterialStyle::LiquidGlass),
            ) => style,
            _ if self.use_acrylic_style => MaterialStyle::Acrylic,
            _ => MaterialStyle::Solid,
        }
    }
}

pub fn load(path: &Path) -> Result<AppConfig, String> {
    let json = fs::read_to_string(path)
        .map_err(|error| format!("读取配置 {} 失败：{error}", path.display()))?;
    let document: Value = serde_json::from_str(&json)
        .map_err(|error| format!("解析配置 {} 失败：{error}", path.display()))?;
    let mut config: AppConfig = serde_json::from_value(document.clone())
        .map_err(|error| format!("解析配置 {} 失败：{error}", path.display()))?;
    config.source_path = Some(path.to_path_buf());
    config.source_document = Some(document);
    Ok(config)
}

fn enabled() -> bool {
    true
}
fn default_acrylic_blur_radius() -> f32 {
    24.0
}
fn default_box_name() -> String {
    "新盒子".to_owned()
}
fn default_tab_name() -> String {
    "标签".to_owned()
}
fn default_x() -> f64 {
    100.0
}
fn default_y() -> f64 {
    100.0
}
fn default_width() -> f64 {
    320.0
}
fn default_height() -> f64 {
    260.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn material_preference_is_compatible_with_legacy_and_future_configs() {
        for (json, expected) in [
            (r#"{}"#, MaterialStyle::Acrylic),
            (r#"{"useAcrylicStyle":false}"#, MaterialStyle::Solid),
            (
                r#"{"useAcrylicStyle":false,"materialStyle":"liquidGlass"}"#,
                MaterialStyle::LiquidGlass,
            ),
            (
                r#"{"useAcrylicStyle":true,"materialStyle":"solid"}"#,
                MaterialStyle::Solid,
            ),
            (
                r#"{"useAcrylicStyle":false,"materialStyle":"futureStyle"}"#,
                MaterialStyle::Solid,
            ),
        ] {
            let settings: AppSettings = serde_json::from_str(json).unwrap();
            assert_eq!(settings.effective_material_style(), expected);
        }
        assert!(
            serde_json::to_value(AppSettings::default())
                .unwrap()
                .get("materialStyle")
                .is_none()
        );
    }

    #[test]
    fn reads_existing_camel_case_schema_and_ignores_old_fields() {
        let config: AppConfig = serde_json::from_str(
            r#"{
            "boxes": [{
                "id": "box-1", "name": "盒子 1", "customName": "工作",
                "x": -1200.5, "y": 20, "width": 480, "height": 300,
                "expandedHeight": 600, "isCollapsed": true, "viewMode": 1,
                "tabs": [{
                    "id": "tab-1", "name": "文件夹", "header": "文件夹",
                    "items": [{
                        "id": "item-1", "targetPath": "C:\\\\Temp",
                        "displayName": "Temp", "order": 3
                    }]
                }]
            }],
            "settings": {
                "useAcrylicStyle": false,
                "enableLiveAcrylicInteraction": false
            }
        }"#,
        )
        .unwrap();

        assert_eq!(config.boxes.len(), 1);
        assert_eq!(config.boxes[0].display_name(), "工作");
        assert_eq!(config.boxes[0].x, -1200.5);
        assert!(config.boxes[0].is_collapsed);
        assert_eq!(config.boxes[0].view_mode, 1);
        assert_eq!(config.boxes[0].tabs[0].display_name(), "文件夹");
        assert_eq!(config.boxes[0].tabs[0].items[0].display_name, "Temp");
        assert!(!config.settings.use_acrylic_style);
        assert!(config.settings.enable_box_snap);
        assert!(!config.settings.enable_live_acrylic_interaction);
        assert_eq!(config.settings.acrylic_blur_radius, 24.0);
    }

    #[test]
    fn reads_custom_live_acrylic_blur_radius() {
        let config: AppConfig = serde_json::from_str(
            r#"{
                "boxes": [],
                "settings": {
                    "useAcrylicStyle": true,
                    "enableLiveAcrylicInteraction": true,
                    "acrylicBlurRadius": 37.0
                }
            }"#,
        )
        .unwrap();

        assert_eq!(config.settings.acrylic_blur_radius, 37.0);
    }
}
