//! Extract real Windows Shell icons (48x48 ExtraLarge with Large fallback) into Slint images.
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::{ffi::c_void, mem::size_of, os::windows::ffi::OsStrExt, path::Path};
use windows::{
    Win32::{
        Foundation::{HWND, RPC_E_CHANGED_MODE, S_FALSE, S_OK},
        Graphics::Gdi::{
            BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC,
            GetDIBits, GetObjectW, HBITMAP, HDC, HGDIOBJ, ReleaseDC,
        },
        Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES,
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
        UI::{
            Controls::{IImageList, ILD_TRANSPARENT},
            Shell::{
                Common::ITEMIDLIST, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_PIDL,
                SHGFI_SYSICONINDEX, SHGetFileInfoW, SHGetImageList, SHIL_EXTRALARGE,
                SHParseDisplayName,
            },
            WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO},
        },
    },
    core::PCWSTR,
};

struct ComGuard(bool);
impl ComGuard {
    fn enter() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let initialized = hr == S_OK || hr == S_FALSE;
        if hr.is_err() && hr != RPC_E_CHANGED_MODE {
            return Self(false);
        }
        Self(initialized)
    }
}
impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

struct PidlGuard(*mut ITEMIDLIST);
impl Drop for PidlGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CoTaskMemFree(Some(self.0.cast())) };
        }
    }
}

struct IconGuard(HICON);
impl Drop for IconGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            let _ = unsafe { DestroyIcon(self.0) };
        }
    }
}

struct BitmapGuard(HBITMAP);
impl Drop for BitmapGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            let _ = unsafe { DeleteObject(HGDIOBJ(self.0.0)) };
        }
    }
}

struct ScreenDc(HDC);
impl ScreenDc {
    fn get() -> Option<Self> {
        let hdc = unsafe { GetDC(Some(HWND::default())) };
        (!hdc.is_invalid()).then_some(Self(hdc))
    }
}
impl Drop for ScreenDc {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            let _ = unsafe { ReleaseDC(Some(HWND::default()), self.0) };
        }
    }
}

/// Extract a Shell icon for a filesystem path or `::` Shell namespace item.
pub fn extract_shell_icon(target_path: &str) -> Option<Image> {
    let trimmed = target_path.trim();
    if trimmed.is_empty() || trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return None;
    }
    let _com = ComGuard::enter();
    let hicon = if trimmed.starts_with("::") {
        extract_virtual_hicon(trimmed)?
    } else {
        let path = Path::new(trimmed);
        if !path.exists() {
            return None;
        }
        extract_path_hicon(path)?
    };
    let _guard = IconGuard(hicon);
    hicon_to_image(hicon)
}

fn extract_virtual_hicon(parsing_name: &str) -> Option<HICON> {
    let wide: Vec<u16> = parsing_name.encode_utf16().chain(Some(0)).collect();
    let mut pidl = std::ptr::null_mut();
    unsafe { SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut pidl, 0, None) }.ok()?;
    let _pidl = PidlGuard(pidl);
    if pidl.is_null() {
        return None;
    }
    let ptr = PCWSTR(pidl.cast::<u16>());
    let mut info = SHFILEINFOW::default();
    let ok = unsafe {
        SHGetFileInfoW(
            ptr,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_PIDL | SHGFI_SYSICONINDEX,
        )
    };
    if ok != 0
        && let Some(icon) = get_image_list_icon(info.iIcon)
    {
        return Some(icon);
    }
    let mut info = SHFILEINFOW::default();
    let ok = unsafe {
        SHGetFileInfoW(
            ptr,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_PIDL | SHGFI_ICON | SHGFI_LARGEICON,
        )
    };
    (ok != 0 && !info.hIcon.is_invalid()).then_some(info.hIcon)
}

fn extract_path_hicon(path: &Path) -> Option<HICON> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let ptr = PCWSTR(wide.as_ptr());
    let mut info = SHFILEINFOW::default();
    let ok = unsafe {
        SHGetFileInfoW(
            ptr,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_SYSICONINDEX,
        )
    };
    if ok != 0
        && let Some(icon) = get_image_list_icon(info.iIcon)
    {
        return Some(icon);
    }
    let mut info = SHFILEINFOW::default();
    let ok = unsafe {
        SHGetFileInfoW(
            ptr,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        )
    };
    (ok != 0 && !info.hIcon.is_invalid()).then_some(info.hIcon)
}

