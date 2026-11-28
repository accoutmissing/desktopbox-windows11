//! Small native live backgrounds below Slint. No capture, CPU blur or poller.
use desktopbox_core::{
    geometry::RectI32,
    live_backdrop::{LiveBackdropHost, LiveBackdropRuntime},
};
use std::collections::HashMap;
use windows::{
    Win32::{
        Foundation::{HINSTANCE, HWND},
        System::LibraryLoader::GetModuleHandleW,
    },
    core::PCWSTR,
};

#[derive(Clone, Copy)]
pub struct Frame {
    pub key: usize,
    pub hwnd: HWND,
    pub rect: RectI32,
    pub dpi: u32,
    pub surface: RectI32,
    pub region: Option<RectI32>,
    pub topmost: bool,
}
struct Host {
    native: LiveBackdropHost,
    content: HWND,
    rect: RectI32,
    dpi: u32,
    blur: f32,
    surface: RectI32,
    region: Option<Option<RectI32>>,
    topmost: Option<bool>,
    resize_updates: u64,
    region_updates: u64,
}
#[derive(Default)]
pub struct Backdrops {
    // Hosts/targets must be destroyed before their shared compositor/apartment.
    hosts: HashMap<usize, Host>,
    runtime: Option<LiveBackdropRuntime>,
    failure: Option<String>,
}
impl Backdrops {
    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }
    pub fn retry(&mut self) {
        self.failure = None;
    }
    pub fn sync(&mut self, frames: &[Frame], blur_slider: f32) -> Result<(), String> {
        self.hosts
            .retain(|key, _| frames.iter().any(|f| f.key == *key));
        if frames.is_empty() {
            return Ok(());
        }
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        let result = self.sync_inner(frames, blur_sigma(blur_slider));
        if let Err(error) = &result {
            self.hosts.clear();
            self.failure = Some(error.clone());
        }
        result
    }
    fn sync_inner(&mut self, frames: &[Frame], blur: f32) -> Result<(), String> {
        let instance = unsafe { GetModuleHandleW(PCWSTR::null()) }.map_err(|e| e.to_string())?;
        let instance = HINSTANCE(instance.0);
        if self.runtime.is_none() {
            self.runtime =
                Some(unsafe { LiveBackdropRuntime::new(instance) }.map_err(|e| e.to_string())?);
        }
        let runtime = self.runtime.as_ref().unwrap();
        for frame in frames {
            if let std::collections::hash_map::Entry::Vacant(entry) = self.hosts.entry(frame.key) {
                let native = unsafe {
                    runtime.create_host(instance, frame.rect, frame.hwnd, frame.dpi, blur)
                }
                .map_err(|e| e.to_string())?;
                entry.insert(Host {
                    native,
                    content: frame.hwnd,
                    rect: RectI32::from_xywh(0, 0, 0, 0),
                    dpi: 0,
                    blur,
                    surface: RectI32::from_xywh(0, 0, 0, 0),
                    region: None,
                    topmost: None,
                    resize_updates: 0,
                    region_updates: 0,
                });
            }
            let host = self.hosts.get_mut(&frame.key).unwrap();
            let content_changed = host.content != frame.hwnd;
            host.content = frame.hwnd;
            let bounds_changed = host.rect != frame.rect || host.dpi != frame.dpi;
            let surface_changed = bounds_changed || host.surface != frame.surface;
            if bounds_changed {
                let resized = host.rect.width() != frame.rect.width()
                    || host.rect.height() != frame.rect.height()
                    || host.dpi != frame.dpi;
                if resized {
                    unsafe { host.native.set_bounds(frame.rect, frame.dpi) }
                        .map_err(|e| e.to_string())?;
                    host.resize_updates += 1;
                } else {
                    unsafe { host.native.set_position(frame.rect.left, frame.rect.top) }
                        .map_err(|e| e.to_string())?;
                }
                host.rect = frame.rect;
                host.dpi = frame.dpi;
            }
            if surface_changed {
                host.native
                    .sync_surface(frame.surface)
                    .map_err(|e| e.to_string())?;
                host.surface = frame.surface;
            }
            // The fixed-size transparent target otherwise covers lower apps
            // even when only a strip is painted. Clip once when settled, and
            // restore once at animation start; never reclip each GPU frame.
            if host.region != Some(frame.region) {
                host.native
                    .set_surface_region(frame.region)
                    .map_err(|e| e.to_string())?;
                host.region = Some(frame.region);
                host.region_updates += 1;
            }
            if (host.blur - blur).abs() > 0.0001 {
                host.native
                    .set_blur_amount(blur)
                    .map_err(|e| e.to_string())?;
                host.blur = blur;
            }
            let band_changed = host.topmost != Some(frame.topmost);
            if band_changed {
                unsafe { host.native.set_topmost_behind(frame.hwnd, frame.topmost) }
                    .map_err(|e| e.to_string())?;
                host.topmost = Some(frame.topmost);
            }
            // Bounds updates preserve Z-order. Restacking on every translated
            // frame can change what HostBackdrop samples between GPU presents.
            if content_changed || band_changed {
                unsafe { host.native.show_behind(frame.hwnd, true) }.map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }
    pub fn restack(&self, key: usize) -> Result<(), String> {
        if let Some(host) = self.hosts.get(&key) {
            unsafe { host.native.show_behind(host.content, true) }.map_err(|e| e.to_string())?;
        }
        Ok(())
    }
    pub fn verify_topmost(&self, key: usize, expected: bool) -> Result<(), String> {
        let host = self.hosts.get(&key).ok_or("背景宿主不存在")?;
        let hwnd = HWND(host.native.window_identity() as *mut std::ffi::c_void);
        if crate::windows_host::is_topmost_handle(hwnd) != expected {
            return Err("背景未同步置顶层级".into());
        }
        Ok(())
    }
    pub fn verify_blur(&self, expected_slider: f32, count: usize) -> Result<(), String> {
        if self.hosts.len() != count {
            return Err(format!("背景宿主数量={}，预期={count}", self.hosts.len()));
        }
        let expected = blur_sigma(expected_slider);
        for host in self.hosts.values() {
            let amount = host.native.blur_amount().map_err(|e| e.to_string())?;
            if !host.native.is_window() || (amount - expected).abs() > 0.02 {
                return Err(format!("实时 GPU 模糊属性={amount}，预期={expected}"));
            }
        }
        Ok(())
    }
    pub fn identities(&self) -> Vec<(usize, usize)> {
        let mut identities: Vec<_> = self
            .hosts
            .iter()
            .map(|(key, host)| (*key, host.native.window_identity()))
            .collect();
        identities.sort_unstable();
        identities
    }
    pub fn verify_geometry(&self, key: usize, expected: RectI32) -> Result<(), String> {
        use windows::Win32::{Foundation::RECT, UI::WindowsAndMessaging::GetWindowRect};
        let host = self.hosts.get(&key).ok_or("背景宿主不存在")?;
        let mut rect = RECT::default();
        let hwnd = HWND(host.native.window_identity() as *mut std::ffi::c_void);
        unsafe { GetWindowRect(hwnd, &mut rect) }.map_err(|e| e.to_string())?;
        if RectI32::new(rect.left, rect.top, rect.right, rect.bottom) != expected {
            return Err("背景 HWND 未与固定内容尺寸一致".into());
        }
        Ok(())
    }
    pub fn resize_updates(&self) -> u64 {
        self.hosts.values().map(|h| h.resize_updates).sum()
    }
    pub fn verify_region(&self, key: usize, expected: Option<RectI32>) -> Result<(), String> {
        let host = self.hosts.get(&key).ok_or("背景宿主不存在")?;
        let hwnd = HWND(host.native.window_identity() as *mut std::ffi::c_void);
        if crate::windows_host::visible_region_handle(hwnd) != expected {
            return Err("背景 HWND 区域仍覆盖边缘条以外的位置".into());
        }
        Ok(())
    }
    pub fn region_updates(&self) -> u64 {
        self.hosts.values().map(|h| h.region_updates).sum()
    }
}

pub fn normalize_blur(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 96.0).round()
    } else {
        24.0
    }
}

