//! Native Shell data objects. No screenshot loop and no filesystem move/delete.
use crate::{config::BoxItemConfig, management};
use std::{cell::Cell, path::Path};
use windows::{
    Win32::{
        Foundation::{E_POINTER, HWND, POINTL},
        System::{
            Com::{CoTaskMemFree, DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL},
            Ole::*,
            SystemServices::{MK_CONTROL, MODIFIERKEYS_FLAGS, SFGAO_FOLDER},
        },
        UI::Shell::{Common::ITEMIDLIST, *},
    },
    core::{Error, PCWSTR, Ref, Result, implement},
};
type Hit = fn(POINTL) -> bool;
type Receive = fn(POINTL, &IDataObject, bool) -> Result<()>;
#[implement(IDropTarget)]
struct Target {
    hit: Hit,
    receive: Receive,
    accepted: Cell<bool>,
}
impl Target {
    fn effect(&self, point: POINTL, allowed: DROPEFFECT, keys: MODIFIERKEYS_FLAGS) -> DROPEFFECT {
        if !self.accepted.get() || !(self.hit)(point) {
            return DROPEFFECT_NONE;
        }
        preferred_effect(allowed, keys)
    }
}
fn preferred_effect(allowed: DROPEFFECT, keys: MODIFIERKEYS_FLAGS) -> DROPEFFECT {
    if keys.contains(MK_CONTROL) && allowed.contains(DROPEFFECT_COPY) {
        DROPEFFECT_COPY
    } else if allowed.contains(DROPEFFECT_LINK) {
        DROPEFFECT_LINK
    } else if allowed.contains(DROPEFFECT_COPY) {
        DROPEFFECT_COPY
    } else {
        DROPEFFECT_NONE
    }
}
fn hdrop_format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    }
}
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        if effect.is_null() {
            return Err(Error::from_hresult(E_POINTER));
        }
        self.accepted.set(data.as_ref().is_some_and(|data| unsafe {
            data.QueryGetData(&hdrop_format()).is_ok()
                || SHCreateShellItemArrayFromDataObject::<_, IShellItemArray>(data).is_ok()
        }));
        unsafe {
            *effect = self.effect(*point, *effect, keys);
        }
        Ok(())
    }
    fn DragOver(
        &self,
        keys: MODIFIERKEYS_FLAGS,
        point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        if effect.is_null() {
            return Err(Error::from_hresult(E_POINTER));
        }
        unsafe {
            *effect = self.effect(*point, *effect, keys);
        }
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        self.accepted.set(false);
        Ok(())
    }
    fn Drop(
        &self,
        data: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        if effect.is_null() {
            return Err(Error::from_hresult(E_POINTER));
        }
        let accepted = unsafe { self.effect(*point, *effect, keys) };
        self.accepted.set(false);
        unsafe {
            *effect = DROPEFFECT_NONE;
        }
        if accepted == DROPEFFECT_NONE {
            return Ok(());
        }
        let data = data
            .as_ref()
            .ok_or_else(|| Error::from_hresult(E_POINTER))?;
        let result = (self.receive)(*point, data, keys.contains(MK_CONTROL));
        if result.is_ok() {
            unsafe {
                *effect = accepted;
            }
        }
        result
    }
}
pub struct Registration {
    hwnd: HWND,
    _target: IDropTarget,
}
impl Registration {
    pub fn new(hwnd: HWND, hit: Hit, receive: Receive) -> Result<Self> {
        let target: IDropTarget = Target {
            hit,
            receive,
            accepted: Cell::new(false),
        }
        .into();
        unsafe {
            RegisterDragDrop(hwnd, &target)?;
        }
        Ok(Self {
            hwnd,
            _target: target,
        })
    }
}
impl Drop for Registration {
    fn drop(&mut self) {
        unsafe {
            let _ = RevokeDragDrop(self.hwnd);
        }
    }
}
struct Pidl(*mut ITEMIDLIST);
impl Drop for Pidl {
    fn drop(&mut self) {
        unsafe {
            CoTaskMemFree(Some(self.0.cast()));
        }
    }
}
pub fn data_object(items: &[BoxItemConfig]) -> Result<IDataObject> {
    if items.is_empty() {
        return Err(Error::from_hresult(
            windows::Win32::Foundation::E_INVALIDARG,
        ));
    }
    let mut pidls = Vec::with_capacity(items.len());
    for item in items {
        let path: Vec<u16> = item.target_path.encode_utf16().chain(Some(0)).collect();
        let mut pidl = std::ptr::null_mut();
        unsafe {
            SHParseDisplayName(PCWSTR(path.as_ptr()), None, &mut pidl, 0, None)?;
        }
        pidls.push(Pidl(pidl));
    }
    let pointers: Vec<_> = pidls.iter().map(|p| p.0 as *const ITEMIDLIST).collect();
    unsafe {
        let array = SHCreateShellItemArrayFromIDLists(&pointers)?;
        array.BindToHandler(None, &BHID_DataObject)
    }
}
pub fn start(hwnd: HWND, items: &[BoxItemConfig]) -> Result<()> {
    let data = data_object(items)?;
    // External drops deliberately offer no MOVE: a box stores references,
    // so dragging an icon out must not silently relocate the original file.
    unsafe {
        SHDoDragDrop(Some(hwnd), &data, None, DROPEFFECT_COPY | DROPEFFECT_LINK)?;
    }
    Ok(())
}
pub fn receive_items(data: &IDataObject) -> Result<Vec<BoxItemConfig>> {
    if let Ok(array) = unsafe { SHCreateShellItemArrayFromDataObject::<_, IShellItemArray>(data) } {
        let count = unsafe { array.GetCount()? };
        if count > 100_000 {
            return Err(Error::from_hresult(
                windows::Win32::Foundation::E_INVALIDARG,
            ));
        }
        let mut items = Vec::with_capacity(count as usize);
        for index in 0..count {
            let item = unsafe { array.GetItemAt(index)? };
            let path = take_string(unsafe { item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING)? })?;
            let name = take_string(unsafe { item.GetDisplayName(SIGDN_NORMALDISPLAY)? })?;
            let folder = unsafe {
                item.GetAttributes(SFGAO_FOLDER)
                    .is_ok_and(|a| a.contains(SFGAO_FOLDER))
            };
            items.push(item_from_path(path, Some(name), folder));
        }
        return Ok(items);
    }
    let medium = unsafe { data.GetData(&hdrop_format())? };
    struct Medium(windows::Win32::System::Com::STGMEDIUM);
    impl Drop for Medium {
        fn drop(&mut self) {
            unsafe {
                ReleaseStgMedium(&mut self.0);
            }
        }
    }
    let medium = Medium(medium);
    if medium.0.tymed != TYMED_HGLOBAL.0 as u32 {
        return Err(Error::from_hresult(
            windows::Win32::Foundation::E_INVALIDARG,
        ));
    }
    let drop = HDROP(unsafe { medium.0.u.hGlobal }.0);
    let count = unsafe { DragQueryFileW(drop, u32::MAX, None) };
    if count > 100_000 {
        return Err(Error::from_hresult(
            windows::Win32::Foundation::E_INVALIDARG,
        ));
    }
    let mut items = Vec::with_capacity(count as usize);
    for index in 0..count {
        let length = unsafe { DragQueryFileW(drop, index, None) };
        let mut buffer = vec![0; length as usize + 1];
        let written = unsafe { DragQueryFileW(drop, index, Some(&mut buffer)) };
        let path = String::from_utf16_lossy(&buffer[..written as usize]);
        let folder = Path::new(&path).is_dir();
        items.push(item_from_path(path, None, folder));
    }
    Ok(items)
}
fn take_string(ptr: windows::core::PWSTR) -> Result<String> {
    let result = unsafe { ptr.to_string() };
    unsafe {
        CoTaskMemFree(Some(ptr.0.cast()));
    }
    Ok(result?)
}
pub fn item_from_path(path: String, name: Option<String>, folder: bool) -> BoxItemConfig {
    let file = Path::new(&path);
    let shortcut = file
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
    let url = file
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("url"))
        || path.starts_with("https://")
        || path.starts_with("http://");
    let item_type = if path.starts_with("::") {
        4
    } else if folder {
        1
    } else if shortcut {
        2
    } else if url {
        3
    } else {
        0
    };
    let display_name = name.unwrap_or_else(|| {
        let name = if shortcut || url {
            file.file_stem()
        } else {
            file.file_name()
        };
        name.map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.clone())
    });
    BoxItemConfig {
        id: management::new_id(),
        target_path: path,
        display_name,
        item_type,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn with_test_files(check: impl FnOnce(&IDataObject, &[BoxItemConfig])) {
        unsafe {
            OleInitialize(None).unwrap();
        }
        struct Ole;
        impl Drop for Ole {
            fn drop(&mut self) {
                unsafe {
                    OleUninitialize();
                }
            }
        }
        let _ole = Ole;
        struct Fixture(std::path::PathBuf);
        impl Drop for Fixture {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let root = Fixture(
            std::env::temp_dir().join(format!("desktopbox-ole-test-{}", management::new_id())),
        );
        std::fs::create_dir(&root.0).unwrap();
        let mut original = Vec::new();
        for name in ["测试文件.txt", "another.txt"] {
            let path = root.0.join(name);
            std::fs::write(&path, b"unchanged").unwrap();
            original.push(item_from_path(
                path.to_string_lossy().into_owned(),
                None,
                false,
            ));
        }
        let data = data_object(&original).unwrap();
        check(&data, &original);
        for item in &original {
            assert_eq!(std::fs::read(&item.target_path).unwrap(), b"unchanged");
        }
    }

    #[test]
    fn shell_data_object_roundtrips_multiple_files_without_touching_sources() {
        with_test_files(|data, original| {
            let received = receive_items(data).unwrap();
            assert_eq!(received.len(), 2);
            for item in original {
                let original_path = std::fs::canonicalize(&item.target_path).unwrap();
                assert!(received.iter().any(|r| {
                    std::fs::canonicalize(&r.target_path).ok().as_ref() == Some(&original_path)
                }));
            }
        });
    }

    thread_local! { static RECEIVED: Cell<Option<(usize, bool)>> = const { Cell::new(None) }; }
    fn receive_test(_point: POINTL, data: &IDataObject, copy: bool) -> Result<()> {
        let count = receive_items(data)?.len();
        RECEIVED.with(|v| v.set(Some((count, copy))));
        Ok(())
    }
    fn test_target(receive: Receive) -> IDropTarget {
        Target {
            hit: |p| p.x >= 0,
            receive,
            accepted: Cell::new(false),
        }
        .into()
    }

    #[test]
    fn com_drop_target_handles_enter_over_copy_drop_and_leave() {
        with_test_files(|data, _| unsafe {
            RECEIVED.with(|v| v.set(None));
            let target = test_target(receive_test);
            let allowed = DROPEFFECT_LINK | DROPEFFECT_COPY | DROPEFFECT_MOVE;
            let mut effect = allowed;
            let inside = POINTL { x: 20, y: 10 };
            let outside = POINTL { x: -1, y: 10 };
            target
                .DragEnter(data, MODIFIERKEYS_FLAGS(0), inside, &mut effect)
                .unwrap();
            assert_eq!(effect, DROPEFFECT_LINK);
            effect = allowed;
            target.DragOver(MK_CONTROL, inside, &mut effect).unwrap();
            assert_eq!(effect, DROPEFFECT_COPY);
            effect = allowed;
            target.DragOver(MK_CONTROL, outside, &mut effect).unwrap();
            assert_eq!(effect, DROPEFFECT_NONE);
            effect = allowed;
            target.Drop(data, MK_CONTROL, inside, &mut effect).unwrap();
            assert_eq!(effect, DROPEFFECT_COPY);
            assert_eq!(RECEIVED.with(|v| v.get()), Some((2, true)));
            effect = allowed;
            target.DragOver(MK_CONTROL, inside, &mut effect).unwrap();
            assert_eq!(effect, DROPEFFECT_NONE);
            effect = allowed;
            target
                .DragEnter(data, MK_CONTROL, inside, &mut effect)
                .unwrap();
            target.DragLeave().unwrap();
            effect = allowed;
            target.DragOver(MK_CONTROL, inside, &mut effect).unwrap();
            assert_eq!(effect, DROPEFFECT_NONE);
        });
    }

    #[test]
    fn com_drop_target_clears_effect_and_state_after_receive_failure() {
        with_test_files(|data, _| unsafe {
            let target =
                test_target(|_, _, _| Err(Error::from_hresult(windows::Win32::Foundation::E_FAIL)));
            let point = POINTL { x: 0, y: 0 };
            let mut effect = DROPEFFECT_COPY;
            target
                .DragEnter(data, MK_CONTROL, point, &mut effect)
                .unwrap();
            assert!(target.Drop(data, MK_CONTROL, point, &mut effect).is_err());
            assert_eq!(effect, DROPEFFECT_NONE);
            effect = DROPEFFECT_COPY;
            target.DragOver(MK_CONTROL, point, &mut effect).unwrap();
            assert_eq!(effect, DROPEFFECT_NONE);
            effect = DROPEFFECT_COPY;
            target
                .DragEnter(data, MK_CONTROL, point, &mut effect)
                .unwrap();
            assert!(target.Drop(None, MK_CONTROL, point, &mut effect).is_err());
            effect = DROPEFFECT_COPY;
            target.DragOver(MK_CONTROL, point, &mut effect).unwrap();
            assert_eq!(effect, DROPEFFECT_NONE);
        });
    }
    #[test]
    fn index_drop_never_requests_a_filesystem_move() {
        assert_eq!(
            preferred_effect(DROPEFFECT_MOVE, MODIFIERKEYS_FLAGS(0)),
            DROPEFFECT_NONE
        );
        assert_eq!(
            preferred_effect(DROPEFFECT_MOVE | DROPEFFECT_COPY, MODIFIERKEYS_FLAGS(0)),
            DROPEFFECT_COPY
        );
        assert_eq!(
            preferred_effect(DROPEFFECT_LINK | DROPEFFECT_COPY, MODIFIERKEYS_FLAGS(0)),
            DROPEFFECT_LINK
        );
    }
    #[test]
    fn ctrl_cursor_matches_copy_and_does_not_upgrade_move_only_sources() {
        assert_eq!(
            preferred_effect(DROPEFFECT_COPY | DROPEFFECT_LINK, MK_CONTROL),
            DROPEFFECT_COPY
        );
        assert_eq!(
            preferred_effect(DROPEFFECT_MOVE, MK_CONTROL),
            DROPEFFECT_NONE
        );
    }

    #[test]
    fn empty_drag_source_is_rejected() {
        assert!(data_object(&[]).is_err());
    }
    #[test]
    fn parses_names_without_removing_regular_file_extensions() {
        assert_eq!(
            item_from_path("C:\\a.txt".into(), None, false).display_name,
            "a.txt"
        );
        assert_eq!(
            item_from_path("C:\\a.lnk".into(), None, false).display_name,
            "a"
        );
        assert_eq!(item_from_path("C:\\a.url".into(), None, false).item_type, 3);
    }
}
