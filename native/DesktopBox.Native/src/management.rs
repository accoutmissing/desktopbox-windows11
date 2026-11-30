//! Configuration-only operations: never rename, move or delete filesystem data.
use crate::config::{BoxConfig, BoxItemConfig, BoxTabConfig};
use std::{
    cmp::Ordering as CmpOrdering,
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

static SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortField {
    Name = 1,
    Type = 2,
    Modified = 3,
    Size = 4,
}

impl SortField {
    pub fn from_i32(value: i32) -> Option<Self> {
        match value {
            1 => Some(Self::Name),
            2 => Some(Self::Type),
            3 => Some(Self::Modified),
            4 => Some(Self::Size),
            _ => None,
        }
    }
}

pub fn new_id() -> String {
    format!(
        "native-{:x}-{:x}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    )
}

pub fn new_box(name: &str) -> BoxConfig {
    BoxConfig {
        id: new_id(),
        name: name.trim().into(),
        custom_name: None,
        key: None,
        x: 100.0,
        y: 100.0,
        width: 360.0,
        height: 300.0,
        expanded_height: 300.0,
        is_collapsed: false,
        view_mode: 0,
        items: vec![],
        tabs: vec![],
        placement: None,
    }
}

/// Creates a system-icons box containing standard Windows shell namespace entries.
pub fn new_system_icons_box(english: bool) -> BoxConfig {
    let mut b = new_box(if english {
        "System Icons"
    } else {
        "系统图标"
    });
    b.key = Some("box.system".into());
    b.width = 360.0;
    b.height = 190.0;
    b.expanded_height = 190.0;
    let entries: &[(&str, &str, &str)] = &[
        (
            "此电脑",
            "This PC",
            "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}",
        ),
        (
            "回收站",
            "Recycle Bin",
            "::{645FF040-5081-101B-9F08-00AA002F954E}",
        ),
        (
            "控制面板",
            "Control Panel",
            "::{26EE0668-A00A-44D7-9371-BEB064C98683}",
        ),
        (
            "网络",
            "Network",
            "::{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}",
        ),
    ];
    b.items = entries
        .iter()
        .enumerate()
        .map(|(idx, (zh, en, clsid))| BoxItemConfig {
            id: new_id(),
            item_type: 1,
            target_path: (*clsid).into(),
            display_name: if english { *en } else { *zh }.into(),
            icon_cache_path: None,
            order: idx as i32,
            modified_text: None,
            size_text: None,
        })
        .collect();
    b
}

pub fn new_tab(name: &str) -> BoxTabConfig {
    BoxTabConfig {
        id: new_id(),
        name: name.trim().into(),
        ..Default::default()
    }
}

pub fn convert_to_tabs(config: &mut BoxConfig) {
    if config.tabs.is_empty() {
        let mut first = new_tab(config.display_name());
        first.items = std::mem::take(&mut config.items);
        config.tabs.push(first);
    }
}

pub fn add_tab(config: &mut BoxConfig, name: &str) -> usize {
    convert_to_tabs(config);
    config.tabs.push(new_tab(name));
    config.tabs.len() - 1
}

/// Removes `tab_index` from a tabbed box. Any items inside the removed tab are
/// moved to an adjacent tab (or back into `config.items` if no tabs remain) so
/// file references are never silently discarded.
pub fn remove_tab(config: &mut BoxConfig, tab_index: usize) -> Option<usize> {
    if tab_index >= config.tabs.len() {
        return None;
    }
    let removed = config.tabs.remove(tab_index);
    if config.tabs.is_empty() {
        config.items.extend(removed.items);
        for (i, item) in config.items.iter_mut().enumerate() {
            item.order = i as i32;
        }
        return Some(0);
    }
    let target = tab_index.min(config.tabs.len() - 1);
    if !removed.items.is_empty() {
        config.tabs[target].items.extend(removed.items);
        for (i, item) in config.tabs[target].items.iter_mut().enumerate() {
            item.order = i as i32;
        }
    }
    if config.tabs.len() == 1 {
        flatten(config);
        return Some(0);
    }
    Some(target)
}

pub fn rename_box(config: &mut BoxConfig, name: &str) -> bool {
    if name.trim().is_empty() {
        return false;
    }
    config.custom_name = Some(name.trim().into());
    true
}

pub fn rename_tab(tab: &mut BoxTabConfig, name: &str) -> bool {
    if name.trim().is_empty() {
        return false;
    }
    tab.custom_name = Some(name.trim().into());
    true
}

pub fn reorder_tab(config: &mut BoxConfig, from: usize, to: usize) -> bool {
    if from >= config.tabs.len() || to >= config.tabs.len() || from == to {
        return false;
    }
    let tab = config.tabs.remove(from);
    config.tabs.insert(to, tab);
    true
}

pub fn flatten(config: &mut BoxConfig) {
    for tab in config.tabs.drain(..) {
        config.items.extend(tab.items);
    }
    for (i, item) in config.items.iter_mut().enumerate() {
        item.order = i as i32;
    }
}

pub fn merge(target: &mut BoxConfig, mut source: BoxConfig) {
    convert_to_tabs(target);
    convert_to_tabs(&mut source);
    target.tabs.extend(source.tabs);
}

pub fn split(config: &BoxConfig) -> Vec<BoxConfig> {
    config
        .tabs
        .iter()
        .enumerate()
        .map(|(i, tab)| {
            let mut new = new_box(tab.display_name());
            new.items = tab.items.clone();
            new.x = config.x + (i % 4) as f64 * 30.0;
            new.y = config.y + (i / 4) as f64 * 30.0;
            new.width = config.width;
            new.height = config.expanded_height.max(120.0);
            new.expanded_height = new.height;
            new.view_mode = config.view_mode;
            new
        })
        .collect()
}

/// Parses human-readable size strings (e.g. "12.5 MB", "400 KB", "820 B") into bytes for sorting.
pub fn parse_size_bytes(text: Option<&str>) -> u64 {
    let Some(raw) = text.map(str::trim).filter(|s| !s.is_empty()) else {
        return 0;
    };
    let mut parts = raw.split_whitespace();
    let num: f64 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let unit = parts.next().unwrap_or("B").to_ascii_uppercase();
    let mult: f64 = match unit.as_str() {
        "B" | "BYTES" => 1.0,
        "KB" | "K" => 1024.0,
        "MB" | "M" => 1024.0 * 1024.0,
        "GB" | "G" => 1024.0 * 1024.0 * 1024.0,
        "TB" | "T" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => 1.0,
    };
    (num * mult).max(0.0) as u64
}

pub fn sort_items(items: &mut [BoxItemConfig], field: SortField, descending: bool) {
    items.sort_by(|a, b| {
        let ord = match field {
            SortField::Name => {
                let a_dir = a.item_type == 1;
                let b_dir = b.item_type == 1;
                b_dir
                    .cmp(&a_dir)
                    .then_with(|| {
                        a.display_name
                            .to_lowercase()
                            .cmp(&b.display_name.to_lowercase())
                    })
                    .then_with(|| a.id.cmp(&b.id))
            }
            SortField::Type => {
                let a_ext = Path::new(&a.target_path)
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let b_ext = Path::new(&b.target_path)
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                a.item_type
                    .cmp(&b.item_type)
                    .then_with(|| a_ext.cmp(&b_ext))
                    .then_with(|| {
                        a.display_name
                            .to_lowercase()
                            .cmp(&b.display_name.to_lowercase())
                    })
            }
            SortField::Modified => {
                let a_mod = a.modified_text.as_deref().unwrap_or("");
                let b_mod = b.modified_text.as_deref().unwrap_or("");
                a_mod.cmp(b_mod).then_with(|| {
                    a.display_name
                        .to_lowercase()
                        .cmp(&b.display_name.to_lowercase())
                })
            }
            SortField::Size => {
                let a_sz = parse_size_bytes(a.size_text.as_deref());
                let b_sz = parse_size_bytes(b.size_text.as_deref());
                a_sz.cmp(&b_sz).then_with(|| {
                    a.display_name
                        .to_lowercase()
                        .cmp(&b.display_name.to_lowercase())
                })
            }
        };
        if descending {
            match ord {
                CmpOrdering::Less => CmpOrdering::Greater,
                CmpOrdering::Greater => CmpOrdering::Less,
                CmpOrdering::Equal => CmpOrdering::Equal,
            }
        } else {
            ord
        }
    });
    for (i, item) in items.iter_mut().enumerate() {
        item.order = i as i32;
    }
}

/// Finds the next item whose display name starts with `query` (case-insensitive),
/// cycling after `current` if provided.
pub fn find_first_letter_match(
    items: &[BoxItemConfig],
    query: char,
    current: Option<usize>,
) -> Option<usize> {
    if items.is_empty() || query.is_control() || query.is_whitespace() {
        return None;
    }
    let needle = query.to_lowercase().to_string();
    let start = current.map(|idx| (idx + 1) % items.len()).unwrap_or(0);
    for offset in 0..items.len() {
        let idx = (start + offset) % items.len();
        let name = items[idx].display_name.trim_start();
        if let Some(first) = name.chars().next()
            && first.to_lowercase().to_string() == needle
        {
            return Some(idx);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rename_keeps_category_identity() {
        let mut b = new_box("桌面整理");
        b.key = Some("box.organize".into());
        assert!(rename_box(&mut b, "  工作  "));
        assert_eq!(b.display_name(), "工作");
        assert_eq!(b.key.as_deref(), Some("box.organize"));
        assert!(!rename_box(&mut b, "  "));
        let mut t = new_tab("文档");
        t.key = Some("cat.docs".into());
        t.header = Some("文档".into());
        rename_tab(&mut t, "项目");
        assert_eq!(t.display_name(), "项目");
        assert_eq!(t.key.as_deref(), Some("cat.docs"));
    }

    #[test]
    fn conversion_merge_split_preserve_all_references() {
        let mut b = new_box("A");
        b.items.push(BoxItemConfig {
            id: "i".into(),
            target_path: "C:\\keep.txt".into(),
            ..Default::default()
        });
        let index = add_tab(&mut b, "B");
        assert_eq!(index, 1);
        assert!(b.items.is_empty());
        assert_eq!(b.tabs[0].items.len(), 1);
        assert!(reorder_tab(&mut b, 0, 1));
        assert_eq!(b.tabs[1].items[0].id, "i");
        let pieces = split(&b);
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces[1].items[0].target_path, "C:\\keep.txt");
        merge(&mut b, new_box("C"));
        flatten(&mut b);
        assert_eq!(b.items.len(), 1);
        assert!(b.tabs.is_empty());
    }

    #[test]
    fn remove_tab_preserves_items_and_flattens_when_single_left() {
        let mut b = new_box("Box");
        add_tab(&mut b, "Tab2");
        b.tabs[0].items.push(BoxItemConfig {
            id: "a".into(),
            display_name: "a.txt".into(),
            ..Default::default()
        });
        b.tabs[1].items.push(BoxItemConfig {
            id: "b".into(),
            display_name: "b.txt".into(),
            ..Default::default()
        });
        assert_eq!(remove_tab(&mut b, 1), Some(0));
        assert!(b.tabs.is_empty());
        assert_eq!(b.items.len(), 2);
    }

    #[test]
    fn system_icons_box_has_four_shell_entries() {
        let zh = new_system_icons_box(false);
        assert_eq!(zh.key.as_deref(), Some("box.system"));
        assert_eq!(zh.items.len(), 4);
        assert_eq!(zh.items[0].display_name, "此电脑");
        let en = new_system_icons_box(true);
        assert_eq!(en.items[0].display_name, "This PC");
    }

    #[test]
    fn sorting_and_first_letter_navigation_work() {
        let mut items = vec![
            BoxItemConfig {
                id: "1".into(),
                display_name: "Beta.txt".into(),
                target_path: "C:\\Beta.txt".into(),
                size_text: Some("2.0 MB".into()),
                modified_text: Some("2026-01-02 10:00".into()),
                ..Default::default()
            },
            BoxItemConfig {
                id: "2".into(),
                display_name: "Alpha.pdf".into(),
                target_path: "C:\\Alpha.pdf".into(),
                size_text: Some("500 KB".into()),
                modified_text: Some("2026-01-05 12:00".into()),
                ..Default::default()
            },
            BoxItemConfig {
                id: "3".into(),
                display_name: "Archive.zip".into(),
                target_path: "C:\\Archive.zip".into(),
                size_text: Some("10 MB".into()),
                modified_text: Some("2026-01-01 09:00".into()),
                ..Default::default()
            },
        ];
        sort_items(&mut items, SortField::Name, false);
        assert_eq!(items[0].display_name, "Alpha.pdf");
        assert_eq!(items[1].display_name, "Archive.zip");
        assert_eq!(items[2].display_name, "Beta.txt");

        assert_eq!(find_first_letter_match(&items, 'a', None), Some(0));
        assert_eq!(find_first_letter_match(&items, 'a', Some(0)), Some(1));
        assert_eq!(find_first_letter_match(&items, 'a', Some(1)), Some(0));

        sort_items(&mut items, SortField::Size, true);
        assert_eq!(items[0].display_name, "Archive.zip");
        assert_eq!(items[2].display_name, "Alpha.pdf");
    }
}
