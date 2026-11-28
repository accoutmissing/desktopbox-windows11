use crate::{DesktopBox, FileTile, TabLabel, state::BoxState};
use desktopbox_core::layout;
use slint::{Image, Model, ModelRc, VecModel};
use std::{collections::HashMap, path::PathBuf, rc::Rc};

pub struct Icons {
    folder: Image,
    // Prefer existing PNG caches; fall back to real Shell icon extraction.
    // Failed loads also cached, bounded to 256 entries.
    cache: HashMap<(String, String), Image>,
}
impl Icons {
    pub fn new() -> Result<Self, slint::LoadImageError> {
        Ok(Self {
            folder: Image::load_from_svg_data(include_bytes!("../ui/assets/folder.svg"))?,
            cache: HashMap::new(),
        })
    }
    fn icon(&mut self, target_path: &str, cache_path: Option<&str>) -> Image {
        let cache_key = cache_path.unwrap_or("").trim();
        if target_path.trim().is_empty() && cache_key.is_empty() {
            return self.folder.clone();
        }
        let key = (target_path.to_owned(), cache_key.to_owned());
        if let Some(image) = self.cache.get(&key) {
            return image.clone();
        }
        let loaded_cache = (!cache_key.is_empty())
            .then(|| PathBuf::from(cache_key))
            .filter(|path| path.is_file())
            .and_then(|path| Image::load_from_path(&path).ok());
        let image = loaded_cache
            .or_else(|| crate::icon_extractor::extract_shell_icon(target_path))
            .unwrap_or_else(|| self.folder.clone());
        if self.cache.len() >= 256
            && let Some(old) = self.cache.keys().next().cloned()
        {
            self.cache.remove(&old);
        }
        self.cache.insert(key, image.clone());
        image
    }
    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }
}
pub struct Presentation {
    pub files: Rc<VecModel<FileTile>>,
    tabs: Rc<VecModel<TabLabel>>,
}
impl Presentation {
    pub fn new(ui: &DesktopBox) -> Self {
        let files = Rc::new(VecModel::default());
        let tabs = Rc::new(VecModel::default());
        ui.set_files(ModelRc::from(files.clone()));
        ui.set_tabs(ModelRc::from(tabs.clone()));
        Self { files, tabs }
    }
    pub fn update(
        &self,
        ui: &DesktopBox,
        state: &BoxState,
        icons: &mut Icons,
        defer_collapse: bool,
    ) {
        ui.set_box_name(state.config.display_name().into());
        ui.set_pixel_scale(state.display.dpi as f32 / 96.0);
        ui.set_collapsed(state.config.is_collapsed && !defer_collapse);
        ui.set_active_tab(state.active_tab as i32);
        ui.set_view_mode(state.config.view_mode);
        let mut x = 4.0;
        let tabs: Vec<_> = state
            .config
            .tabs
            .iter()
            .map(|tab| {
                let name = tab.display_name();
                let width = (name
                    .chars()
                    .map(|c| if c.is_ascii() { 7.0 } else { 12.0 })
                    .sum::<f32>()
                    + 20.0)
                    .max(46.0);
                let label = TabLabel {
                    name: name.into(),
                    x,
                    width,
                };
                x += width + 4.0;
                label
            })
            .collect();
        sync_model(&self.tabs, tabs);
        let viewport = state.viewport();
        let metrics = layout::item_metrics(state.config.view_mode, viewport.width(), 96);
        let files = state
            .tiles()
            .into_iter()
            .map(|(index, rect)| {
                let item = &state.items()[index];
                FileTile {
                    index: index as i32,
                    id: item.id.as_str().into(),
                    name: item.display_name.as_str().into(),
                    icon: icons.icon(&item.target_path, item.icon_cache_path.as_deref()),
                    x: (rect.left - viewport.left + 3) as f32,
                    y: (rect.top - viewport.top + 3) as f32,
                    width: (rect.width() - 6).max(1) as f32,
                    height: (rect.height() - 6).max(1) as f32,
                    selected: state.selected.contains(&item.id),
                    icon_size: metrics.icon as f32,
                    horizontal: metrics.horizontal,
                }
            })
            .collect();
        sync_model(&self.files, files);
        ui.set_scroll_offset(state.scroll as f32);
        let max_scroll = state.max_scroll();
        ui.set_scroll_maximum(max_scroll as f32);
        ui.set_content_height((max_scroll + viewport.height()) as f32);
        ui.set_marquee_visible(state.marquee.is_some());
        if let Some(marquee) = &state.marquee {
            let area = desktopbox_core::geometry::RectI32::between(
                marquee.origin.0,
                marquee.origin.1,
                marquee.current.0,
                marquee.current.1,
            );
            ui.set_marquee_x((area.left - viewport.left) as f32);
            ui.set_marquee_y((area.top - viewport.top) as f32);
            ui.set_marquee_width(area.width() as f32);
            ui.set_marquee_height(area.height() as f32);
        }
    }
}
// Stable models avoid reconstructing every repeater for a selection change.
fn sync_model<T: Clone + PartialEq + 'static>(model: &VecModel<T>, data: Vec<T>) {
    if model.row_count() != data.len() {
        model.set_vec(data);
        return;
    }
    for (index, value) in data.into_iter().enumerate() {
        if model.row_data(index).as_ref() != Some(&value) {
            model.set_row_data(index, value);
        }
    }
}
