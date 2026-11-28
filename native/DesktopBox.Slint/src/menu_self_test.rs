//! Tests our own callbacks/composition values; no injected input or OS capture.
use crate::{App, MenuSurface, snapshot, windows_host};
use slint::{ComponentHandle, Timer, winit_030::WinitWindowAccessor};
use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
    task::Poll,
    time::Duration,
};
type TestResult = Result<(), Box<dyn std::error::Error>>;

pub(super) async fn pause(milliseconds: u64) {
    let done = Rc::new(Cell::new(false));
    let waker = Rc::new(RefCell::new(None::<std::task::Waker>));
    let done_timer = done.clone();
    let waker_timer = waker.clone();
    Timer::single_shot(Duration::from_millis(milliseconds), move || {
        done_timer.set(true);
        if let Some(waker) = waker_timer.borrow_mut().take() {
            waker.wake();
        }
    });
    std::future::poll_fn(|context| {
        if done.get() {
            Poll::Ready(())
        } else {
            *waker.borrow_mut() = Some(context.waker().clone());
            Poll::Pending
        }
    })
    .await
}
fn require(ok: bool, message: &str) -> TestResult {
    if ok { Ok(()) } else { Err(message.into()) }
}
fn capture(ui: &MenuSurface, path: &Path) -> TestResult {
    let buffer = ui.window().take_snapshot()?;
    let file = std::fs::File::create(path)?;
    let mut encoder = png::Encoder::new(file, buffer.width(), buffer.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()?
        .write_image_data(buffer.as_bytes())?;
    require(
        buffer.as_slice().first().is_some_and(|p| p.a == 0),
        "菜单圆角外侧不是透明",
    )
}
fn record(ui: &MenuSurface, output: &Option<PathBuf>, name: &str) -> TestResult {
    if let Some(folder) = output {
        capture(ui, &folder.join(name))?;
    }
    Ok(())
}
async fn checks(app: Rc<App>, output: Option<PathBuf>) -> TestResult {
    // Relative waits keep this sequence valid when COM/GPU initialization is slow.
    pause(1600).await;
    // Fractional-DPI rounding must not turn a full-height viewport into a
    // phantom scrollbar. The actual scroll range is authoritative.
    let box_ui = &app.windows[1];
    box_ui.set_collapsed(false);
    box_ui.set_content_height(10_000.0);
    box_ui.set_scroll_maximum(0.0);
    require(!box_ui.get_scrollbar_visible(), "无滚动范围时出现白色竖线")?;
    box_ui.set_scroll_maximum(100.0);
    require(box_ui.get_scrollbar_visible(), "实际溢出时缺少滚动条")?;
    box_ui.set_collapsed(true);
    require(!box_ui.get_scrollbar_visible(), "折叠后仍保留滚动条")?;
    app.publish();
    require(
        box_ui.get_scrollbar_visible() == (app.state.borrow().boxes[1].max_scroll() > 0),
        "呈现层没有采用真实滚动范围",
    )?;
    if let Some(folder) = &output {
        std::fs::create_dir_all(folder)?;
        snapshot(&app.windows[0], &folder.join("box-solid.png"))?;
        snapshot(&app.windows[1], &folder.join("sparse-box.png"))?;
    }
    app.open_menu(0)?;
    for _ in 0..40 {
        pause(50).await;
        if app.menu_ready.get() {
            break;
        }
    }
    pause(150).await;
    require(
        app.menu_ready.get() && app.menu_visible.get(),
        "菜单没有正常显示",
    )?;
    let ui = app.menu.borrow().as_ref().unwrap().clone_strong();
    require(
        ui.window().with_winit_window(windows_host::is_tool_window) == Some(true),
        "菜单任务栏隐藏未生效",
    )?;
    let frame = ui
        .window()
        .with_winit_window(|w| windows_host::backdrop_frame(w, usize::MAX))
        .flatten()
        .ok_or("菜单没有窗口")?;
    let (work, inset) = {
        let state = app.state.borrow();
        (
            state.boxes[0].display.work,
            desktopbox_core::layout::px(12, state.boxes[0].display.dpi),
        )
    };
    require(
        frame.rect.left >= work.left + inset
            && frame.rect.top >= work.top + inset
            && frame.rect.right <= work.right - inset
            && frame.rect.bottom <= work.bottom - inset,
        "菜单超出工作区",
    )?;
    record(&ui, &output, "menu-solid.png")?;
    ui.invoke_command(10);
    require(ui.get_material() == 0, "GPU 不可用，不能把实色回退算成功")?;
    app.backdrops.borrow().verify_blur(24.0, 3)?;
    let identities = app.backdrops.borrow().identities();
    ui.invoke_blur_changed(48.0);
    pause(180).await;
    app.backdrops.borrow().verify_blur(48.0, 3)?;
    require(
        identities == app.backdrops.borrow().identities(),
        "非零调整重建了背景",
    )?;
    ui.invoke_blur_changed(-20.0);
    pause(180).await;
    app.backdrops.borrow().verify_blur(0.0, 0)?;
    require(ui.get_blur_value() == 0.0, "滑条下限未归一化")?;
    record(&ui, &output, "menu-acrylic-0.png")?;
    ui.invoke_blur_changed(200.0);
    pause(180).await;
    app.backdrops.borrow().verify_blur(96.0, 3)?;
    let resumed = app.backdrops.borrow().identities();
    ui.invoke_blur_changed(72.0);
    pause(180).await;
    app.backdrops.borrow().verify_blur(72.0, 3)?;
    require(
        resumed == app.backdrops.borrow().identities(),
        "恢复后非零调整重建了背景",
    )?;
    ui.invoke_blur_changed(96.0);
    pause(180).await;
    require(
        ui.get_material() == 0 && app.windows[0].get_material() == 0,
        "模糊改变了材质/透明度",
    )?;
    require(!app.blur_timer.running(), "模糊计时器未停止")?;
    record(&ui, &output, "menu-acrylic-96.png")?;
    ui.set_page(1);
    ui.set_rename_kind(0);
    ui.set_rename_text("可见中文输入 Abc".into());
    app.place_menu();
    pause(180).await;
    record(&ui, &output, "rename-visible.png")?;
    ui.invoke_rename(ui.get_rename_text(), 0);
    require(
        app.windows[0].get_box_name().as_str() == "可见中文输入 Abc",
        "重命名未发布至模型",
    )?;
    ui.invoke_reset_page();
    app.place_menu();
    app.windows[0].invoke_command(1);
    pause(360).await;
    require(!app.animation_timer.running(), "折叠动画未停止")?;
    record(&ui, &output, "menu-collapsed-owner.png")?;
    require(
        ui.window().size().height > app.windows[0].window().size().height,
        "菜单被折叠盒子裁切",
    )?;
    // Render a shorter viewport without changing actual monitor configuration.
    let scale = ui.window().scale_factor();
    ui.window().set_size(slint::LogicalSize::new(288.0, 380.0));
    ui.set_menu_scroll_y(-250.0);
    pause(180).await;
    require(
        (ui.window().size().height as f32 / scale - 380.0).abs() < 2.0,
        "短视口未生效",
    )?;
    record(&ui, &output, "menu-short-bottom.png")?;
    ui.set_page(2);
    app.place_menu();
    pause(180).await;
    record(&ui, &output, "menu-about.png")?;
    app.close_menu();
    app.backdrops.borrow().verify_blur(96.0, 2)?;
    app.command(0, 12);
    app.backdrops.borrow().verify_blur(96.0, 0)?;
    require(!app.menu_visible.get(), "菜单关闭失败")?;
    app.open_menu(1)?;
    pause(220).await;
    require(
        app.menu_visible.get() && ui.get_box_name() == app.windows[1].get_box_name(),
        "菜单重开未绑定另一盒子",
    )?;
    app.close_menu();
    app.command(0, 10);
    app.blur_changed(24.0);
    app.windows[0].invoke_command(1);
    pause(360).await;
    let hold = crate::argument("--test-hold-ms")
        .and_then(|p| p.to_string_lossy().parse::<u64>().ok())
        .unwrap_or(0)
        .min(60000);
    pause(100 + hold).await;
    app.backdrops.borrow().verify_blur(24.0, 2)?;
    require(
        !app.blur_timer.running() && !app.animation_timer.running(),
        "空闲仍有应用更新计时器",
    )?;
    app.command(0, 12);
    app.backdrops.borrow().verify_blur(24.0, 0)?;
    println!(
        "MENU-TEST OK: overflow-only scrollbar, collapsed scrollbar hidden, tool window, work clamp, zero removes backdrop, GPU 24/48/72/96, stable nonzero hosts, rename, short viewport, About, re-open, cleanup, stopped timers"
    );
    slint::quit_event_loop()?;
    Ok(())
}
pub(super) fn schedule(app: &Rc<App>, output: Option<PathBuf>) {
    let app = app.clone();
    slint::spawn_local(async move {
        if let Err(error) = checks(app, output).await {
            eprintln!("MENU-TEST FAILED: {error}");
            std::process::exit(1);
        }
    })
    .expect("menu test requires an active event loop");
}
