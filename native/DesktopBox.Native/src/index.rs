use crate::{
    config::{BoxConfig, BoxItemConfig, OrganizeRule},
    management,
};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

#[derive(Clone, Default)]
pub struct Snapshot {
    pub roots: Vec<PathBuf>,
    pub entries: Vec<Entry>,
}
#[derive(Clone)]
pub struct Entry {
    pub path: PathBuf,
    pub directory: bool,
    pub size: u64,
}
fn normalized(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}
pub fn category(path: &Path, directory: bool) -> (&'static str, &'static str) {
    if directory {
        return ("cat.folder", "文件夹");
    }
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase()
        .as_str()
    {
        "lnk" | "url" => ("cat.shortcut", "快捷方式"),
        "exe" | "msi" | "bat" | "cmd" | "ps1" | "appref-ms" | "scr" | "appx" | "msix" => {
            ("cat.apps", "应用程序")
        }
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "ico" | "tiff" | "tif" | "svg"
        | "heic" => ("cat.images", "图片"),
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "iso" | "cab" => ("cat.archive", "压缩包"),
        "mp4" | "avi" | "mkv" | "mov" | "wmv" | "flv" | "m4v" | "rmvb" | "rm" => {
            ("cat.video", "视频")
        }
        "mp3" | "wav" | "flac" | "aac" | "ogg" | "wma" | "m4a" | "ape" | "mka" | "opus"
        | "aiff" | "mid" | "midi" => ("cat.audio", "音频"),
        "doc" | "docx" | "pdf" | "txt" | "xls" | "xlsx" | "ppt" | "pptx" | "csv" | "rtf" | "md"
        | "wps" | "et" | "dps" | "odt" | "ods" | "odp" | "py" | "pyw" | "js" | "mjs" | "ts"
        | "jsx" | "tsx" | "java" | "jar" | "class" | "c" | "h" | "cpp" | "cc" | "cxx" | "hpp"
        | "cs" | "go" | "rs" | "rb" | "php" | "swift" | "kt" | "kts" | "scala" | "sh" | "bash"
        | "zsh" | "lua" | "pl" | "pm" | "r" | "m" | "mm" | "dart" | "vue" | "svelte" | "html"
        | "htm" | "css" | "scss" | "sass" | "less" | "json" | "xml" | "yaml" | "yml" | "toml"
        | "ini" | "cfg" | "conf" | "env" | "sql" | "graphql" | "proto" => ("cat.docs", "文档"),
        _ => ("cat.other", "其他"),
    }
}

/// Case-insensitive Unicode wildcard matcher supporting `*` and `?`.
pub fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.trim().to_lowercase().chars().collect();
    let s: Vec<char> = text.to_lowercase().chars().collect();
    if p.is_empty() {
        return false;
    }
    let (mut pi, mut si) = (0usize, 0usize);
    let (mut star_pi, mut star_si) = (None, 0usize);
    while si < s.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == s[si]) {
            pi += 1;
            si += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_pi = Some(pi);
            star_si = si;
            pi += 1;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_si += 1;
            si = star_si;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Scans a local directory into `BoxItemConfig` entries for Folder Portal boxes.
pub fn scan_directory_items(dir: &Path) -> Result<Vec<BoxItemConfig>, String> {
    let read =
        std::fs::read_dir(dir).map_err(|e| format!("无法读取目录 {}：{e}", dir.display()))?;
    let mut items = Vec::new();
    for entry in read.flatten() {
        let path = entry.path();
        let Some(name_os) = path.file_name() else {
            continue;
        };
        let name = name_os.to_string_lossy();
        if name.eq_ignore_ascii_case("desktop.ini")
            || name.eq_ignore_ascii_case("thumbs.db")
            || name.eq_ignore_ascii_case(".ds_store")
        {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let is_dir = meta.is_dir();
        let shortcut = !is_dir
            && path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
        let url = !is_dir
            && path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("url"));
        let display_name = if shortcut || url {
            path.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| name.into_owned())
        } else {
            name.into_owned()
        };
        items.push(BoxItemConfig {
            id: management::new_id(),
            item_type: if is_dir {
                1
            } else if shortcut {
                2
            } else if url {
                3
            } else {
                0
            },
            target_path: path.to_string_lossy().into_owned(),
            display_name,
            icon_cache_path: None,
            order: 0,
            modified_text: None,
            size_text: if is_dir {
                Some(String::new())
            } else {
                Some(format!("{} KB", meta.len().div_ceil(1024)))
            },
        });
    }
    management::sort_items(&mut items, management::SortField::Name, false);
    Ok(items)
}

/// Failed roots are absent from snapshot.roots: never purge references merely
/// because a redirected desktop/network folder was temporarily unavailable.
pub fn reconcile(config: &mut BoxConfig, snapshot: &Snapshot) -> bool {
    reconcile_with_rules(config, snapshot, &[])
}

