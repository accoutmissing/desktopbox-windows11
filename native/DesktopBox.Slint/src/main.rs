#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod backdrop;
mod dnd;
mod edge_self_test;
mod icon_extractor;
mod integration_test;
mod menu_self_test;
mod persistence;
mod presenter;
mod render_sync;
mod shell;
mod shell_menu;
mod state;
mod windows_host;
use desktopbox_core::{
    config, geometry::RectI32, layout::ResizeEdges, management, theme::MaterialStyle,
};
use presenter::{Icons, Presentation};
use slint::{
    ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel,
    winit_030::{EventResult, WinitWindowAccessor, winit},
};
use state::{AppState, Display};
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};
use winit::{
    event::{ElementState, MouseButton, WindowEvent},
    platform::windows::WindowAttributesExtWindows,
};
slint::include_modules!();

struct Animation {
    started: Instant,
    origins: Vec<RectI32>,
    targets: Vec<RectI32>,
    defer_collapse: bool,
}
impl Animation {
    fn moves_edge(&self, index: usize) -> bool {
        !self.defer_collapse
            && self
                .origins
                .get(index)
                .zip(self.targets.get(index))
                .is_some_and(|(origin, target)| origin != target)
    }
}
#[derive(Clone)]
struct PointerDrag {
    active: usize,
    start: (i32, i32),
    rect: RectI32,
    edges: Option<ResizeEdges>,
    display: Display,
    captured: Vec<(usize, RectI32)>,
    candidate: Option<desktopbox_core::layout::ScreenEdge>,
}
struct App {
    writer: Option<persistence::Writer>,
    save_timer: Timer,
    shell: RefCell<Option<shell::Runtime>>,
    desktop_timer: Timer,
    hidden: Cell<bool>,
    session_ending: Cell<bool>,
    state: RefCell<AppState>,
    backdrops: RefCell<backdrop::Backdrops>,
    syncing_backdrop: Cell<bool>,
    blur_timer: Timer,
    windows: Vec<DesktopBox>,
    menu: RefCell<Option<MenuSurface>>,
    menu_active: Cell<usize>,
    menu_ready: Cell<bool>,
    menu_visible: Cell<bool>,
    menu_had_focus: Cell<bool>,
    menu_generation: Cell<u64>,
    // Callback tests may run in the background. Native focus dismissal is a
    // separate manual test, not a dependency of the renderer/GPU property suite.
    menu_test_mode: bool,
    presentations: Vec<Presentation>,
    icons: RefCell<Icons>,
    ready: RefCell<Vec<bool>>,
    updating: Cell<bool>,
    animation: RefCell<Option<Animation>>,
    animation_timer: Timer,
    pointer_drag: RefCell<Option<PointerDrag>>,
    tab_generation: RefCell<Vec<u64>>,
    displays: RefCell<Vec<Display>>,
    clipped_regions: RefCell<Vec<Option<RectI32>>>,
    // Outer Some is a pending update; inner None restores the full region.
    pending_regions: RefCell<Vec<Option<Option<RectI32>>>>,
    clip_commit_count: Cell<u64>,
    edge_pixel_test: Cell<bool>,
    edge_pixel_checks: Cell<u64>,
    edge_leave_generation: RefCell<std::collections::HashMap<u64, u64>>,
    edge_event_sequence: Cell<u64>,
    edge_hover_pending: Cell<Option<usize>>,
    allow_desktop_icon_toggle: bool,
    icons_hidden: Cell<bool>,
    drop_registrations: RefCell<Vec<Option<desktopbox_core::ole_drag::Registration>>>,
}
impl App {
    fn create(
        state: AppState,
        displays: Vec<Display>,
        menu_test_mode: bool,
        allow_desktop_icon_toggle: bool,
        writer: Option<persistence::Writer>,
    ) -> Result<Rc<Self>, Box<dyn std::error::Error>> {
        let windows = (0..state.boxes.len())
            .map(|_| DesktopBox::new())
            .collect::<Result<Vec<_>, _>>()?;
        let presentations = windows.iter().map(Presentation::new).collect();
        let count = windows.len();
        let initial_icons_hidden = if allow_desktop_icon_toggle {
            shell::desktop_icons_hidden()
        } else {
            false
        };
        let app = Rc::new(Self {
            writer,
            save_timer: Timer::default(),
            shell: RefCell::new(None),
            desktop_timer: Timer::default(),
            hidden: Cell::new(false),
            session_ending: Cell::new(false),
            state: RefCell::new(state),
            backdrops: RefCell::new(backdrop::Backdrops::default()),
            syncing_backdrop: Cell::new(false),
            blur_timer: Timer::default(),
            windows,
            menu: RefCell::new(None),
            menu_active: Cell::new(0),
            menu_ready: Cell::new(false),
            menu_visible: Cell::new(false),
            menu_had_focus: Cell::new(false),
            menu_generation: Cell::new(0),
            menu_test_mode,
            presentations,
            icons: RefCell::new(Icons::new()?),
            ready: RefCell::new(vec![false; count]),
            updating: Cell::new(false),
            animation: RefCell::new(None),
            animation_timer: Timer::default(),
            pointer_drag: RefCell::new(None),
            tab_generation: RefCell::new(vec![0; count]),
            displays: RefCell::new(displays),
            clipped_regions: RefCell::new(vec![None; count]),
            pending_regions: RefCell::new(vec![None; count]),
            clip_commit_count: Cell::new(0),
            edge_pixel_test: Cell::new(false),
            edge_pixel_checks: Cell::new(0),
            edge_leave_generation: RefCell::new(std::collections::HashMap::new()),
            edge_event_sequence: Cell::new(0),
            edge_hover_pending: Cell::new(None),
            allow_desktop_icon_toggle,
            icons_hidden: Cell::new(initial_icons_hidden),
            drop_registrations: RefCell::new((0..count).map(|_| None).collect()),
        });
        {
            let weak_drop = Rc::downgrade(&app);
            let weak_collapsed = Rc::downgrade(&app);
            let weak_menu = Rc::downgrade(&app);
            dnd::set_callbacks(
                Rc::new(move |payload| {
                    if let Some(app) = weak_drop.upgrade() {
                        app.handle_drop(payload);
                    }
                }),
                Rc::new(move |box_index| {
                    weak_collapsed.upgrade().is_some_and(|app| {
                        app.state
                            .borrow()
                            .boxes
                            .get(box_index)
                            .is_some_and(|b| b.config.is_collapsed)
                    })
                }),
            );
            shell_menu::set_handler(Rc::new(move |box_index, action| {
                if let Some(app) = weak_menu.upgrade() {
                    app.handle_file_menu_action(box_index, action);
                }
            }));
        }
        for (index, ui) in app.windows.iter().enumerate() {
            let weak = Rc::downgrade(&app);
            ui.window().set_rendering_notifier(move |phase, api| {
                if let Some(app) = weak.upgrade() {
                    if matches!(phase, slint::RenderingState::BeforeRendering) {
                        app.commit_clip_before_render(index, api);
                    } else if matches!(phase, slint::RenderingState::AfterRendering)
                        && app.edge_pixel_test.get()
                    {
                        app.check_edge_pixels(index, api);
                    }
                }
            })?;
            let weak = Rc::downgrade(&app);
            ui.on_command(move |command| {
                if let Some(app) = weak.upgrade() {
                    app.command(index, command);
                }
            });
            let weak = Rc::downgrade(&app);
            ui.on_select_tab(move |tab| {
                if let Some(app) = weak.upgrade() {
                    app.switch_tab(index, tab);
                }
            });
            let weak = Rc::downgrade(&app);
            ui.on_file_click(move |file, ctrl, shift| {
                if let Some(app) = weak.upgrade() {
                    app.state.borrow_mut().boxes[index].select(file.max(0) as usize, ctrl, shift);
                    app.publish();
                }
            });
            let weak = Rc::downgrade(&app);
            ui.on_file_open(move |file| {
                if let Some(app) = weak.upgrade() {
                    let path = app.state.borrow().boxes[index]
                        .items()
                        .get(file.max(0) as usize)
                        .map(|i| i.target_path.clone());
                    if let Some(path) = path
                        && let Err(error) = windows_host::open_file(&path)
                    {
                        windows_host::show_error(&error);
                    }
                }
            });
            let weak = Rc::downgrade(&app);
            ui.on_file_context_menu(move |file| {
                if let Some(app) = weak.upgrade() {
                    app.open_file_context_menu(index, file);
                }
            });
            let weak = Rc::downgrade(&app);
            ui.on_file_drag_start(move |file| {
                if let Some(app) = weak.upgrade() {
                    app.start_file_drag(index, file);
                }
            });
            let weak = Rc::downgrade(&app);
            ui.on_rename(move |name, kind| {
                if let Some(app) = weak.upgrade() {
                    let mut state = app.state.borrow_mut();
                    let b = &mut state.boxes[index];
                    if kind == 0 {
                        management::rename_box(&mut b.config, &name);
                    } else if let Some(tab) = b.config.tabs.get_mut(b.active_tab) {
                        management::rename_tab(tab, &name);
                    }
                    drop(state);
                    app.publish();
                    app.queue_save();
                }
            });
            let weak = Rc::downgrade(&app);
            ui.on_scroll(move |delta| {
                if let Some(app) = weak.upgrade() {
                    let mut state = app.state.borrow_mut();
                    let b = &mut state.boxes[index];
                    b.scroll = (b.scroll - delta.round() as i32).clamp(0, b.max_scroll());
                    drop(state);
                    app.publish();
                }
            });
            let weak = Rc::downgrade(&app);
            ui.on_content_pointer(move |phase, x, y, ctrl| {
                if let Some(app) = weak.upgrade() {
                    let mut state = app.state.borrow_mut();
                    let b = &mut state.boxes[index];
                    let viewport = b.viewport();
                    b.marquee_event(
                        phase,
                        x.round() as i32 + viewport.left,
                        y.round() as i32 + viewport.top,
                        ctrl,
                    );
                    drop(state);
                    app.publish();
                }
            });
            let weak = Rc::downgrade(&app);
            ui.on_drag_pointer(move |phase| {
                if let Some(app) = weak.upgrade() {
                    app.pointer_geometry(index, phase, None);
                }
            });
            let weak = Rc::downgrade(&app);
            ui.on_resize_pointer(move |phase, edge| {
                if let Some(app) = weak.upgrade() {
                    app.pointer_geometry(index, phase, Some(resize_edges(edge)));
                }
            });
            let weak = Rc::downgrade(&app);
            ui.window().on_winit_window_event(move |window, event| {
                if let Some(app) = weak.upgrade() {
                    if !app.ready.borrow()[index] || app.updating.get() {
                        return EventResult::Propagate;
                    }
                    match event {
                        WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
                            window.with_winit_window(|native| app.window_geometry(index, native));
                        }
                        WindowEvent::ScaleFactorChanged { .. } => {
                            app.finish_animation();
                            app.state.borrow_mut().undock_edge(index);
                            if let Ok(displays) = windows_host::displays() {
                                *app.displays.borrow_mut() = displays;
                            }
                            window.with_winit_window(|native| app.window_geometry(index, native));
                        }
                        WindowEvent::ModifiersChanged(modifiers) => {
                            let keys = modifiers.state();
                            app.windows[index].set_ctrl_down(keys.control_key());
                            app.windows[index].set_shift_down(keys.shift_key());
                        }
                        WindowEvent::Focused(false) => {
                            app.windows[index].set_ctrl_down(false);
                            app.windows[index].set_shift_down(false);
                            app.state.borrow_mut().boxes[index].marquee = None;
                            let was_dragging = app.pointer_drag.borrow_mut().take().is_some();
                            app.state.borrow_mut().resize = None;
                            if was_dragging {
                                // Cancel the gesture, but keep its last valid
                                // on-screen layout rather than losing the edit.
                                app.state.borrow_mut().commit_layout();
                                app.queue_save();
                            }
                            app.publish();
                        }
                        WindowEvent::Focused(true) => {
                            app.restack_background(index);
                        }
                        WindowEvent::Occluded(_) => {
                            app.sync_backdrops();
                        }
                        WindowEvent::CursorEntered { .. } | WindowEvent::CursorMoved { .. }
                            if !app.menu_test_mode =>
                        {
                            app.edge_hover_at(index, windows_host::cursor_position());
                        }
                        WindowEvent::CursorLeft { .. } if !app.menu_test_mode => {
                            if let Some(group) =
                                app.state.borrow().boxes[index].edge_dock.map(|d| d.group)
                            {
                                app.queue_edge_hide(group);
                            }
                        }
                        WindowEvent::MouseInput {
                            state: ElementState::Released,
                            button: MouseButton::Left,
                            ..
                        } => {
                            // Let Slint deliver TouchArea's up callback first.
                            // Previously this erased the drag before docking could commit.
                            let weak = Rc::downgrade(&app);
                            Timer::single_shot(Duration::from_millis(1), move || {
                                if let Some(app) = weak.upgrade() {
                                    app.finish_pointer_drag();
                                }
                            });
                        }
                        WindowEvent::CloseRequested => {
                            app.request_quit();
                            return EventResult::PreventDefault;
                        }
                        _ => {}
                    }
                }
                EventResult::Propagate
            });
        }
        app.publish();
        Ok(app)
    }
    fn queue_save(self: &Rc<Self>) {
        if self.writer.is_none() {
            return;
        }
        let weak = Rc::downgrade(self);
        self.save_timer.start(
            TimerMode::SingleShot,
            Duration::from_millis(350),
            move || {
                if let Some(app) = weak.upgrade() {
                    if app.animation.borrow().is_some() || app.pointer_drag.borrow().is_some() {
                        app.queue_save();
                    } else if let Err(error) = app.submit_save() {
                        eprintln!("保存配置失败：{error}");
                    }
                }
            },
        );
    }
    fn submit_save(&self) -> Result<(), String> {
        if let Some(writer) = &self.writer {
            let state = self.state.borrow();
            let mut config = state.snapshot();
            let animation = self.animation.borrow();
            // Session-end can arrive in the middle of an animation/drag. Save
            // its final pure-state layout without touching HWNDs in WndProc.
            if animation.as_ref().is_some_and(|a| a.defer_collapse)
                || self.pointer_drag.borrow().is_some()
            {
                let mut pending = AppState::new(config, &self.displays.borrow())?;
                for (i, b) in pending.boxes.iter_mut().enumerate() {
                    b.rect = animation.as_ref().map_or_else(
                        || {
                            state.boxes[i]
                                .edge_dock
                                .map_or(state.boxes[i].rect, |d| d.shown)
                        },
                        |a| a.targets[i],
                    );
                }
                pending.commit_layout();
                config = pending.snapshot();
            }
            writer.submit(persistence::document(&config)?);
        }
        Ok(())
    }
    fn flush_save(&self) -> Result<(), String> {
        self.save_timer.stop();
        self.submit_save()?;
        self.writer
            .as_ref()
            .map_or(Ok(()), persistence::Writer::flush)
    }
    fn request_quit(&self) {
        self.finish_animation();
        if self.pointer_drag.borrow().is_some() {
            self.state.borrow_mut().commit_layout();
        }
        match self.flush_save() {
            Ok(()) => {
                let _ = slint::quit_event_loop();
            }
            Err(e) => windows_host::show_error(&format!("配置未保存，暂不退出：{e}")),
        }
    }
    fn start_shell(
        self: &Rc<Self>,
        roots: Option<Vec<PathBuf>>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let weak = Rc::downgrade(self);
        let runtime = shell::Runtime::start(
            Rc::new(move |event| {
                if let Some(app) = weak.upgrade() {
                    app.shell_event(event);
                }
            }),
            roots,
        )?;
        *self.shell.borrow_mut() = Some(runtime);
        self.refresh_desktop(0);
        self.queue_save();
        Ok(())
    }
    fn shell_event(self: &Rc<Self>, event: shell::Event) {
        match event {
            shell::Event::EndSession => {
                self.session_ending.set(true);
                if let Err(error) = self.flush_save() {
                    eprintln!("会话结束保存失败：{error}");
                }
                let _ = slint::quit_event_loop();
            }
            shell::Event::FlushSession => {
                if let Err(error) = self.flush_save() {
                    eprintln!("会话结束保存失败：{error}");
                }
            }
            shell::Event::Desktop => {
                if !self.desktop_timer.running() {
                    let weak = Rc::downgrade(self);
                    self.desktop_timer.start(
                        TimerMode::SingleShot,
                        Duration::from_millis(30),
                        move || {
                            if let Some(app) = weak.upgrade() {
                                app.refresh_desktop(0);
                            }
                        },
                    );
                }
            }
            shell::Event::Display => {
                self.finish_animation();
                if let Ok(displays) = windows_host::displays() {
                    let config = self.state.borrow().snapshot();
                    if let Ok(mut rebuilt) = AppState::new(config, &displays) {
                        // Preserve stable callback/window indices; topology
                        // projection must never become an explicit layout edit.
                        std::mem::swap(&mut *self.state.borrow_mut(), &mut rebuilt);
                        *self.displays.borrow_mut() = displays;
                        self.apply_frames();
                        self.publish();
                    }
                }
                self.refresh_desktop(0);
            }
            shell::Event::Index => {
                let snapshot = self
                    .shell
                    .borrow()
                    .as_ref()
                    .and_then(shell::Runtime::take_snapshot);
                if let Some(snapshot) = snapshot {
                    let mut state = self.state.borrow_mut();
                    let changed = state.reconcile_index(&snapshot);
                    drop(state);
                    if changed {
                        self.publish();
                        self.queue_save();
                    }
                }
            }
            shell::Event::Command(shell::EXIT) => self.request_quit(),
            shell::Event::Command(shell::SHOW) => {
                self.hidden.set(false);
                self.apply_frames();
                self.refresh_desktop(0);
                self.publish();
            }
            shell::Event::Command(shell::HIDE) => {
                self.hidden.set(true);
                self.close_menu();
                self.apply_frames();
                self.publish();
            }
            shell::Event::Command(shell::SETTINGS) => {
                self.hidden.set(false);
                self.apply_frames();
                let _ = self.open_menu(0);
            }
            shell::Event::Command(shell::TOGGLE_ICONS) => {
                self.toggle_desktop_icons();
            }
            shell::Event::Command(shell::RECOVER) => {
                self.finish_animation();
                let indices: Vec<_> = (0..self.windows.len()).collect();
                for i in indices {
                    self.state.borrow_mut().undock_edge(i);
                }
                for b in &mut self.state.borrow_mut().boxes {
                    b.rect = b.rect.clamp_inside(
                        b.display.work,
                        desktopbox_core::layout::px(12, b.display.dpi),
                    );
                }
                self.state.borrow_mut().commit_layout();
                self.hidden.set(false);
                self.apply_frames();
                self.publish();
                self.queue_save();
            }
            _ => {}
        }
    }
    fn refresh_desktop(self: &Rc<Self>, retry: u32) {
        if self.hidden.get()
            || self.menu_visible.get()
            || self.pointer_drag.borrow().is_some()
            || self.updating.get()
        {
            return;
        }
        let desktop = shell::desktop();
        let tray_ready = self
            .shell
            .borrow()
            .as_ref()
            .is_none_or(shell::Runtime::ensure_tray);
        for (index, ui) in self.windows.iter().enumerate() {
            if !self.ready.borrow()[index] {
                continue;
            }
            let (topmost, visible) = {
                let state = self.state.borrow();
                let b = &state.boxes[index];
                (b.edge_dock.is_some(), b.visible_rect().is_some())
            };
            ui.window().with_winit_window(|w| {
                if let Some(hwnd) = windows_host::native_handle(w) {
                    let _ = shell::attach(hwnd, desktop);
                    if visible {
                        if topmost {
                            shell::restore_iconic(hwnd);
                        } else {
                            let _ = shell::restore(hwnd, desktop);
                        }
                        w.request_redraw();
                    }
                }
            });
            self.restack_background(index);
        }
        if (desktop.is_invalid() || !tray_ready) && retry < 8 {
            let weak = Rc::downgrade(self);
            self.desktop_timer.start(
                TimerMode::SingleShot,
                Duration::from_millis(750),
                move || {
                    if let Some(app) = weak.upgrade() {
                        app.refresh_desktop(retry + 1);
                    }
                },
            );
        }
        if self.allow_desktop_icon_toggle {
            let hidden = shell::desktop_icons_hidden();
            if self.icons_hidden.replace(hidden) != hidden {
                for ui in &self.windows {
                    ui.set_icons_hidden(hidden);
                }
            }
        }
    }
    fn publish(&self) {
        self.sync_backdrops();
        let state = self.state.borrow();
        let mut icons = self.icons.borrow_mut();
        let material = match state.source.settings.effective_material_style() {
            MaterialStyle::Acrylic => 0,
            MaterialStyle::LiquidGlass => 1,
            _ => 2,
        };
        let animated = self
            .animation
            .borrow()
            .as_ref()
            .is_some_and(|a| a.defer_collapse);
        for (index, (ui, b)) in self.windows.iter().zip(&state.boxes).enumerate() {
            ui.set_material(material);
            ui.set_icons_hidden(self.icons_hidden.get());
            ui.set_snap_enabled(state.source.settings.enable_box_snap);
            ui.set_follow_enabled(state.source.settings.enable_resize_follow);
            self.presentations[index].update(ui, b, &mut icons, animated);
        }
        if let Some(menu) = self.menu.borrow().as_ref() {
            let b = &state.boxes[self.menu_active.get()];
            menu.set_box_name(b.config.display_name().into());
            menu.set_tab_name(
                b.config
                    .tabs
                    .get(b.active_tab)
                    .map_or("", |t| t.display_name())
                    .into(),
            );
            menu.set_has_tabs(!b.config.tabs.is_empty());
            menu.set_can_transfer(state.boxes.len() > 1);
            menu.set_has_selection(!b.selected.is_empty());
            menu.set_snap_enabled(state.source.settings.enable_box_snap);
            menu.set_follow_enabled(state.source.settings.enable_resize_follow);
            menu.set_material(material);
            menu.set_view_mode(b.config.view_mode);
            menu.set_pixel_scale(b.display.dpi as f32 / 96.0);
            menu.set_blur_value(backdrop::normalize_blur(
                state.source.settings.acrylic_blur_radius,
            ));
            let backdrop = self.backdrops.borrow();
            menu.set_blur_supported(backdrop.failure().is_none());
            menu.set_blur_status(if backdrop.failure().is_some() {
                "实时背景不可用，已回退实色".into()
            } else {
                "".into()
            });
            menu.set_save_status(
                self.writer
                    .as_ref()
                    .and_then(persistence::Writer::error)
                    .unwrap_or_default()
                    .into(),
            );
        }
    }
    fn sync_backdrops(&self) {
        if self.syncing_backdrop.replace(true) {
            return;
        }
        let (translucent, blur, configs): (bool, f32, Vec<_>) = {
            let state = self.state.borrow();
            (
                state
                    .source
                    .settings
                    .effective_material_style()
                    .is_translucent(),
                backdrop::normalize_blur(state.source.settings.acrylic_blur_radius),
                state
                    .boxes
                    .iter()
                    .map(|b| (b.rect, b.native_rect(), b.visible_rect(), b.display.dpi))
                    .collect(),
            )
        };
        let mut frames = Vec::new();
        if translucent && blur > 0.0 {
            for (index, ui) in self.windows.iter().enumerate() {
                if self.ready.borrow()[index]
                    && let Some(Some(mut frame)) = ui
                        .window()
                        .with_winit_window(|window| windows_host::backdrop_frame(window, index))
                {
                    if configs[index].2.is_none() {
                        continue;
                    }
                    // Match the stable content HWND, not its changing visible
                    // slice. WUC moves the visual inside this fixed-size target.
                    frame.rect = configs[index].1;
                    frame.surface = configs[index].0.offset(-frame.rect.left, -frame.rect.top);
                    frame.dpi = configs[index].3;
                    frame.region = render_sync::clip_region(
                        configs[index].2.unwrap(),
                        frame.rect,
                        frame.topmost
                            && self
                                .animation
                                .borrow()
                                .as_ref()
                                .is_some_and(|a| a.moves_edge(index)),
                    );
                    frames.push(frame);
                }
            }
            if self.menu_visible.get()
                && self.menu_ready.get()
                && let Some(ui) = self.menu.borrow().as_ref()
                && let Some(Some(frame)) = ui
                    .window()
                    .with_winit_window(|window| windows_host::backdrop_frame(window, usize::MAX))
            {
                frames.push(frame);
            }
        }
        let result = self.backdrops.borrow_mut().sync(&frames, blur);
        self.syncing_backdrop.set(false);
        if let Err(error) = result {
            eprintln!("原生实时背景失败，回退实色：{error}");
            let mut state = self.state.borrow_mut();
            state.source.settings.material_style = Some(MaterialStyle::Solid);
            state.source.settings.use_acrylic_style = false;
        }
    }
    fn restack_background(&self, key: usize) {
        if self.syncing_backdrop.replace(true) {
            return;
        }
        let _ = self.backdrops.borrow().restack(key);
        self.syncing_backdrop.set(false);
    }
    fn blur_changed(self: &Rc<Self>, value: f32) {
        let value = backdrop::normalize_blur(value);
        self.state.borrow_mut().source.settings.acrylic_blur_radius = value;
        self.queue_save();
        if let Some(menu) = self.menu.borrow().as_ref() {
            menu.set_blur_value(value);
        }
        // Latest value wins, but an existing single shot is not restarted.
        // Continuous slider events cannot postpone the GPU update indefinitely.
        if !self.blur_timer.running() {
            let weak = Rc::downgrade(self);
            self.blur_timer.start(
                TimerMode::SingleShot,
                Duration::from_millis(16),
                move || {
                    if let Some(app) = weak.upgrade() {
                        // Zero removes all backdrop hosts; nonzero reuses them
                        // and only updates scalar properties unless geometry changed.
                        app.sync_backdrops();
                        if app.backdrops.borrow().failure().is_some() {
                            app.publish();
                        }
                    }
                },
            );
        }
    }
    fn close_menu(self: &Rc<Self>) {
        if !self.menu_visible.replace(false) {
            return;
        }
        self.menu_generation
            .set(self.menu_generation.get().wrapping_add(1));
        if let Some(ui) = self.menu.borrow().as_ref() {
            let _ = ui.hide();
        }
        self.sync_backdrops();
        if !self.menu_test_mode {
            let dock = self.state.borrow().boxes[self.menu_active.get()].edge_dock;
            if let Some(dock) = dock {
                self.queue_edge_hide(dock.group);
            }
        }
    }
    fn open_menu(self: &Rc<Self>, index: usize) -> Result<(), Box<dyn std::error::Error>> {
        self.menu_active.set(index);
        if self.menu.borrow().is_none() {
            let ui = MenuSurface::new()?;
            let weak = Rc::downgrade(self);
            ui.on_command(move |command| {
                if let Some(app) = weak.upgrade() {
                    app.command(app.menu_active.get(), command);
                }
            });
            let weak = Rc::downgrade(self);
            ui.on_rename(move |name, kind| {
                if let Some(app) = weak.upgrade() {
                    app.windows[app.menu_active.get()].invoke_rename(name, kind);
                }
            });
            let weak = Rc::downgrade(self);
            ui.on_blur_changed(move |value| {
                if let Some(app) = weak.upgrade() {
                    app.blur_changed(value);
                }
            });
            let weak = Rc::downgrade(self);
            ui.on_request_close(move || {
                if let Some(app) = weak.upgrade() {
                    app.close_menu();
                }
            });
            let weak = Rc::downgrade(self);
            ui.on_page_changed(move |_| {
                if let Some(app) = weak.upgrade() {
                    app.place_menu();
                }
            });
            let weak = Rc::downgrade(self);
            ui.window().on_winit_window_event(move |_window, event| {
                if let Some(app) = weak.upgrade() {
                    match event {
                        WindowEvent::CloseRequested => {
                            app.close_menu();
                            return EventResult::PreventDefault;
                        }
                        WindowEvent::Focused(false) => {
                            if !app.menu_test_mode
                                && app.menu_ready.get()
                                && app.menu_had_focus.get()
                            {
                                let generation = app.menu_generation.get();
                                let weak = Rc::downgrade(&app);
                                Timer::single_shot(Duration::from_millis(60), move || {
                                    if let Some(app) = weak.upgrade()
                                        && app.menu_visible.get()
                                        && app.menu_generation.get() == generation
                                        && let Some(ui) = app.menu.borrow().as_ref()
                                        && ui.window().with_winit_window(|w| w.has_focus())
                                            == Some(false)
                                    {
                                        app.close_menu();
                                    }
                                });
                            }
                        }
                        WindowEvent::Focused(true) => {
                            app.menu_had_focus.set(true);
                            app.restack_background(usize::MAX);
                        }
                        WindowEvent::Moved(_)
                        | WindowEvent::Resized(_)
                        | WindowEvent::ScaleFactorChanged { .. }
                            if app.menu_ready.get() =>
                        {
                            app.sync_backdrops();
                        }
                        _ => {}
                    }
                }
                EventResult::Propagate
            });
            *self.menu.borrow_mut() = Some(ui);
        }
        let ui = self.menu.borrow().as_ref().unwrap().clone_strong();
        ui.invoke_reset_page();
        self.menu_visible.set(true);
        self.menu_generation
            .set(self.menu_generation.get().wrapping_add(1));
        self.menu_had_focus.set(false);
        self.publish();
        ui.show()?;
        let generation = self.menu_generation.get();
        let weak = Rc::downgrade(self);
        slint::spawn_local(async move {
            match ui.window().winit_window().await {
                Ok(window) => {
                    if let Some(app) = weak.upgrade() {
                        if !app.menu_visible.get() || app.menu_generation.get() != generation {
                            return;
                        }
                        let owner = app.windows[app.menu_active.get()]
                            .window()
                            .with_winit_window(windows_host::native_handle)
                            .flatten();
                        if let Err(error) =
                            windows_host::configure_owned_tool_window(&window, owner)
                        {
                            eprintln!("创建菜单失败：{error}");
                            app.close_menu();
                            return;
                        }
                        let topmost = app.state.borrow().boxes[app.menu_active.get()]
                            .edge_dock
                            .is_some();
                        if let Err(error) = windows_host::set_topmost(&window, topmost) {
                            eprintln!("菜单置顶失败：{error}");
                        }
                        app.menu_ready.set(true);
                        app.place_menu();
                        window.focus_window();
                        app.publish();
                    }
                }
                Err(error) => {
                    eprintln!("创建菜单失败：{error}");
                    if let Some(app) = weak.upgrade() {
                        app.close_menu();
                    }
                }
            }
        })?;
        Ok(())
    }
    fn place_menu(&self) {
        if !self.menu_ready.get() || !self.menu_visible.get() {
            return;
        }
        let (rect, display) = {
            let state = self.state.borrow();
            let b = &state.boxes[self.menu_active.get()];
            (b.rect, b.display)
        };
        let ui = self.menu.borrow().as_ref().unwrap().clone_strong();
        let height = match ui.get_page() {
            1 => 188,
            2 => 320,
            _ => 660,
        };
        let desired = RectI32::from_xywh(
            rect.right - desktopbox_core::layout::px(300, display.dpi),
            rect.top + desktopbox_core::layout::px(44, display.dpi),
            desktopbox_core::layout::px(288, display.dpi),
            desktopbox_core::layout::px(height, display.dpi),
        );
        let target =
            desired.clamp_inside(display.work, desktopbox_core::layout::px(12, display.dpi));
        ui.window()
            .set_position(slint::PhysicalPosition::new(target.left, target.top));
        ui.window().set_size(slint::PhysicalSize::new(
            target.width() as u32,
            target.height() as u32,
        ));
        self.sync_backdrops();
    }
    fn pointer_geometry(self: &Rc<Self>, active: usize, phase: i32, edges: Option<ResizeEdges>) {
        let Some(pointer) = windows_host::cursor_position() else {
            return;
        };
        self.pointer_step(active, phase, edges, pointer);
    }
    fn pointer_step(
        self: &Rc<Self>,
        active: usize,
        phase: i32,
        edges: Option<ResizeEdges>,
        pointer: (i32, i32),
    ) {
        if phase == 0 {
            self.finish_animation();
            let mut state = self.state.borrow_mut();
            state.undock_edge(active);
            let captured = state.capture_edge_group(active);
            if let Some(edges) = edges {
                state.begin_resize(active, edges);
            } else {
                state.resize = None;
            }
            *self.pointer_drag.borrow_mut() = Some(PointerDrag {
                active,
                start: pointer,
                rect: state.boxes[active].rect,
                edges,
                display: state.boxes[active].display,
                captured,
                candidate: None,
            });
            drop(state);
            self.apply_frames();
            self.publish();
            return;
        }
        let Some(drag) = self.pointer_drag.borrow().clone() else {
            return;
        };
        if drag.active != active {
            return;
        }
        let dx = pointer.0 - drag.start.0;
        let dy = pointer.1 - drag.start.1;
        let mut state = self.state.borrow_mut();
        let mut display = state.boxes[active].display;
        let desired = if let Some(edges) = drag.edges {
            let work = display
                .work
                .clamp_inside(display.work, desktopbox_core::layout::px(12, display.dpi));
            desktopbox_core::layout::resize_rect(drag.rect, edges, dx, dy, work, display.dpi)
        } else {
            let desired = drag.rect.offset(dx, dy);
            let displays = self.displays.borrow();
            let bounds: Vec<_> = displays.iter().map(|d| d.bounds).collect();
            if let Some(index) =
                desktopbox_core::geometry::monitor_with_largest_overlap(desired, &bounds)
            {
                display = displays[index];
            }
            desired
        };
        if drag.edges.is_none() {
            let candidate = state::edge_drag_candidate(
                drag.rect,
                desired,
                drag.display,
                display,
                pointer,
                &self.displays.borrow(),
            );
            if let Some(drag) = self.pointer_drag.borrow_mut().as_mut() {
                drag.candidate = candidate;
            }
        }
        state.update_frame(active, desired, display);
        drop(state);
        self.apply_frames();
        self.publish();
        if phase == 2 {
            self.finish_pointer_drag();
        }
    }
    fn finish_pointer_drag(self: &Rc<Self>) {
        self.state.borrow_mut().resize = None;
        let Some(drag) = self.pointer_drag.borrow_mut().take() else {
            return;
        };
        if let Some(edge) = drag.candidate {
            self.close_menu();
            let targets = self
                .state
                .borrow_mut()
                .dock_edge(drag.active, &drag.captured, edge);
            self.start_animation(targets, false);
        }
        self.state.borrow_mut().commit_layout();
        self.queue_save();
        if self.shell.borrow().is_some() {
            self.refresh_desktop(0);
        }
    }
    fn apply_frames(&self) {
        if self.updating.replace(true) {
            return;
        }
        // Release the state borrow before native calls; HWND/GPU setup can
        // re-enter the event loop. No RefMut crosses a native boundary.
        let frames: Vec<_> = self
            .state
            .borrow()
            .boxes
            .iter()
            .map(|b| {
                (
                    b.rect,
                    b.native_rect(),
                    b.visible_rect(),
                    b.display.dpi,
                    b.edge_dock.is_some(),
                )
            })
            .collect();
        self.edge_leave_generation.borrow_mut().retain(|group, _| {
            self.state
                .borrow()
                .boxes
                .iter()
                .any(|b| b.edge_dock.is_some_and(|d| d.group == *group))
        });
        for (index, (ui, (surface, frame, visible, dpi, topmost))) in
            self.windows.iter().zip(frames).enumerate()
        {
            let edge_motion = self
                .animation
                .borrow()
                .as_ref()
                .is_some_and(|a| a.moves_edge(index));
            if !self.ready.borrow()[index] {
                continue;
            }
            ui.set_surface_offset_x((surface.left - frame.left) as f32 * 96.0 / dpi as f32);
            ui.set_surface_offset_y((surface.top - frame.top) as f32 * 96.0 / dpi as f32);
            ui.window().with_winit_window(|w| {
                if let Err(error) = windows_host::set_topmost(w, topmost) {
                    eprintln!("边缘置顶失败：{error}");
                }
                if visible.is_none() || self.hidden.get() {
                    self.pending_regions.borrow_mut()[index] = None;
                    windows_host::set_content_visible(w, false);
                    return;
                }
                if w.inner_position()
                    .ok()
                    .is_some_and(|p| p.x != frame.left || p.y != frame.top)
                    && let Err(error) = windows_host::set_content_position(w, frame.left, frame.top)
                {
                    eprintln!("移动窗口失败：{error}");
                }
                let size = w.inner_size();
                if size.width != frame.width() as u32 || size.height != frame.height() as u32 {
                    let _ = w.request_inner_size(winit::dpi::PhysicalSize::new(
                        frame.width().max(1) as u32,
                        frame.height().max(1) as u32,
                    ));
                }
                let region =
                    render_sync::clip_region(visible.unwrap(), frame, edge_motion && topmost);
                self.pending_regions.borrow_mut()[index] =
                    (self.clipped_regions.borrow()[index] != region).then_some(region);
                if self.pending_regions.borrow()[index].is_some() {
                    w.request_redraw();
                }
                windows_host::set_content_visible(w, true);
            });
        }
        self.updating.set(false);
    }
    fn commit_clip_before_render(&self, index: usize, api: &slint::GraphicsAPI<'_>) {
        if self.updating.get() {
            return;
        }
        let Some(region) = self.pending_regions.borrow_mut()[index].take() else {
            return;
        };
        self.updating.set(true);
        let result = self.windows[index]
            .window()
            .with_winit_window(|w| windows_host::set_visible_region(w, region));
        self.updating.set(false);
        if let Some(Ok(())) = result {
            self.clipped_regions.borrow_mut()[index] = region;
            self.clip_commit_count
                .set(self.clip_commit_count.get().wrapping_add(1));
            if let Err(error) = render_sync::clear_newly_owned_pixels(api) {
                eprintln!("更新 GPU 区域失败：{error}");
            }
        } else {
            eprintln!("边缘裁切失败：{result:?}");
            self.pending_regions.borrow_mut()[index] = Some(region);
        }
    }
    fn check_edge_pixels(&self, index: usize, api: &slint::GraphicsAPI<'_>) {
        if !self
            .animation
            .borrow()
            .as_ref()
            .is_some_and(|a| a.moves_edge(index))
        {
            return;
        }
        let (native, visible) = {
            let state = self.state.borrow();
            let b = &state.boxes[index];
            if b.edge_dock.is_none() {
                return;
            }
            let Some(visible) = b.visible_rect() else {
                return;
            };
            (b.native_rect(), visible)
        };
        if self.clipped_regions.borrow()[index].is_some() {
            return;
        }
        let visible = visible.offset(-native.left, -native.top);
        // Exclude a few edge pixels for antialiasing. Test the actual newly
        // exposed window area; FBO snapshots cannot prove its alpha is clean.
        let areas = [
            RectI32::new(0, 0, visible.left - 3, native.height()),
            RectI32::new(visible.right + 3, 0, native.width(), native.height()),
            RectI32::new(0, 0, native.width(), visible.top - 3),
            RectI32::new(0, visible.bottom + 3, native.width(), native.height()),
        ];
        let area = areas
            .into_iter()
            .filter(|r| r.width() > 0 && r.height() > 0)
            .max_by_key(|r| i64::from(r.width()) * i64::from(r.height()));
        let Some(area) = area else { return };
        match render_sync::verify_transparent_area(api, native.height(), area) {
            Ok(true) => self.edge_pixel_checks.set(self.edge_pixel_checks.get() + 1),
            Ok(false) => {}
            Err(error) => {
                eprintln!("EDGE-TEST FAILED: {error}");
                std::process::exit(1);
            }
        }
    }
    fn window_geometry(&self, index: usize, window: &winit::window::Window) {
        let Ok(position) = window.inner_position() else {
            return;
        };
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 || window.is_minimized() == Some(true) {
            self.sync_backdrops();
            return;
        }
        let frame = RectI32::from_xywh(
            position.x,
            position.y,
            size.width as i32,
            size.height as i32,
        );
        if self.animation.borrow().is_some()
            || self.pointer_drag.borrow().is_some()
            || self.state.borrow().boxes[index].edge_dock.is_some()
        {
            return;
        }
        let displays = self.displays.borrow();
        let bounds: Vec<_> = displays.iter().map(|d| d.bounds).collect();
        let Some(monitor) = desktopbox_core::geometry::monitor_with_largest_overlap(frame, &bounds)
        else {
            return;
        };
        let mut display = displays[monitor];
        display.dpi = (window.scale_factor() * 96.0).round().max(1.0) as u32;
        let changed = {
            let state = self.state.borrow();
            state.boxes[index].rect != frame || state.boxes[index].display.dpi != display.dpi
        };
        if !changed {
            return;
        }
        self.state.borrow_mut().update_frame(index, frame, display);
        self.apply_frames();
        self.publish();
    }
    fn command(self: &Rc<Self>, index: usize, command: i32) {
        if command == 0 {
            if let Err(error) = self.open_menu(index) {
                windows_host::show_error(&error.to_string());
            }
            return;
        }
        if command == 4 {
            self.close_menu();
            return;
        }
        if command == 99 {
            self.request_quit();
            return;
        }
        if command == 1 {
            self.animate_fold(index);
            return;
        }
        let mut state = self.state.borrow_mut();
        match command {
            2 => {
                drop(state);
                self.toggle_desktop_icons();
                return;
            }
            3 => {
                let b = &mut state.boxes[index];
                b.active_tab = management::add_tab(&mut b.config, "新标签");
                b.scroll = 0;
                b.selected.clear();
            }
            10..=12 => {
                let material = match command {
                    10 => MaterialStyle::Acrylic,
                    11 => MaterialStyle::LiquidGlass,
                    _ => MaterialStyle::Solid,
                };
                state.source.settings.material_style = Some(material);
                state.source.settings.use_acrylic_style = material.is_translucent();
                if material.is_translucent() {
                    self.backdrops.borrow_mut().retry();
                }
            }
            13 => state.source.settings.enable_box_snap = !state.source.settings.enable_box_snap,
            14 => {
                state.source.settings.enable_resize_follow =
                    !state.source.settings.enable_resize_follow
            }
            20 => {
                let b = &mut state.boxes[index];
                b.selected = b.items().iter().map(|i| i.id.clone()).collect();
            }
            21 => {
                state.move_selection_to_next(index, false);
            }
            22 => {
                let b = &state.boxes[index];
                let paths: Vec<_> = b
                    .items()
                    .iter()
                    .filter(|i| b.selected.contains(&i.id) && !i.target_path.trim().is_empty())
                    .take(5)
                    .map(|i| i.target_path.clone())
                    .collect();
                drop(state);
                for path in paths {
                    if let Err(error) = windows_host::open_file(&path) {
                        windows_host::show_error(&error);
                    }
                }
                return;
            }
            23 => {
                let removed = state.boxes[index].remove_selected();
                drop(state);
                if removed > 0 {
                    self.publish();
                    self.queue_save();
                }
                return;
            }
            24 => {
                drop(state);
                self.icons.borrow_mut().clear_cache();
                self.publish();
                return;
            }
            30..=35 => {
                let b = &mut state.boxes[index];
                b.config.view_mode = command - 30;
                b.scroll = 0;
            }
            _ => {}
        }
        drop(state);
        self.publish();
        if matches!(command, 3 | 10..=14 | 21 | 30..=35) {
            self.queue_save();
        }
    }
    fn toggle_desktop_icons(self: &Rc<Self>) {
        if !self.allow_desktop_icon_toggle {
            return;
        }
        match shell::toggle_desktop_icons() {
            Ok(hidden) => {
                self.icons_hidden.set(hidden);
                self.publish();
                let weak = Rc::downgrade(self);
                Timer::single_shot(Duration::from_millis(60), move || {
                    if let Some(app) = weak.upgrade() {
                        app.refresh_desktop(0);
                    }
                });
            }
            Err(error) => windows_host::show_error(&error),
        }
    }
    fn open_file_context_menu(self: &Rc<Self>, index: usize, file: i32) {
        if self.menu_test_mode || shell_menu::is_open() {
            return;
        }
        let file_index = file.max(0) as usize;
        let (target_path, selected_count) = {
            let mut state = self.state.borrow_mut();
            let Some(box_state) = state.boxes.get_mut(index) else {
                return;
            };
            let Some(item) = box_state.items().get(file_index) else {
                return;
            };
            let item_id = item.id.clone();
            let target_path = item.target_path.clone();
            if !box_state.selected.contains(&item_id) {
                box_state.select(file_index, false, false);
            }
            (target_path, box_state.selected.len().max(1))
        };
        self.publish();
        let point = windows_host::cursor_position().unwrap_or((0, 0));
        shell_menu::show_async(index, target_path, selected_count, point);
    }
    fn handle_file_menu_action(
        self: &Rc<Self>,
        index: usize,
        action: shell_menu::FileMenuAction,
    ) {
        match action {
            shell_menu::FileMenuAction::None => {}
            shell_menu::FileMenuAction::RemoveFromBox => {
                let removed = {
                    let mut state = self.state.borrow_mut();
                    state
                        .boxes
                        .get_mut(index)
                        .map_or(0, state::BoxState::remove_selected)
                };
                if removed > 0 {
                    self.publish();
                    self.queue_save();
                }
            }
            shell_menu::FileMenuAction::OpenLocation(path) => {
                if let Err(error) = shell_menu::open_in_explorer(&path) {
                    windows_host::show_error(&error);
                }
            }
            shell_menu::FileMenuAction::CopyPath(path) => {
                if let Err(error) = shell_menu::copy_to_clipboard(&path) {
                    windows_host::show_error(&error);
                }
            }
        }
    }
    fn start_file_drag(self: &Rc<Self>, index: usize, file: i32) {
        if self.menu_test_mode || !self.allow_desktop_icon_toggle {
            return;
        }
        let file_index = file.max(0) as usize;
        let (items, selection_changed) = {
            let mut state = self.state.borrow_mut();
            let Some(box_state) = state.boxes.get_mut(index) else {
                return;
            };
            let Some(clicked) = box_state.items().get(file_index) else {
                return;
            };
            let clicked_id = clicked.id.clone();
            let mut changed = false;
            if !box_state.selected.contains(&clicked_id) {
                box_state.select(file_index, false, false);
                changed = true;
            }
            let items: Vec<_> = box_state
                .items()
                .iter()
                .filter(|item| box_state.selected.contains(&item.id))
                .cloned()
                .collect();
            (items, changed)
        };
        if selection_changed {
            self.publish();
        }
        let Some(Some(hwnd)) = self.windows[index]
            .window()
            .with_winit_window(windows_host::native_handle)
        else {
            return;
        };
        dnd::start_drag(hwnd, index, &items);
    }
    fn handle_drop(self: &Rc<Self>, payload: dnd::DropPayload) {
        let changed = {
            let mut state = self.state.borrow_mut();
            if let Some((source, ids)) = payload.internal {
                state.transfer_items(source, payload.target_box, &ids, payload.copy) > 0
            } else {
                state.add_dropped_items(payload.target_box, payload.items) > 0
            }
        };
        if changed {
            self.publish();
            self.queue_save();
        }
    }
    fn switch_tab(self: &Rc<Self>, index: usize, tab: i32) {
        if tab < 0 {
            return;
        }
        let Some(direction) = self.state.borrow_mut().boxes[index].switch_tab(tab as usize) else {
            return;
        };
        let ui = &self.windows[index];
        ui.set_animate_tabs(false);
        ui.set_tab_progress(0.0);
        let _ = ui.get_animated_progress();
        ui.set_previous_files(ModelRc::new(VecModel::from(
            self.presentations[index].files.iter().collect::<Vec<_>>(),
        )));
        ui.set_tab_direction(direction);
        self.publish();
        let generation = {
            let mut g = self.tab_generation.borrow_mut();
            g[index] += 1;
            g[index]
        };
        self.queue_save();
        let weak = Rc::downgrade(self);
        Timer::single_shot(Duration::from_millis(1), move || {
            if let Some(app) = weak.upgrade()
                && app.tab_generation.borrow()[index] == generation
            {
                app.windows[index].set_animate_tabs(true);
                app.windows[index].set_tab_progress(1.0);
            }
        });
        let weak = Rc::downgrade(self);
        Timer::single_shot(Duration::from_millis(210), move || {
            if let Some(app) = weak.upgrade()
                && app.tab_generation.borrow()[index] == generation
            {
                app.windows[index].set_previous_files(ModelRc::default());
                app.windows[index].set_animate_tabs(false);
            }
        });
    }
    fn finish_animation(&self) {
        self.edge_hover_pending.set(None);
        self.animation_timer.stop();
        if let Some(animation) = self.animation.borrow_mut().take() {
            let layout_edit = animation.defer_collapse;
            for (b, target) in self
                .state
                .borrow_mut()
                .boxes
                .iter_mut()
                .zip(animation.targets)
            {
                b.rect = target;
            }
            if layout_edit {
                self.state.borrow_mut().commit_layout();
            }
        }
        self.apply_frames();
        self.publish();
    }
    fn animate_fold(self: &Rc<Self>, index: usize) {
        self.finish_animation();
        let mut state = self.state.borrow_mut();
        state.undock_edge(index);
        let targets = state.fold_plan(index);
        drop(state);
        self.start_animation(targets, true);
        self.queue_save();
    }
    fn start_animation(self: &Rc<Self>, targets: Vec<RectI32>, defer_collapse: bool) {
        let origins = self.state.borrow().boxes.iter().map(|b| b.rect).collect();
        *self.animation.borrow_mut() = Some(Animation {
            started: Instant::now(),
            origins,
            targets,
            defer_collapse,
        });
        self.apply_frames();
        self.publish();
        let weak = Rc::downgrade(self);
        self.animation_timer
            .start(TimerMode::Repeated, Duration::from_millis(16), move || {
                let Some(app) = weak.upgrade() else { return };
                let elapsed = app
                    .animation
                    .borrow()
                    .as_ref()
                    .map(|a| a.started.elapsed().as_secs_f32())
                    .unwrap_or(1.0);
                if elapsed >= 0.240 {
                    let pending_hover = app.edge_hover_pending.take();
                    app.finish_animation();
                    if !app.menu_test_mode {
                        app.complete_edge_hover(pending_hover, windows_host::cursor_position());
                    }
                    return;
                }
                let q = 1.0 - (1.0 - elapsed / 0.240).powi(3);
                let frames: Vec<_> = {
                    let animation = app.animation.borrow();
                    let animation = animation.as_ref().unwrap();
                    animation
                        .origins
                        .iter()
                        .zip(&animation.targets)
                        .map(|(a, b)| {
                            let lerp =
                                |x: i32, y: i32| (x as f32 + (y - x) as f32 * q).round() as i32;
                            RectI32::new(
                                lerp(a.left, b.left),
                                lerp(a.top, b.top),
                                lerp(a.right, b.right),
                                lerp(a.bottom, b.bottom),
                            )
                        })
                        .collect()
                };
                for (b, rect) in app.state.borrow_mut().boxes.iter_mut().zip(frames) {
                    b.rect = rect;
                }
                app.apply_frames();
                app.publish();
            });
    }
    fn animate_edge(self: &Rc<Self>, group: u64, revealing: bool) {
        self.finish_animation();
        let targets = self.state.borrow_mut().edge_plan(group, revealing);
        self.start_animation(targets, false);
    }
    fn edge_hover(self: &Rc<Self>, index: usize) {
        let dock = self.state.borrow().boxes[index].edge_dock;
        let Some(dock) = dock else { return };
        self.edge_leave_generation.borrow_mut().remove(&dock.group);
        if !dock.revealed && self.pointer_drag.borrow().is_none() {
            if self.animation.borrow().is_some() {
                // One pending check, not a new timer for every mouse move.
                // A stationary pointer on the strip still opens after hiding.
                self.edge_hover_pending.set(Some(index));
            } else {
                self.animate_edge(dock.group, true);
            }
        }
    }
    fn edge_hover_at(self: &Rc<Self>, index: usize, pointer: Option<(i32, i32)>) {
        let Some(pointer) = pointer else { return };
        let inside = {
            let state = self.state.borrow();
            let b = &state.boxes[index];
            b.edge_dock.is_some_and(|dock| {
                let activation = if dock.revealed {
                    b.visible_rect()
                } else {
                    // Geometry changes can queue CursorEntered/Moved events for
                    // the full HWND. These are not a hover on the hidden strip.
                    dock.hidden.intersection(b.display.work)
                };
                activation.is_some_and(|r| r.contains(pointer.0, pointer.1))
            })
        };
        if inside {
            self.edge_hover(index);
        }
    }
    fn complete_edge_hover(self: &Rc<Self>, index: Option<usize>, pointer: Option<(i32, i32)>) {
        let (Some(index), Some(pointer)) = (index, pointer) else {
            return;
        };
        self.edge_hover_at(index, Some(pointer));
    }
    fn queue_edge_hide(self: &Rc<Self>, group: u64) {
        if !self
            .state
            .borrow()
            .boxes
            .iter()
            .any(|b| b.edge_dock.is_some_and(|d| d.group == group && d.revealed))
        {
            return;
        }
        let generation = self.edge_event_sequence.get().wrapping_add(1);
        self.edge_event_sequence.set(generation);
        self.edge_leave_generation
            .borrow_mut()
            .insert(group, generation);
        let weak = Rc::downgrade(self);
        Timer::single_shot(Duration::from_millis(700), move || {
            let Some(app) = weak.upgrade() else { return };
            if app.edge_leave_generation.borrow().get(&group) != Some(&generation) {
                return;
            }
            app.edge_leave_generation.borrow_mut().remove(&group);
            app.edge_hide_if_outside(group, windows_host::cursor_position());
        });
    }
    fn edge_hide_if_outside(self: &Rc<Self>, group: u64, pointer: Option<(i32, i32)>) {
        let Some(pointer) = pointer else { return };
        let docked = self
            .state
            .borrow()
            .boxes
            .iter()
            .any(|b| b.edge_dock.is_some_and(|d| d.group == group && d.revealed));
        let owns_menu = self.menu_visible.get()
            && self.state.borrow().boxes[self.menu_active.get()]
                .edge_dock
                .is_some_and(|d| d.group == group);
        if !docked
            || owns_menu
            || self.pointer_drag.borrow().is_some()
            || self.state.borrow().edge_contains(group, pointer)
        {
            return;
        }
        if self.animation.borrow().is_some() || shell_menu::is_open() {
            self.queue_edge_hide(group);
            return;
        }
        self.animate_edge(group, false);
    }
    fn show(self: &Rc<Self>) -> Result<(), Box<dyn std::error::Error>> {
        for (index, ui) in self.windows.iter().enumerate() {
            ui.show()?;
            let weak = Rc::downgrade(self);
            let handle = ui.as_weak();
            slint::spawn_local(async move {
                let Some(ui) = handle.upgrade() else { return };
                match ui.window().winit_window().await {
                    Ok(window) => {
                        if let Some(app) = weak.upgrade() {
                            if let Err(error) = windows_host::configure_tool_window(&window) {
                                eprintln!("{error}");
                                let _ = slint::quit_event_loop();
                                return;
                            }
                            let rect = app.state.borrow().boxes[index].rect;
                            window.set_outer_position(winit::dpi::PhysicalPosition::new(
                                rect.left, rect.top,
                            ));
                            let _ = window.request_inner_size(winit::dpi::PhysicalSize::new(
                                rect.width() as u32,
                                rect.height() as u32,
                            ));
                            app.ready.borrow_mut()[index] = true;
                            if app.allow_desktop_icon_toggle
                                && let Some(hwnd) = windows_host::native_handle(&window)
                            {
                                match dnd::register_box(hwnd, index) {
                                    Ok(reg) => app.drop_registrations.borrow_mut()[index] = Some(reg),
                                    Err(error) => eprintln!("注册拖放目标失败：{error}"),
                                }
                            }
                            app.apply_frames();
                            app.publish();
                            if app.shell.borrow().is_some() {
                                app.refresh_desktop(0);
                            }
                        }
                    }
                    Err(error) => {
                        eprintln!("创建 Slint 窗口失败：{error}");
                        let _ = slint::quit_event_loop();
                    }
                }
            })?;
        }
        Ok(())
    }
}
fn resize_edges(edge: i32) -> ResizeEdges {
    match edge {
        0 => ResizeEdges { x: -1, y: 0 },
        1 => ResizeEdges { x: 1, y: 0 },
        2 => ResizeEdges { x: 0, y: -1 },
        3 => ResizeEdges { x: 0, y: 1 },
        4 => ResizeEdges { x: -1, y: -1 },
        5 => ResizeEdges { x: 1, y: -1 },
        6 => ResizeEdges { x: -1, y: 1 },
        _ => ResizeEdges { x: 1, y: 1 },
    }
}
fn main() {
    if let Err(error) = run() {
        eprintln!("DesktopBox Slint 启动失败：{error}");
        if !std::env::args_os().any(|a| {
            a == "--snapshot"
                || a == "--self-test"
                || a == "--menu-test"
                || a == "--edge-test"
                || a == "--integration-test"
                || a == "--integration-reopen-test"
                || a == "--close-after-ms"
        }) {
            windows_host::show_error(&error.to_string());
        }
        std::process::exit(1);
    }
}
fn argument(name: &str) -> Option<PathBuf> {
    let mut arguments = std::env::args_os().skip(1);
    while let Some(argument) = arguments.next() {
        if argument == name {
            return arguments.next().map(PathBuf::from);
        }
    }
    None
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let self_test = std::env::args_os().any(|a| a == "--self-test");
    let menu_test = std::env::args_os().any(|a| a == "--menu-test");
    let edge_test = std::env::args_os().any(|a| a == "--edge-test");
    let integration = std::env::args_os().any(|a| a == "--integration-test");
    let reopen = std::env::args_os().any(|a| a == "--integration-reopen-test");
    if (self_test || menu_test || edge_test || integration || reopen)
        && (argument("--config").is_some()
            || argument("--snapshot").is_some()
            || argument("--close-after-ms").is_some()
            || argument("--seed-config").is_some())
    {
        return Err("自检只允许隔离演示配置，且不能与其他自动退出测试参数组合".into());
    }
    if [self_test, menu_test, edge_test, integration, reopen]
        .into_iter()
        .filter(|b| *b)
        .count()
        > 1
    {
        return Err("自检模式不能同时启动".into());
    }
    if !windows_host::is_per_monitor_v2() {
        return Err("DPI 清单未生效，需要 Per-Monitor V2 构建；不使用虚拟坐标继续运行".into());
    }
    let displays = windows_host::displays()?;
    let explicit_config = argument("--config");
    let explicit_profile = argument("--profile");
    let seed = argument("--seed-config");
    if (self_test || menu_test || edge_test) && explicit_profile.is_some() {
        return Err("回调/像素自检不能读取可写用户配置".into());
    }
    let test_output = argument("--test-output");
    let test_config = if integration || reopen {
        Some(integration_test::prepare(
            displays[0],
            explicit_profile.as_ref().ok_or("服务自检需要 --profile")?,
            test_output.as_ref().ok_or("服务自检需要 --test-output")?,
            reopen,
        )?)
    } else {
        None
    };
    if explicit_config.is_some() && (explicit_profile.is_some() || seed.is_some()) {
        return Err("只读 --config 不能与可写 --profile 或 --seed-config 混用".into());
    }
    if seed.is_some() && explicit_profile.is_none() {
        return Err("导入必须显式指定独立 --profile 目标".into());
    }
    let automatic_test = self_test
        || menu_test
        || edge_test
        || integration
        || reopen
        || argument("--snapshot").is_some()
        || argument("--close-after-ms").is_some();
    let profile = if let Some(path) = explicit_profile {
        Some(path)
    } else if explicit_config.is_some() || automatic_test {
        None
    } else {
        Some(
            PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("缺少 LOCALAPPDATA")?)
                .join("DesktopBoxSlint")
                .join("boxes.json"),
        )
    };
    let mut original = None;
    let config = if let Some(path) = explicit_config {
        config::load(&path)?
    } else if let Some(path) = &profile {
        let exists = path.try_exists()?;
        if exists && seed.is_some() {
            return Err("导入目标已有配置，拒绝覆盖".into());
        }
        let mut value = if let Some(value) = test_config {
            if reopen {
                original = value.source_document.clone();
            }
            value
        } else if exists {
            let value = config::load(path)?;
            original = value.source_document.clone();
            value
        } else if let Some(seed) = seed {
            if seed == *path {
                return Err("导入源与可写目标不能相同".into());
            }
            let mut value = config::load(&seed)?;
            let root = seed.parent().ok_or("导入配置缺少父目录")?;
            for item in value.boxes.iter_mut().flat_map(|b| {
                b.items
                    .iter_mut()
                    .chain(b.tabs.iter_mut().flat_map(|t| t.items.iter_mut()))
            }) {
                if let Some(icon) = item.icon_cache_path.as_mut()
                    && std::path::Path::new(icon).is_relative()
                {
                    *icon = root.join(&*icon).to_string_lossy().into_owned();
                }
            }
            value
        } else {
            state::fresh(displays[0])
        };
        value.source_path = Some(path.clone());
        value
    } else {
        state::demo(displays[0])
    };
    if config.boxes.is_empty() {
        return Err("配置中没有盒子；预览不会擅自重写配置".into());
    }
    let state = AppState::new(config, &displays)?;
    let selector = slint::BackendSelector::new().backend_name("winit".into());
    #[cfg(feature = "gpu-d3d")]
    let selector = {
        let mut gpu = slint::wgpu_30::WGPUSettings::default();
        gpu.backends = slint::wgpu_30::wgpu::Backends::DX12;
        gpu.power_preference = slint::wgpu_30::wgpu::PowerPreference::LowPower;
        selector
            .renderer_name("femtovg-wgpu".into())
            .require_wgpu_30(slint::wgpu_30::WGPUConfiguration::Automatic(gpu))
    };
    #[cfg(all(feature = "gpu-opengl", not(feature = "gpu-d3d")))]
    let selector = selector.renderer_name("femtovg".into());
    selector
        .with_winit_window_attributes_hook(|attributes| {
            attributes
                .with_skip_taskbar(true)
                .with_transparent(true)
                .with_decorations(false)
        })
        .select()?;
    let _ole = (!automatic_test).then(dnd::OleGuard::enter);
    let writer = profile
        .as_ref()
        .map(|path| persistence::Writer::start(path.clone(), original))
        .transpose()?;
    let services_enabled = !automatic_test || profile.is_some();
    let app = App::create(
        state,
        displays,
        self_test || menu_test || edge_test || integration || reopen,
        !automatic_test,
        writer,
    )?;
    app.edge_pixel_test.set(edge_test);
    app.show()?;
    if services_enabled {
        app.start_shell(if integration || reopen {
            Some(vec![test_output.as_ref().unwrap().join("desktop-fixture")])
        } else {
            None
        })?;
    }
    if integration || reopen {
        integration_test::schedule(&app, test_output.unwrap(), reopen);
    }
    if self_test {
        self_test_schedule(&app, argument("--test-output"));
    }
    if menu_test {
        menu_self_test::schedule(&app, argument("--test-output"));
    }
    if edge_test {
        edge_self_test::schedule(&app, argument("--test-output"));
    }
    if let Some(path) = argument("--snapshot") {
        let weak = Rc::downgrade(&app);
        Timer::single_shot(Duration::from_millis(1400), move || {
            if let Some(app) = weak.upgrade() {
                if let Err(error) = snapshot(&app.windows[0], &path) {
                    eprintln!("取样失败：{error}");
                    std::process::exit(1);
                }
                println!("Slint render snapshot OK: {}", path.display());
            }
            let _ = slint::quit_event_loop();
        });
    }
    if let Some(milliseconds) =
        argument("--close-after-ms").and_then(|p| p.to_string_lossy().parse::<u64>().ok())
    {
        Timer::single_shot(
            Duration::from_millis(milliseconds.clamp(100, 120000)),
            || {
                let _ = slint::quit_event_loop();
            },
        );
    }
    slint::run_event_loop()?;
    app.finish_animation();
    let saved = app.flush_save();
    let session_ending = app.session_ending.get();
    app.shell.borrow_mut().take();
    drop(app);
    shell_menu::clear_handler();
    dnd::clear_callbacks();
    drop(_ole);
    if session_ending {
        if let Err(error) = saved {
            eprintln!("结束会话保存失败：{error}");
        }
    } else {
        saved?;
    }
    if integration || reopen {
        integration_test::result()?;
    }
    Ok(())
}
fn snapshot(ui: &DesktopBox, path: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    let buffer = ui.window().take_snapshot()?;
    let sample_x = (buffer.width() / 2) as usize;
    let sample_y = (22.0 * ui.window().scale_factor()) as usize;
    let pixel = buffer
        .as_slice()
        .get(sample_y * buffer.width() as usize + sample_x)
        .ok_or("无效标题像素位置")?;
    let file = std::fs::File::create(path)?;
    let mut encoder = png::Encoder::new(file, buffer.width(), buffer.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()?
        .write_image_data(buffer.as_bytes())?;
    if pixel.a == 0 {
        return Err(format!(
            "Slint 标题区域实际渲染校验失败：pixel={pixel:?}, size={}x{}, scale={}",
            buffer.width(),
            buffer.height(),
            ui.window().scale_factor()
        )
        .into());
    }
    if buffer.as_slice().first().is_none_or(|p| p.a != 0) {
        return Err("圆角外侧像素不是透明，不能验收为无黑角".into());
    }
    Ok(())
}

// Explicit development CLI, exercises this application's own callbacks. No
// mouse/keyboard injection, real files, installed instance or shell toggles.
fn self_test_schedule(app: &Rc<App>, output: Option<PathBuf>) {
    let weak = Rc::downgrade(app);
    Timer::single_shot(Duration::from_millis(1600), move || {
        let Some(app) = weak.upgrade() else { return };
        let result = (|| -> Result<(), Box<dyn std::error::Error>> {
            if app.ready.borrow().iter().any(|r| !r) {
                return Err("Slint 窗口未初始化".into());
            }
            for ui in &app.windows {
                if ui.window().with_winit_window(windows_host::is_tool_window) != Some(true) {
                    return Err("任务栏隐藏标志未生效".into());
                }
            }
            let ui = &app.windows[0];
            ui.invoke_rename("Slint 交互自检".into(), 0);
            if ui.get_box_name().as_str() != "Slint 交互自检" {
                return Err("重命名回调未更新界面".into());
            }
            ui.invoke_file_click(0, false, false);
            ui.invoke_file_click(1, true, false);
            if app.state.borrow().boxes[0].selected.len() != 2 {
                return Err("多选回调失败".into());
            }
            ui.invoke_command(21);
            if app.state.borrow().boxes[1].items().len() != 4
                || app.state.borrow().boxes[0].items().len() != 4
            {
                return Err("跨盒批量索引移动失败".into());
            }
            if let Some(path) = &output {
                std::fs::create_dir_all(path)?;
                snapshot(ui, &path.join("initial.png"))?;
            }
            ui.invoke_select_tab(1);
            Ok(())
        })();
        if let Err(error) = result {
            eprintln!("SELF-TEST FAILED: {error}");
            std::process::exit(1);
        }
        let weak = Rc::downgrade(&app);
        let folder = output.clone();
        Timer::single_shot(Duration::from_millis(70), move || {
            if let Some(app) = weak.upgrade() {
                let progress = app.windows[0].get_animated_progress();
                if !(0.0..1.0).contains(&progress) || app.windows[0].get_tab_direction() != 1 {
                    eprintln!("SELF-TEST FAILED: right animation progress={progress}");
                    std::process::exit(1);
                }
                println!("right-animation progress={progress:.3}");
                if let Some(folder) = folder
                    && let Err(error) = snapshot(&app.windows[0], &folder.join("tab-right.png"))
                {
                    eprintln!("SELF-TEST FAILED: {error}");
                    std::process::exit(1);
                }
            }
        });
        let weak = Rc::downgrade(&app);
        let folder = output.clone();
        Timer::single_shot(Duration::from_millis(300), move || {
            if let Some(app) = weak.upgrade() {
                app.windows[0].invoke_select_tab(0);
                let weak = Rc::downgrade(&app);
                Timer::single_shot(Duration::from_millis(70), move || {
                    if let Some(app) = weak.upgrade() {
                        let progress = app.windows[0].get_animated_progress();
                        if !(0.0..1.0).contains(&progress)
                            || app.windows[0].get_tab_direction() != -1
                        {
                            eprintln!("SELF-TEST FAILED: left animation progress={progress}");
                            std::process::exit(1);
                        }
                        println!("left-animation progress={progress:.3}");
                        if let Some(folder) = folder
                            && let Err(error) =
                                snapshot(&app.windows[0], &folder.join("tab-left.png"))
                        {
                            eprintln!("SELF-TEST FAILED: {error}");
                            std::process::exit(1);
                        }
                    }
                });
            }
        });
        let weak = Rc::downgrade(&app);
        let folder = output.clone();
        Timer::single_shot(Duration::from_millis(620), move || {
            if let Some(app) = weak.upgrade() {
                let original = app.state.borrow().boxes[0].rect.height();
                app.windows[0].invoke_command(1);
                let weak = Rc::downgrade(&app);
                Timer::single_shot(Duration::from_millis(80), move || {
                    if let Some(app) = weak.upgrade() {
                        let state = app.state.borrow();
                        let height = state.boxes[0].rect.height();
                        let min = desktopbox_core::layout::px(44, state.boxes[0].display.dpi);
                        drop(state);
                        if height <= min || height >= original {
                            eprintln!("SELF-TEST FAILED: fold intermediate height={height}");
                            std::process::exit(1);
                        }
                        println!("fold-animation intermediate-height={height}");
                        if let Some(folder) = folder
                            && let Err(error) =
                                snapshot(&app.windows[0], &folder.join("fold-middle.png"))
                        {
                            eprintln!("SELF-TEST FAILED: {error}");
                            std::process::exit(1);
                        }
                    }
                });
            }
        });
        let weak = Rc::downgrade(&app);
        let folder = output.clone();
        Timer::single_shot(Duration::from_millis(980), move || {
            if let Some(app) = weak.upgrade() {
                if app.animation_timer.running() || app.animation.borrow().is_some() {
                    eprintln!("SELF-TEST FAILED: fold timer did not stop");
                    std::process::exit(1);
                }
                if let Some(folder) = folder
                    && let Err(error) = snapshot(&app.windows[0], &folder.join("folded.png"))
                {
                    eprintln!("SELF-TEST FAILED: {error}");
                    std::process::exit(1);
                }
                app.windows[0].invoke_command(1);
            }
        });
        let weak = Rc::downgrade(&app);
        Timer::single_shot(Duration::from_millis(1350), move || {
            if let Some(app) = weak.upgrade() {
                if app.animation_timer.running() || app.animation.borrow().is_some() {
                    eprintln!("SELF-TEST FAILED: expand timer did not stop");
                    std::process::exit(1);
                }
                println!(
                    "SELF-TEST OK: callbacks, model sync, bidirectional tabs, fold/expand intermediate, stopped timers, hidden taskbar"
                );
            }
            let _ = slint::quit_event_loop();
        });
    });
}
