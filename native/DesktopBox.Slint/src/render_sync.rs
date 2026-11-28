//! Keep the WGL drawable's ownership stable during an edge transition.
//! Changing a native region each timer tick can preserve/copy old pixels while
//! the translated Slint scene has not been presented. GPU clears outside the
//! old region are not guaranteed to reach a window's default framebuffer.
use desktopbox_core::geometry::RectI32;
use slint::GraphicsAPI;

pub fn clip_region(visible: RectI32, native: RectI32, edge_motion: bool) -> Option<RectI32> {
    if edge_motion || visible == native {
        None
    } else {
        Some(visible.offset(-native.left, -native.top))
    }
}

/// Called only by Slint's BeforeRendering notifier with a current context,
/// immediately after changing our own window's region. Restore every GL state
/// touched here; do not read pixels, wait for GPU completion or capture screens.
pub fn clear_newly_owned_pixels(api: &GraphicsAPI<'_>) -> Result<(), String> {
    let GraphicsAPI::NativeOpenGL { get_proc_address } = api else {
        return Ok(());
    };
    macro_rules! proc {
        ($name:expr, $kind:ty) => {{
            let pointer = get_proc_address($name);
            if pointer.is_null() {
                return Err(format!("OpenGL 缺少 {}", $name.to_string_lossy()));
            }
            // Function signature and system ABI match the OpenGL API. The
            // notifier guarantees this context is current on this UI thread.
            unsafe { std::mem::transmute::<*const std::ffi::c_void, $kind>(pointer) }
        }};
    }
    let get_float = proc!(c"glGetFloatv", unsafe extern "system" fn(u32, *mut f32));
    let get_boolean = proc!(c"glGetBooleanv", unsafe extern "system" fn(u32, *mut u8));
    let is_enabled = proc!(c"glIsEnabled", unsafe extern "system" fn(u32) -> u8);
    let enable = proc!(c"glEnable", unsafe extern "system" fn(u32));
    let disable = proc!(c"glDisable", unsafe extern "system" fn(u32));
    let clear_color = proc!(
        c"glClearColor",
        unsafe extern "system" fn(f32, f32, f32, f32)
    );
    let color_mask = proc!(c"glColorMask", unsafe extern "system" fn(u8, u8, u8, u8));
    let clear = proc!(c"glClear", unsafe extern "system" fn(u32));
    let mut previous_color = [0.0_f32; 4];
    let mut previous_mask = [0_u8; 4];
    unsafe {
        get_float(0x0c22, previous_color.as_mut_ptr()); // GL_COLOR_CLEAR_VALUE
        get_boolean(0x0c23, previous_mask.as_mut_ptr()); // GL_COLOR_WRITEMASK
        let scissor = is_enabled(0x0c11); // GL_SCISSOR_TEST
        if scissor != 0 {
            disable(0x0c11);
        }
        color_mask(1, 1, 1, 1);
        clear_color(0.0, 0.0, 0.0, 0.0);
        clear(0x4000); // GL_COLOR_BUFFER_BIT, alpha included
        clear_color(
            previous_color[0],
            previous_color[1],
            previous_color[2],
            previous_color[3],
        );
        color_mask(
            previous_mask[0],
            previous_mask[1],
            previous_mask[2],
            previous_mask[3],
        );
        if scissor != 0 {
            enable(0x0c11);
        }
    }
    Ok(())
}

