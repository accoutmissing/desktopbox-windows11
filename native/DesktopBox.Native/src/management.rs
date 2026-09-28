//! Configuration-only operations: never rename, move or delete filesystem data.
use crate::config::{BoxConfig, BoxTabConfig};
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};
static SEQUENCE: AtomicU64 = AtomicU64::new(0);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::BoxItemConfig;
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
}
