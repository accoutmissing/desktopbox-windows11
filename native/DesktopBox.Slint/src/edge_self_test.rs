//! Isolated own-app callback/HWND tests, not injected mouse input or OS capture.
use crate::{App, DesktopBox, menu_self_test::pause, snapshot, windows_host};
use desktopbox_core::layout::{ScreenEdge, px};
use slint::{ComponentHandle, winit_030::WinitWindowAccessor};
use std::{
    path::{Path, PathBuf},
    rc::Rc,
};
type TestResult = Result<(), Box<dyn std::error::Error>>;

fn require(ok: bool, message: &str) -> TestResult {
    if ok { Ok(()) } else { Err(message.into()) }
}
fn capture_hidden(ui: &DesktopBox, path: &Path) -> TestResult {
    let buffer = ui.window().take_snapshot()?;
    let file = std::fs::File::create(path)?;
    let mut encoder = png::Encoder::new(file, buffer.width(), buffer.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()?
        .write_image_data(buffer.as_bytes())?;
    Ok(())
}
fn check_strip(app: &App, index: usize, edge: ScreenEdge) -> TestResult {
    let (visible, native, dpi, work) = {
        let state = app.state.borrow();
        let b = &state.boxes[index];
        (
            b.visible_rect().ok_or("边缘没有可见条")?,
            b.native_rect(),
            b.display.dpi,
            b.display.work,
        )
    };
    require(
        native.intersection(work) == Some(native),
        "内容 HWND 跨入另一显示器",
    )?;
    let extent = if edge == ScreenEdge::Top {
        visible.height()
    } else {
        visible.width()
    };
    require(extent == px(8, dpi), "可见边缘条不是 8 DIP")?;
    let window = app.windows[index].window();
    require(
        window.with_winit_window(windows_host::is_topmost) == Some(true),
        "内容没有全局置顶",
    )?;
    require(
        window
            .with_winit_window(windows_host::visible_region)
            .flatten()
            == Some(visible.offset(-native.left, -native.top)),
        "实际 HWND 裁切区域不匹配",
    )?;
    app.backdrops.borrow().verify_topmost(index, true)?;
    app.backdrops
        .borrow()
        .verify_region(index, Some(visible.offset(-native.left, -native.top)))?;
    require(
        !app.animation_timer.running() && app.animation.borrow().is_none(),
        "边缘动画结束后定时器仍在运行",
    )
}
fn check_undocked(app: &App, index: usize) -> TestResult {
    require(
        app.state.borrow().boxes[index].edge_dock.is_none(),
        "拖出后仍有边缘状态",
    )?;
    let window = app.windows[index].window();
    require(
        window.with_winit_window(windows_host::is_topmost) == Some(false),
        "拖出后内容仍置顶",
    )?;
    require(
        window
            .with_winit_window(windows_host::visible_region)
            .flatten()
            .is_none(),
        "拖出后仍有 HWND 裁切",
    )?;
    app.backdrops.borrow().verify_topmost(index, false)?;
    app.backdrops.borrow().verify_region(index, None)?;
    Ok(())
}
async fn checks(app: Rc<App>, output: Option<PathBuf>) -> TestResult {
    pause(1600).await;
    if let Some(folder) = &output {
        std::fs::create_dir_all(folder)?;
    }
    let (original, display) = {
        let state = app.state.borrow();
        (
            state.boxes.iter().map(|b| b.rect).collect::<Vec<_>>(),
            state.boxes[0].display,
        )
    };
    let work = display.work.clamp_inside(display.work, px(12, display.dpi));
    let outside = (display.work.left, display.work.bottom - 1);
    app.command(0, 10);
    app.state.borrow_mut().source.settings.enable_box_snap = false;
    for (edge, name) in [
        (ScreenEdge::Left, "left"),
        (ScreenEdge::Right, "right"),
        (ScreenEdge::Top, "top"),
    ] {
        let r = original[0];
        let frame = match edge {
            ScreenEdge::Left => r.offset(work.left - r.left, 0),
            ScreenEdge::Right => r.offset(work.right - r.right, 0),
            ScreenEdge::Top => r.offset(0, work.top - r.top),
        };
        app.state.borrow_mut().boxes[0].rect = frame;
        app.apply_frames();
        app.publish();
        let start = (
            frame.left + px(160, display.dpi),
            frame.top + px(40, display.dpi),
        );
        let delta = match edge {
            ScreenEdge::Left => (-px(40, display.dpi), 0),
            ScreenEdge::Right => (px(40, display.dpi), 0),
            ScreenEdge::Top => (0, -px(40, display.dpi)),
        };
        app.pointer_step(0, 0, None, start);
        app.pointer_step(0, 1, None, (start.0 + delta.0, start.1 + delta.1));
        let commits_before = app.clip_commit_count.get();
        let region_updates_before = app.backdrops.borrow().region_updates();
        app.finish_pointer_drag();
        app.edge_hover(0);
        let pending_hover = app.edge_hover_pending.get();
        require(pending_hover == Some(0), "缩入过渡期间没有保留悬停请求")?;
        pause(80).await;
        require(app.animation_timer.running(), "缺少缩入动画中间帧")?;
        app.backdrops.borrow().verify_region(0, None)?;
        app.backdrops
            .borrow()
            .verify_geometry(0, app.state.borrow().boxes[0].native_rect())?;
        require(
            app.windows[0]
                .window()
                .with_winit_window(windows_host::visible_region)
                .flatten()
                .is_none(),
            "动画中仍在逐帧裁切原生内容区域",
        )?;
        pause(270).await;
        check_strip(&app, 0, edge)?;
        require(
            app.backdrops.borrow().region_updates() - region_updates_before <= 1,
            "缩入动画逐帧裁切背景区域",
        )?;
        // A queued cursor event from the larger animation HWND must not reveal
        // a hidden box while the physical cursor is outside its activation strip.
        app.edge_hover_at(0, Some(outside));
        require(app.animation.borrow().is_none(), "过期鼠标事件误触发弹出")?;
        app.edge_hover_at(0, None);
        require(
            app.animation.borrow().is_none(),
            "无法读取鼠标位置时误触发弹出",
        )?;
        require(
            app.clip_commit_count.get() - commits_before <= 1,
            "缩入动画反复提交了原生裁切",
        )?;
        require(
            app.pending_regions.borrow().iter().all(|r| r.is_none()),
            "动画结束后仍有待提交区域",
        )?;
        if let Some(folder) = &output {
            capture_hidden(&app.windows[0], &folder.join(format!("hidden-{name}.png")))?;
        }
        let strip = app.state.borrow().boxes[0].visible_rect().unwrap();
        let region_updates_before = app.backdrops.borrow().region_updates();
        app.complete_edge_hover(
            pending_hover,
            Some((
                strip.left + strip.width() / 2,
                strip.top + strip.height() / 2,
            )),
        );
        let reveal_commits = app.clip_commit_count.get();
        let backdrop_resizes_before = app.backdrops.borrow().resize_updates();
        let backdrop_identities = app.backdrops.borrow().identities();
        pause(80).await;
        app.backdrops.borrow().verify_region(0, None)?;
        app.backdrops
            .borrow()
            .verify_geometry(0, app.state.borrow().boxes[0].native_rect())?;
        require(
            app.windows[0]
                .window()
                .with_winit_window(windows_host::visible_region)
                .flatten()
                .is_none(),
            "展开时没有恢复完整 GPU 可绘区域",
        )?;
        pause(270).await;
        app.backdrops.borrow().verify_region(0, None)?;
        require(
            app.backdrops.borrow().region_updates() - region_updates_before <= 1,
            "弹出动画逐帧裁切背景区域",
        )?;
        app.backdrops
            .borrow()
            .verify_geometry(0, app.state.borrow().boxes[0].native_rect())?;
        require(
            app.backdrops.borrow().identities() == backdrop_identities,
            "弹出时重建了磨砂背景宿主",
        )?;
        require(
            app.backdrops.borrow().resize_updates() == backdrop_resizes_before,
            "弹出动画仍在逐帧缩放背景 HWND",
        )?;
        require(
            app.clip_commit_count.get() - reveal_commits <= 1,
            "展开动画反复提交了原生裁切",
        )?;
        require(
            app.state.borrow().boxes[0]
                .edge_dock
                .is_some_and(|d| d.revealed),
            "悬停没有展开",
        )?;
        if let Some(folder) = &output {
            snapshot(
                &app.windows[0],
                &folder.join(format!("revealed-{name}.png")),
            )?;
        }
        app.open_menu(0)?;
        pause(220).await;
        let group = app.state.borrow().boxes[0].edge_dock.unwrap().group;
        app.edge_hide_if_outside(group, Some(outside));
        require(
            app.animation.borrow().is_none(),
            "操作所属菜单时不应自动缩入",
        )?;
        let menu = app.menu.borrow().as_ref().unwrap().clone_strong();
        require(
            menu.window().with_winit_window(windows_host::is_topmost) == Some(true),
            "边缘盒子的菜单没有置顶",
        )?;
        app.close_menu();
        app.edge_hide_if_outside(group, Some(outside));
        pause(350).await;
        check_strip(&app, 0, edge)?;
        for _ in 0..3 {
            let strip = app.state.borrow().boxes[0].visible_rect().unwrap();
            let inside = (
                strip.left + strip.width() / 2,
                strip.top + strip.height() / 2,
            );
            let resizes = app.backdrops.borrow().resize_updates();
            let region_updates = app.backdrops.borrow().region_updates();
            let identities = app.backdrops.borrow().identities();
            app.edge_hover_at(0, Some(inside));
            pause(80).await;
            require(app.animation_timer.running(), "反复弹出缺少动画中间帧")?;
            app.backdrops.borrow().verify_region(0, None)?;
            app.backdrops
                .borrow()
                .verify_geometry(0, app.state.borrow().boxes[0].native_rect())?;
            pause(270).await;
            app.edge_hide_if_outside(group, Some(outside));
            // A stale event in the transparent full HWND must not reopen it.
            app.edge_hover_at(0, Some(outside));
            pause(350).await;
            check_strip(&app, 0, edge)?;
            require(
                app.backdrops.borrow().region_updates() - region_updates <= 2,
                "一轮弹出/缩回反复裁切了背景区域",
            )?;
            require(
                app.backdrops.borrow().resize_updates() == resizes,
                "反复动画缩放了背景宿主",
            )?;
            require(
                app.backdrops.borrow().identities() == identities,
                "反复动画重建了背景宿主",
            )?;
        }
        // An unrelated box's movement must not expand a hidden box's native
        // input footprint. Only members actually moving may unclip for rendering.
        let targets = app
            .state
            .borrow()
            .boxes
            .iter()
            .enumerate()
            .map(|(i, b)| {
                if i == 1 {
                    b.rect
                        .offset(px(10, display.dpi), 0)
                        .clamp_inside(b.display.work, 0)
                } else {
                    b.rect
                }
            })
            .collect();
        let region_updates = app.backdrops.borrow().region_updates();
        app.start_animation(targets, false);
        pause(80).await;
        let (visible, native) = {
            let state = app.state.borrow();
            (
                state.boxes[0].visible_rect().unwrap(),
                state.boxes[0].native_rect(),
            )
        };
        let strip_region = Some(visible.offset(-native.left, -native.top));
        app.backdrops.borrow().verify_region(0, strip_region)?;
        require(
            app.windows[0]
                .window()
                .with_winit_window(windows_host::visible_region)
                .flatten()
                == strip_region,
            "其他盒子动画使缩入盒子的内容层恢复整块命中区域",
        )?;
        pause(270).await;
        check_strip(&app, 0, edge)?;
        require(
            app.backdrops.borrow().region_updates() == region_updates,
            "无关动画反复裁切隐藏背景",
        )?;
        // Same path as a real drag start: undock before applying pointer deltas.
        app.pointer_step(0, 0, None, start);
        app.pointer_step(0, 2, None, start);
        pause(80).await;
        check_undocked(&app, 0)?;
    }
    for edge in [ScreenEdge::Left, ScreenEdge::Right, ScreenEdge::Top] {
        let dx = match edge {
            ScreenEdge::Right => work.right - original[0].right,
            _ => work.left - original[0].left,
        };
        let dy = if edge == ScreenEdge::Top {
            work.top - original[0].top
        } else {
            0
        };
        {
            let mut state = app.state.borrow_mut();
            state.source.settings.enable_box_snap = true;
            for (b, r) in state.boxes.iter_mut().zip(&original) {
                b.rect = r.offset(dx, dy);
            }
        }
        app.apply_frames();
        app.publish();
        let frame = app.state.borrow().boxes[0].rect;
        let start = (
            frame.left + px(160, display.dpi),
            frame.top + px(40, display.dpi),
        );
        let delta = match edge {
            ScreenEdge::Left => (-px(40, display.dpi), 0),
            ScreenEdge::Right => (px(40, display.dpi), 0),
            ScreenEdge::Top => (0, -px(40, display.dpi)),
        };
        app.pointer_step(0, 0, None, start);
        app.pointer_step(0, 2, None, (start.0 + delta.0, start.1 + delta.1));
        pause(350).await;
        require(
            app.state
                .borrow()
                .boxes
                .iter()
                .all(|b| b.edge_dock.is_some()),
            "吸附组没有一起缩入",
        )?;
        let mut activation = None;
        for index in 0..app.windows.len() {
            if app.state.borrow().boxes[index].visible_rect().is_some() {
                activation = Some(index);
                check_strip(&app, index, edge)?;
            } else {
                // Top-docked vertical stacks may leave only the bottom member
                // visible. Fully hidden members must have no native background.
                let window = app.windows[index].window();
                require(
                    window.with_winit_window(windows_host::is_topmost) == Some(true),
                    "完全缩入的成员丢失置顶状态",
                )?;
                require(
                    window
                        .with_winit_window(|w| windows_host::backdrop_frame(w, index))
                        .flatten()
                        .is_none(),
                    "完全缩入的成员 HWND 仍可见",
                )?;
                require(
                    !app.backdrops
                        .borrow()
                        .identities()
                        .iter()
                        .any(|(key, _)| *key == index),
                    "完全缩入的成员保留了背景宿主",
                )?;
            }
        }
        app.edge_hover(activation.ok_or("吸附组没有激活条")?);
        pause(350).await;
        {
            let state = app.state.borrow();
            require(
                state
                    .boxes
                    .iter()
                    .all(|b| b.edge_dock.is_some_and(|d| d.revealed)),
                "吸附组没有一起展开",
            )?;
            require(
                state.boxes[1].rect.top - state.boxes[0].rect.bottom == px(12, display.dpi),
                "展开后吸附间距丢失",
            )?;
        }
        app.pointer_step(0, 0, None, start);
        app.pointer_step(0, 2, None, start);
        pause(80).await;
        for index in 0..app.windows.len() {
            check_undocked(&app, index)?;
        }
    }
    app.command(0, 12);
    #[cfg(all(feature = "gpu-opengl", not(feature = "gpu-d3d")))]
    require(
        app.edge_pixel_checks.get() > 0,
        "没有检查实际窗口 GPU 帧缓冲",
    )?;
    println!(
        "edge-animation GPU alpha checks={}",
        app.edge_pixel_checks.get()
    );
    require(
        app.backdrops.borrow().verify_blur(0.0, 0).is_ok(),
        "实色模式仍有背景宿主",
    )?;
    println!(
        "EDGE-TEST OK: top/left/right, fixed-size reused backdrop targets, repeated hover/re-hide, stale cursor events ignored, uncropped GPU drawable during animation, cached transition-only regions, content+background 8-DIP settled clip, unrelated animations preserve hidden input footprints, topmost, menu guard, groups, stopped timers, undock reset"
    );
    slint::quit_event_loop()?;
    Ok(())
}
pub fn schedule(app: &Rc<App>, output: Option<PathBuf>) {
    let app = app.clone();
    if let Err(error) = slint::spawn_local(async move {
        if let Err(error) = checks(app, output).await {
            eprintln!("EDGE-TEST FAILED: {error}");
            std::process::exit(1);
        }
    }) {
        eprintln!("EDGE-TEST FAILED: {error}");
        std::process::exit(1);
    }
}
