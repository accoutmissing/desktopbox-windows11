//! OLE drag-and-drop bridge for receiving external files and dragging items
//! between boxes (never moves/deletes files on disk).
use desktopbox_core::{config::BoxItemConfig, ole_drag};
use std::{cell::RefCell, rc::Rc};
use windows::{
    Win32::{
        Foundation::{HWND, POINT, POINTL, RECT},
        System::{
            Com::IDataObject,
            Ole::{OleInitialize, OleUninitialize, RevokeDragDrop},
        },
        UI::WindowsAndMessaging::{GetWindowRect, IsWindowVisible, WindowFromPoint},
    },
    core::Result,
};

pub struct OleGuard(bool);
impl OleGuard {
    pub fn enter() -> Self {
        match unsafe { OleInitialize(None) } {
            Ok(()) => Self(true),
            Err(error) => {
                eprintln!("OLE 初始化失败，拖放功能降级：{error}");
                Self(false)
            }
        }
    }
}
impl Drop for OleGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { OleUninitialize() };
        }
    }
}

#[derive(Clone, Copy)]
struct TargetEntry {
    hwnd: isize,
    box_index: usize,
}

#[derive(Clone)]
pub struct DropPayload {
    pub target_box: usize,
    pub items: Vec<BoxItemConfig>,
    pub copy: bool,
    pub internal: Option<(usize, Vec<String>)>,
}

type DropCallback = Rc<dyn Fn(DropPayload)>;
type CollapsedCheck = Rc<dyn Fn(usize) -> bool>;

thread_local! {
    static TARGETS: RefCell<Vec<TargetEntry>> = const { RefCell::new(Vec::new()) };
    static DROP_HANDLER: RefCell<Option<DropCallback>> = const { RefCell::new(None) };
    static COLLAPSED_CHECK: RefCell<Option<CollapsedCheck>> = const { RefCell::new(None) };
    static INTERNAL_DRAG: RefCell<Option<(usize, Vec<String>)>> = const { RefCell::new(None) };
}

pub fn set_callbacks(on_drop: DropCallback, is_collapsed: CollapsedCheck) {
    DROP_HANDLER.with(|slot| *slot.borrow_mut() = Some(on_drop));
    COLLAPSED_CHECK.with(|slot| *slot.borrow_mut() = Some(is_collapsed));
}

pub fn clear_callbacks() {
    TARGETS.with(|slot| slot.borrow_mut().clear());
    DROP_HANDLER.with(|slot| *slot.borrow_mut() = None);
    COLLAPSED_CHECK.with(|slot| *slot.borrow_mut() = None);
    INTERNAL_DRAG.with(|slot| *slot.borrow_mut() = None);
}

pub fn register_box(hwnd: HWND, box_index: usize) -> std::result::Result<ole_drag::Registration, String> {
    // Clear any pre-existing drop target registered by winit before attaching ours.
    let _ = unsafe { RevokeDragDrop(hwnd) };
    let registration = ole_drag::Registration::new(hwnd, hit, receive).map_err(|e| e.to_string())?;
    TARGETS.with(|slot| {
        let mut targets = slot.borrow_mut();
        targets.retain(|t| t.box_index != box_index && t.hwnd != hwnd.0 as isize);
        targets.push(TargetEntry {
            hwnd: hwnd.0 as isize,
            box_index,
        });
    });
    Ok(registration)
}

pub fn start_drag(hwnd: HWND, source_box: usize, items: &[BoxItemConfig]) {
    let draggable: Vec<BoxItemConfig> = items
        .iter()
        .filter(|item| !item.target_path.trim().is_empty())
        .cloned()
        .collect();
    if draggable.is_empty() {
        return;
    }
    let ids: Vec<String> = draggable.iter().map(|i| i.id.clone()).collect();
    INTERNAL_DRAG.with(|slot| *slot.borrow_mut() = Some((source_box, ids)));
    let _ = ole_drag::start(hwnd, &draggable);
    INTERNAL_DRAG.with(|slot| *slot.borrow_mut() = None);
}

fn is_box_collapsed(box_index: usize) -> bool {
    COLLAPSED_CHECK.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|check| check(box_index))
    })
}

fn target_at(point: POINTL) -> Option<usize> {
    let pt = POINT {
        x: point.x,
        y: point.y,
    };
    let under = unsafe { WindowFromPoint(pt) };
    TARGETS.with(|slot| {
        let targets = slot.borrow();
        if !under.is_invalid()
            && let Some(entry) = targets.iter().find(|entry| entry.hwnd == under.0 as isize)
            && !is_box_collapsed(entry.box_index)
        {
            return Some(entry.box_index);
        }
        for entry in targets.iter().rev() {
            let hwnd = HWND(entry.hwnd as *mut _);
            if !unsafe { IsWindowVisible(hwnd).as_bool() } || is_box_collapsed(entry.box_index) {
                continue;
            }
            let mut rect = RECT::default();
            if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok()
                && pt.x >= rect.left
                && pt.x < rect.right
                && pt.y >= rect.top
                && pt.y < rect.bottom
            {
                return Some(entry.box_index);
            }
        }
        None
    })
}

fn hit(point: POINTL) -> bool {
    target_at(point).is_some()
}

fn receive(point: POINTL, data: &IDataObject, copy: bool) -> Result<()> {
    let Some(target_box) = target_at(point) else {
        return Ok(());
    };
    let items = ole_drag::receive_items(data)?;
    let internal = INTERNAL_DRAG.with(|slot| slot.borrow_mut().take());
    if items.is_empty() && internal.is_none() {
        return Ok(());
    }
    let payload = DropPayload {
        target_box,
        items,
        copy,
        internal,
    };
    let _ = slint::invoke_from_event_loop(move || {
        DROP_HANDLER.with(|slot| {
            if let Some(handler) = slot.borrow().as_ref() {
                handler(payload);
            }
        });
    });
    Ok(())
}