pub fn reconcile_with_rules(
    config: &mut BoxConfig,
    snapshot: &Snapshot,
    rules: &[OrganizeRule],
) -> bool {
    if config.key.as_deref() != Some("box.organize") {
        return false;
    }
    let mut changed = false;
    let paths: HashSet<_> = snapshot
        .entries
        .iter()
        .map(|e| normalized(&e.path))
        .collect();
    let roots: HashSet<_> = snapshot.roots.iter().map(|p| normalized(p)).collect();
    let keep = |item: &BoxItemConfig| {
        item.item_type == 4
            || !Path::new(&item.target_path)
                .parent()
                .is_some_and(|p| roots.contains(&normalized(p)))
            || paths.contains(&normalized(Path::new(&item.target_path)))
    };
    for items in
        std::iter::once(&mut config.items).chain(config.tabs.iter_mut().map(|t| &mut t.items))
    {
        let old_len = items.len();
        items.retain(keep);
        changed |= old_len != items.len();
    }
    let mut existing: HashSet<_> = config
        .items
        .iter()
        .chain(config.tabs.iter().flat_map(|t| t.items.iter()))
        .map(|i| normalized(Path::new(&i.target_path)))
        .collect();
    for entry in &snapshot.entries {
        if !existing.insert(normalized(&entry.path)) {
            continue;
        }
        changed = true;
        let file_name = entry
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let matched_rule = rules.iter().find(|r| {
            !r.pattern.trim().is_empty()
                && !r.tab_name.trim().is_empty()
                && wildcard_match(&r.pattern, &file_name)
        });
        let (key_owned, name_owned) = if let Some(rule) = matched_rule {
            (
                format!("rule.{}", rule.tab_name.trim()),
                rule.tab_name.trim().to_owned(),
            )
        } else {
            let (k, n) = category(&entry.path, entry.directory);
            (k.to_owned(), n.to_owned())
        };
        let index = config
            .tabs
            .iter()
            .position(|t| t.key.as_deref() == Some(key_owned.as_str()))
            .unwrap_or_else(|| {
                let mut tab = management::new_tab(&name_owned);
                tab.key = Some(key_owned.clone());
                config.tabs.push(tab);
                config.tabs.len() - 1
            });
        let shortcut = entry
            .path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
        let url = entry
            .path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("url"));
        let filename = if shortcut || url {
            entry.path.file_stem()
        } else {
            entry.path.file_name()
        };
        config.tabs[index].items.push(BoxItemConfig {
            id: management::new_id(),
            target_path: entry.path.to_string_lossy().into_owned(),
            display_name: filename.unwrap_or_default().to_string_lossy().into_owned(),
            item_type: if entry.directory {
                1
            } else if shortcut {
                2
            } else if url {
                3
            } else {
                0
            },
            size_text: (!entry.directory).then(|| format!("{} KB", entry.size.div_ceil(1024))),
            ..Default::default()
        });
    }
    for items in
        std::iter::once(&mut config.items).chain(config.tabs.iter_mut().map(|t| &mut t.items))
    {
        for (i, item) in items.iter_mut().enumerate() {
            changed |= item.order != i as i32;
            item.order = i as i32;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    fn entry(path: &str) -> Entry {
        Entry {
            path: path.into(),
            directory: false,
            size: 15,
        }
    }
    #[test]
    fn incremental_sync_handles_add_remove_and_case_without_duplicates() {
        let mut c = management::new_box("自定义名称");
        c.key = Some("box.organize".into());
        let mut s = Snapshot {
            roots: vec!["C:/Desktop".into()],
            entries: vec![entry("C:/Desktop/a.txt")],
        };
        assert!(reconcile(&mut c, &s));
        assert_eq!(c.tabs[0].key.as_deref(), Some("cat.docs"));
        let id = c.tabs[0].items[0].id.clone();
        s.entries[0].path = "C:/DESKTOP/A.TXT".into();
        assert!(!reconcile(&mut c, &s));
        assert_eq!(c.tabs[0].items[0].id, id);
        s.entries = vec![entry("C:/Desktop/b.png")];
        assert!(reconcile(&mut c, &s));
        assert!(c.tabs[0].items.is_empty());
        assert_eq!(c.tabs[1].items.len(), 1);
    }
    #[test]
    fn inaccessible_roots_external_references_and_manual_boxes_are_preserved() {
        let mut c = management::new_box("桌面整理");
        c.items.push(BoxItemConfig {
            target_path: "C:/Desktop/a.txt".into(),
            ..Default::default()
        });
        let s = Snapshot {
            roots: vec!["C:/Desktop".into()],
            entries: vec![],
        };
        assert!(!reconcile(&mut c, &s));
        c.key = Some("box.organize".into());
        assert!(!reconcile(&mut c, &Snapshot::default()));
        c.items.push(BoxItemConfig {
            target_path: "D:/work/keep.txt".into(),
            order: 1,
            ..Default::default()
        });
        assert!(reconcile(&mut c, &s));
        assert_eq!(c.items.len(), 1);
    }

    #[test]
    fn wildcard_matching_supports_unicode_and_globs() {
        assert!(wildcard_match("*发票*", "2026年差旅发票_01.pdf"));
        assert!(wildcard_match("*.PSD", "banner.psd"));
        assert!(wildcard_match("report_?.pdf", "report_1.pdf"));
        assert!(!wildcard_match("report_?.pdf", "report_10.pdf"));
        assert!(!wildcard_match("", "anything.txt"));
    }

    #[test]
    fn custom_rules_take_precedence_over_default_categories() {
        let mut config = management::new_box("桌面整理");
        config.key = Some("box.organize".into());
        let snapshot = Snapshot {
            roots: vec![r"C:\Desktop".into()],
            entries: vec![
                entry(r"C:\Desktop\2026发票.pdf"),
                entry(r"C:\Desktop\notes.txt"),
            ],
        };
        let rules = vec![OrganizeRule {
            pattern: "*发票*".into(),
            tab_name: "报销单据".into(),
        }];
        assert!(reconcile_with_rules(&mut config, &snapshot, &rules));
        assert!(
            config
                .tabs
                .iter()
                .any(|t| t.name == "报销单据" && t.items.len() == 1)
        );
        assert!(
            config
                .tabs
                .iter()
                .any(|t| t.key.as_deref() == Some("cat.docs") && t.items.len() == 1)
        );
    }
}