/// Perceptually smooth slider-to-Gaussian-sigma mapping so low slider values
/// transition gently instead of snapping abruptly to clear glass.
pub fn blur_sigma(slider: f32) -> f32 {
    let value = normalize_blur(slider);
    if value <= 0.0 {
        return 0.0;
    }
    let t = (value / 96.0).clamp(0.0, 1.0);
    (96.0 * t.powf(1.65)).clamp(0.0, 96.0)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blur_limits_are_real_effect_units_not_opacity() {
        assert_eq!(normalize_blur(-10.0), 0.0);
        assert_eq!(normalize_blur(105.0), 96.0);
        assert_eq!(normalize_blur(37.4), 37.0);
        assert_eq!(normalize_blur(f32::NAN), 24.0);
        assert_eq!(normalize_blur(f32::INFINITY), 24.0);
    }

    #[test]
    fn blur_sigma_is_monotonic_and_gentle_near_zero() {
        assert_eq!(blur_sigma(0.0), 0.0);
        assert!((blur_sigma(96.0) - 96.0).abs() < 0.01);
        assert!(blur_sigma(2.0) > 0.0 && blur_sigma(2.0) < 0.3);
        assert!(blur_sigma(6.0) < 1.5);
        assert!((25.0..=36.0).contains(&blur_sigma(48.0)));
        let mut prev = 0.0;
        for step in 1..=96 {
            let next = blur_sigma(step as f32);
            assert!(next > prev);
            prev = next;
        }
    }
}
