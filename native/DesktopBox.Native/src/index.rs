use crate::{
    config::{BoxConfig, BoxItemConfig},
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

/// Failed roots are absent from snapshot.roots: never purge references merely
/// because a redirected desktop/network folder was temporarily unavailable.
pub fn reconcile(config: &mut BoxConfig, snapshot: &Snapshot) -> bool {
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
        let (key, name) = category(&entry.path, entry.directory);
        let index = config
            .tabs
            .iter()
            .position(|t| t.key.as_deref() == Some(key))
            .unwrap_or_else(|| {
                let mut tab = management::new_tab(name);
                tab.key = Some(key.into());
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
}