fn get_image_list_icon(icon_index: i32) -> Option<HICON> {
    let list: IImageList = unsafe { SHGetImageList(SHIL_EXTRALARGE as i32) }.ok()?;
    let hicon = unsafe { list.GetIcon(icon_index, ILD_TRANSPARENT.0) }.ok()?;
    (!hicon.is_invalid()).then_some(hicon)
}

fn bitmap_dimensions(bitmap: HBITMAP) -> Option<(u32, u32)> {
    let mut bm = BITMAP::default();
    let read = unsafe {
        GetObjectW(
            HGDIOBJ(bitmap.0),
            size_of::<BITMAP>() as i32,
            Some((&mut bm as *mut BITMAP).cast::<c_void>()),
        )
    };
    if read <= 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
        return None;
    }
    Some((bm.bmWidth as u32, bm.bmHeight as u32))
}

fn read_dib_bgra(hdc: HDC, bitmap: HBITMAP, width: u32, height: u32) -> Option<Vec<u8>> {
    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let len = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
    let mut buffer = vec![0u8; len];
    let lines = unsafe {
        GetDIBits(
            hdc,
            bitmap,
            0,
            height,
            Some(buffer.as_mut_ptr().cast::<c_void>()),
            &mut bmi,
            DIB_RGB_COLORS,
        )
    };
    (lines > 0).then_some(buffer)
}

fn hicon_to_image(hicon: HICON) -> Option<Image> {
    let mut info = ICONINFO::default();
    unsafe { GetIconInfo(hicon, &mut info) }.ok()?;
    let _color = BitmapGuard(info.hbmColor);
    let _mask = BitmapGuard(info.hbmMask);
    let dc = ScreenDc::get()?;

    if !info.hbmColor.is_invalid() {
        let (width, height) = bitmap_dimensions(info.hbmColor)?;
        let mut pixels = read_dib_bgra(dc.0, info.hbmColor, width, height)?;
        let all_zero_alpha = pixels.as_chunks::<4>().0.iter().all(|px| px[3] == 0);
        if all_zero_alpha && !info.hbmMask.is_invalid()
            && let Some((mw, mh)) = bitmap_dimensions(info.hbmMask)
            && mw == width
            && mh >= height
            && let Some(mask) = read_dib_bgra(dc.0, info.hbmMask, width, height)
        {
            for (px, m) in pixels
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(mask.as_chunks::<4>().0)
            {
                px[3] = if m[0] == 0 { 255 } else { 0 };
            }
        }
        for px in pixels.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
        }
        let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&pixels, width, height);
        return Some(Image::from_rgba8(buffer));
    }

    if !info.hbmMask.is_invalid() {
        let (width, total_height) = bitmap_dimensions(info.hbmMask)?;
        let height = total_height / 2;
        if height == 0 {
            return None;
        }
        let mask = read_dib_bgra(dc.0, info.hbmMask, width, total_height)?;
        let row_bytes = width as usize * height as usize * 4;
        let (and_half, xor_half) = mask.split_at(row_bytes);
        let mut rgba = vec![0u8; row_bytes];
        for ((dst, and_px), xor_px) in rgba
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(and_half.as_chunks::<4>().0)
            .zip(xor_half.as_chunks::<4>().0)
        {
            if and_px[0] == 0 {
                dst[0] = xor_px[2];
                dst[1] = xor_px[1];
                dst[2] = xor_px[0];
                dst[3] = 255;
            }
        }
        let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&rgba, width, height);
        return Some(Image::from_rgba8(buffer));
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_url_and_missing_paths_return_none() {
        assert!(extract_shell_icon("").is_none());
        assert!(extract_shell_icon("https://example.com").is_none());
        assert!(extract_shell_icon("C:\\nonexistent_desktopbox_path_12345.exe").is_none());
    }

    #[test]
    fn extracts_windows_directory_icon_with_nonzero_size() {
        let image = extract_shell_icon("C:\\Windows").expect("C:\\Windows shell icon");
        let size = image.size();
        assert!(size.width >= 16 && size.height >= 16);
    }
}
