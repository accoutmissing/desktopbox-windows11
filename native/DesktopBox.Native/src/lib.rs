pub mod config;
pub mod geometry;
pub mod index;
pub mod layout;
pub mod management;
pub mod theme;

#[cfg(all(target_os = "windows", feature = "native-backdrop"))]
#[path = "platform/index_watcher.rs"]
pub mod desktop_index;

#[cfg(all(
    target_os = "windows",
    feature = "native-backdrop",
    not(feature = "windows-platform")
))]
#[path = "platform/live_acrylic.rs"]
pub mod live_backdrop;

#[cfg(all(
    target_os = "windows",
    feature = "native-backdrop",
    not(feature = "windows-platform")
))]
#[path = "platform/ole_drag.rs"]
pub mod ole_drag;

#[cfg(all(target_os = "windows", feature = "windows-platform"))]
pub mod platform;