/// Development --edge-test only: read this application's own current GPU
/// framebuffer, not DWM/desktop pixels. Detect stale alpha outside the canvas.
pub fn verify_transparent_area(
    api: &GraphicsAPI<'_>,
    height: i32,
    area: RectI32,
) -> Result<bool, String> {
    let GraphicsAPI::NativeOpenGL { get_proc_address } = api else {
        return Ok(false);
    };
    let get = get_proc_address(c"glGetIntegerv");
    let read = get_proc_address(c"glReadPixels");
    let store = get_proc_address(c"glPixelStorei");
    let error = get_proc_address(c"glGetError");
    let version = get_proc_address(c"glGetString");
    if [get, read, store, error, version]
        .iter()
        .any(|p| p.is_null())
    {
        return Err("缺少 GPU 帧缓冲自检接口".into());
    }
    let get: unsafe extern "system" fn(u32, *mut i32) = unsafe { std::mem::transmute(get) };
    let read: unsafe extern "system" fn(i32, i32, i32, i32, u32, u32, *mut std::ffi::c_void) =
        unsafe { std::mem::transmute(read) };
    let store: unsafe extern "system" fn(u32, i32) = unsafe { std::mem::transmute(store) };
    let error: unsafe extern "system" fn() -> u32 = unsafe { std::mem::transmute(error) };
    let version: unsafe extern "system" fn(u32) -> *const std::ffi::c_char =
        unsafe { std::mem::transmute(version) };
    let mut framebuffer = -1;
    unsafe {
        get(0x8ca6, &mut framebuffer);
    } // GL_FRAMEBUFFER_BINDING
    if framebuffer != 0 {
        return Ok(false);
    } // skip offscreen snapshot rendering
    let version = unsafe { version(0x1f02) }; // GL_VERSION
    if version.is_null() {
        return Err("无法读取当前 GPU 版本".into());
    }
    let es2 = unsafe { std::ffi::CStr::from_ptr(version) }
        .to_bytes()
        .starts_with(b"OpenGL ES 2.");
    // Pixel packing is global GL state. Explicitly bound row length/skips to
    // prevent a prior screenshot's packing from writing past the test buffer.
    let pack = if es2 {
        &[0x0d05][..]
    } else {
        &[0x0d05, 0x0d02, 0x0d03, 0x0d04][..]
    };
    let mut previous_pack = vec![0; pack.len()];
    for (i, parameter) in pack.iter().enumerate() {
        unsafe {
            get(*parameter, &mut previous_pack[i]);
            store(*parameter, if i == 0 { 1 } else { 0 });
        }
    }
    let setup_error = unsafe { error() };
    if setup_error != 0 {
        for (parameter, value) in pack.iter().zip(previous_pack) {
            unsafe {
                store(*parameter, value);
            }
        }
        return Err(format!("GPU 帧缓冲自检准备失败：0x{setup_error:x}"));
    }
    let mut pixels = vec![0u8; (area.width() * area.height() * 4) as usize];
    unsafe {
        read(
            area.left,
            height - area.bottom,
            area.width(),
            area.height(),
            0x1908,
            0x1401,
            pixels.as_mut_ptr().cast(),
        );
    }
    let read_error = unsafe { error() };
    for (parameter, value) in pack.iter().zip(previous_pack) {
        unsafe {
            store(*parameter, value);
        }
    }
    if read_error != 0 {
        return Err(format!("GPU 帧缓冲读取失败：0x{read_error:x}"));
    }
    if let Some((index, alpha)) = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .find_map(|(i, p)| (p[3] > 2).then_some((i, p[3])))
    {
        return Err(format!(
            "GPU 透明区域有残留：area={area:?}, sample={index}, alpha={alpha}"
        ));
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edge_motion_keeps_drawable_uncropped_until_settled() {
        let native = RectI32::from_xywh(-1200, 0, 660, 525);
        let strip = RectI32::from_xywh(-1200, 0, 12, 525);
        assert_eq!(clip_region(strip, native, true), None);
        assert_eq!(
            clip_region(strip, native, false),
            Some(RectI32::from_xywh(0, 0, 12, 525))
        );
        assert_eq!(clip_region(native, native, false), None);
    }
    #[test]
    fn settled_hit_regions_cover_only_the_strip_on_each_edge() {
        // Negative monitor origin and 144-DPI 8-DIP strips stay physical/local.
        let native = RectI32::from_xywh(-1920, -1080, 660, 525);
        for (strip, expected) in [
            (
                RectI32::from_xywh(-1920, -1080, 12, 525),
                RectI32::from_xywh(0, 0, 12, 525),
            ),
            (
                RectI32::from_xywh(-1272, -1080, 12, 525),
                RectI32::from_xywh(648, 0, 12, 525),
            ),
            (
                RectI32::from_xywh(-1920, -1080, 660, 12),
                RectI32::from_xywh(0, 0, 660, 12),
            ),
        ] {
            assert_eq!(clip_region(strip, native, false), Some(expected));
            assert!(!expected.contains(330, 262));
            assert_eq!(clip_region(strip, native, true), None);
            assert_eq!(clip_region(native, native, false), None);
        }
    }
}
