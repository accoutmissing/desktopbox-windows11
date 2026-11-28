//! Explicit isolated service regression; only our own callbacks/windows and
//! freshly created fixture files. This does not simulate Win+D or capture DWM.
use crate::{App, config, menu_self_test::pause, shell, state, windows_host};
use desktopbox_core::{config::AppConfig, management};
use slint::{ComponentHandle, winit_030::WinitWindowAccessor};
use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};
type TestResult = Result<(), Box<dyn std::error::Error>>;
const MARKER: &str = "isolated-integration-0.3.4";
thread_local! { static ERROR: RefCell<Option<String>> = const { RefCell::new(None) }; }
fn require(ok: bool, message: &str) -> TestResult {
    if ok { Ok(()) } else { Err(message.into()) }
}
pub fn prepare(
    display: state::Display,
    profile: &Path,
    output: &Path,
    reopen: bool,
) -> Result<AppConfig, Box<dyn std::error::Error>> {
    require(
        output.is_absolute() && profile == output.join("boxes.json"),
        "服务自检要求绝对新目录 --test-output，--profile 必须是该目录的 boxes.json",
    )?;
    if reopen {
        let value = config::load(profile)?;
        require(
            value
                .source_document
                .as_ref()
                .and_then(|d| d.get("testMarker"))
                .and_then(serde_json::Value::as_str)
                == Some(MARKER),
            "不是隔离自检配置，拒绝修改",
        )?;
        require(output.join("desktop-fixture").is_dir(), "缺少隔离索引目录")?;
        return Ok(value);
    }
    require(!output.try_exists()?, "服务自检目录必须尚不存在，拒绝覆盖")?;
    fs::create_dir_all(output.parent().ok_or("没有测试父目录")?)?;
    fs::create_dir(output)?;
    fs::create_dir(output.join("desktop-fixture"))?;
    let mut value = state::demo(display);
    let first = &mut value.boxes[0];
    first.key = Some("box.organize".into());
    first.items.clear();
    first.tabs.clear();
    for (name, key) in [("文件夹", "cat.folder"), ("文档", "cat.docs")] {
        let mut tab = management::new_tab(name);
        tab.key = Some(key.into());
        first.tabs.push(tab);
    }
    let first_id = first.id.clone();
    let mut raw = serde_json::to_value(&value)?;
    raw["testMarker"] = MARKER.into();
    raw["settings"]["unknownSetting"] = 17.into();
    raw["boxes"][0]["unknownBox"] = true.into();
    raw["slintSession"] = serde_json::json!({ first_id: { "unknownSession": 23 }});
    value.source_document = Some(raw);
    Ok(value)
}
fn present(app: &App, name: &str) -> bool {
    app.state.borrow().boxes[0]
        .config
        .tabs
        .iter()
        .flat_map(|t| &t.items)
        .any(|i| i.display_name == name)
}
async fn wait_index(app: &App, name: &str, exists: bool) -> TestResult {
    for _ in 0..60 {
        if present(app, name) == exists {
            return Ok(());
        }
        pause(50).await;
    }
    Err(format!("索引未更新：{name}, exists={exists}").into())
}
fn verify_profile(app: &App, output: &Path) -> TestResult {
    app.flush_save()?;
    let loaded = config::load(&output.join("boxes.json"))?;
    let doc = loaded.source_document.as_ref().ok_or("缺少原始配置")?;
    require(
        doc["testMarker"] == MARKER
            && doc["settings"]["unknownSetting"] == 17
            && doc["boxes"][0]["unknownBox"] == true,
        "迁移丢失未知配置字段",
    )?;
    require(
        doc["slintSession"][&loaded.boxes[0].id]["unknownSession"] == 23,
        "会话元数据丢失",
    )?;
    let rebuilt = state::AppState::new(loaded, &app.displays.borrow())?;
    let current = app.state.borrow();
    require(
        rebuilt.boxes[0].config.display_name() == "持久化测试"
            && rebuilt.boxes[0].config.view_mode == 3
            && rebuilt.boxes[0].active_tab == 1
            && (rebuilt.source.settings.acrylic_blur_radius - 72.0).abs() < 0.01
            && !rebuilt.source.settings.enable_box_snap
            && !rebuilt.source.settings.enable_resize_follow,
        "布局或设置未恢复",
    )?;
    for (a, b) in rebuilt.boxes.iter().zip(&current.boxes) {
        let shown = b.edge_dock.map_or(b.rect, |d| d.shown);
        require(
            a.edge_dock.map_or(a.rect, |d| d.shown) == shown,
            "重启布局发生漂移",
        )?;
    }
    Ok(())
}
async fn checks(app: Rc<App>, output: PathBuf, reopen: bool) -> TestResult {
    pause(1800).await;
    require(app.ready.borrow().iter().all(|r| *r), "窗口尚未准备就绪")?;
    require(
        app.shell
            .borrow()
            .as_ref()
            .is_some_and(|r| r.tray_registered()),
        "真实托盘注册失败",
    )?;
    let desktop = shell::desktop();
    require(!desktop.is_invalid(), "当前系统没有 Explorer 桌面宿主")?;
    for ui in &app.windows {
        let okay = ui.window().with_winit_window(|w| {
            use windows::Win32::UI::WindowsAndMessaging::{
                GWL_STYLE, GWLP_HWNDPARENT, GetWindowLongPtrW, WS_CHILD,
            };
            let hwnd = windows_host::native_handle(w).unwrap();
            windows_host::is_tool_window(w)
                && unsafe { GetWindowLongPtrW(hwnd, GWLP_HWNDPARENT) } == desktop.0 as isize
                && unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } & WS_CHILD.0 as isize == 0
        });
        require(okay == Some(true), "桌面所有者或顶层窗口/任务栏样式不正确")?;
    }
    if reopen {
        verify_profile(&app, &output)?;
        require(
            app.state.borrow().boxes[0].config.is_collapsed,
            "第二进程未恢复折叠状态",
        )?;
        require(
            app.state.borrow().boxes[0].edge_dock.is_some(),
            "第二进程未恢复边缘状态",
        )?;
        println!(
            "INTEGRATION-REOPEN OK: actual profile reload, active tab, layout, settings, metadata, tray, desktop-owned top-level tool windows"
        );
        return Ok(());
    }
    let root = output.join("desktop-fixture");
    fs::write(root.join("added.txt"), b"isolated index fixture")?;
    wait_index(&app, "added.txt", true).await?;
    fs::rename(root.join("added.txt"), root.join("renamed.txt"))?;
    wait_index(&app, "renamed.txt", true).await?;
    wait_index(&app, "added.txt", false).await?;
    fs::remove_file(root.join("renamed.txt"))?;
    wait_index(&app, "renamed.txt", false).await?;
    require(
        app.state.borrow().boxes[1].items().len() == 2,
        "自动索引错误影响手动盒子",
    )?;
    app.windows[0].invoke_rename("持久化测试".into(), 0);
    app.command(0, 33);
    app.command(0, 13);
    app.command(0, 14);
    app.windows[0].invoke_select_tab(1);
    app.command(0, 11);
    app.blur_changed(72.0);
    pause(400).await;
    app.shell_event(shell::Event::Command(shell::HIDE));
    require(
        app.windows.iter().all(|ui| {
            ui.window()
                .with_winit_window(|w| w.is_visible() == Some(false))
                == Some(true)
        }),
        "隐藏命令未隐藏全部内容窗口",
    )?;
    app.backdrops.borrow().verify_blur(72.0, 0)?;
    app.shell_event(shell::Event::Command(shell::SHOW));
    pause(200).await;
    app.backdrops.borrow().verify_blur(72.0, 2)?;
    app.shell_event(shell::Event::Command(shell::SETTINGS));
    pause(300).await;
    require(
        app.menu_visible.get() && app.menu_ready.get(),
        "托盘设置命令未打开菜单",
    )?;
    app.close_menu();
    let hold = crate::argument("--test-hold-ms")
        .and_then(|p| p.to_string_lossy().parse::<u64>().ok())
        .unwrap_or(0)
        .min(60000);
    if hold > 0 {
        app.flush_save()?;
        require(
            !app.save_timer.running()
                && !app.animation_timer.running()
                && !app.blur_timer.running(),
            "服务采样前计时器未停止",
        )?;
        println!(
            "INTEGRATION IDLE: two expanded boxes, blur 72, sleeping watcher/writer, hold={hold}"
        );
        pause(hold).await;
    }
    app.windows[0]
        .window()
        .with_winit_window(|w| w.set_minimized(true));
    pause(180).await;
    app.refresh_desktop(0);
    pause(180).await;
    require(
        app.windows[0]
            .window()
            .with_winit_window(|w| w.is_minimized() == Some(false))
            == Some(true),
        "自身窗口最小化后未能恢复",
    )?;
    // Exercise session flush during the actual fold, not just after it settles.
    app.windows[0].invoke_command(1);
    pause(80).await;
    app.shell_event(shell::Event::FlushSession);
    pause(350).await;
    verify_profile(&app, &output)?;
    // Desktop/minimize recovery must not demote a docked edge box.
    let captured = app.state.borrow().capture_edge_group(0);
    let targets =
        app.state
            .borrow_mut()
            .dock_edge(0, &captured, desktopbox_core::layout::ScreenEdge::Right);
    app.state.borrow_mut().commit_layout();
    app.start_animation(targets, false);
    pause(350).await;
    app.windows[0]
        .window()
        .with_winit_window(|w| w.set_minimized(true));
    pause(180).await;
    app.refresh_desktop(0);
    pause(180).await;
    require(
        app.windows[0].window().with_winit_window(|w| {
            w.is_minimized() == Some(false)
                && windows_host::native_handle(w).is_some_and(windows_host::is_topmost_handle)
        }) == Some(true),
        "边缘盒子恢复时被降层或仍最小化",
    )?;
    verify_profile(&app, &output)?;
    require(
        !app.save_timer.running() && !app.animation_timer.running() && !app.blur_timer.running(),
        "空闲时更新计时器未停止",
    )?;
    require(output.join("boxes.json.bak").is_file(), "未生成配置备份")?;
    println!(
        "INTEGRATION OK: real change notifications add/rename/delete; tray registration; own hide/show/settings/minimize recovery; mid-fold session flush; atomic profile/metadata/layout/settings roundtrip; idle timers stopped"
    );
    Ok(())
}
pub fn schedule(app: &Rc<App>, output: PathBuf, reopen: bool) {
    let app = app.clone();
    slint::spawn_local(async move {
        if let Err(error) = checks(app, output, reopen).await {
            eprintln!("INTEGRATION FAILED: {error}");
            ERROR.with(|slot| *slot.borrow_mut() = Some(error.to_string()));
        }
        let _ = slint::quit_event_loop();
    })
    .expect("service test requires UI event loop");
}
pub fn result() -> TestResult {
    ERROR.with(|slot| slot.borrow_mut().take().map_or(Ok(()), |e| Err(e.into())))
}
