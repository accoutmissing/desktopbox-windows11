# 实时亚克力探针 0.1.0 首轮结果

- 日期：2026-09-05
- 范围：Phase 0 独立探针，不接入 DesktopBox 稳定版
- 技术：Rust 2024、windows-rs 0.62.2、Windows.UI.Composition
- 状态：Phase 0 基础视觉已由用户确认通过，可进入 Phase 1

## 已完成

- 创建独立无激活 Win32 工具窗口，不读取或写入 DesktopBox 配置。
- 通过 `ICompositorDesktopInterop` 建立 WUC `DesktopWindowTarget`。
- 用 Rust 实现最小 `IGraphicsEffect` / `IGraphicsEffectD2D1Interop` Gaussian Blur 描述，不引入 Win2D、WinUI 3 或 .NET 运行时。
- 同一 EffectFactory 建立 HostBackdrop 与 Backdrop 两个 Brush；右键切换两条路径，第三档为实色降级。
- 背景、色调、标题层、内容占位和状态点全部位于同一 retained-mode Visual 树。
- 背景和内外边界使用 WUC RoundedRectangleGeometry 裁切。
- 拖动时只调用 `SetWindowPos`；Backdrop Brush 与效果链保持存活，不在移动中重建。

## 自动校验

- `cargo fmt --check`：通过。
- `cargo clippy --release --offline -- -D warnings`：通过。
- `cargo test --release --offline`：通过。
- Release 构建：通过，单文件 EXE 150,016 bytes。
- 启动后进程保持响应。
- 首次 20 秒空闲采样：
  - CPU 时间增量：0 秒；
  - 采样平均 CPU：0%；
  - Working Set：10.37 MiB；
  - Private Memory：1.72 MiB；
  - 句柄：156，采样期间稳定。

以上仅证明应用侧没有轮询/持续 CPU 工作。WUC/DWM 的 GPU 成本必须在视觉路径确认后，再通过 GPUView/WPA 和串流回归测量。

## 需要人工观察的项目

系统的界面检查工具不会枚举 `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` 探针窗口，因此本轮没有把“进程成功”错误地当作“视觉效果已通过”。需要直接观察：

1. 青色状态点的 HostBackdrop 模式是否具有实时模糊；
2. Explorer 桌面框选是否在卡片后方实时可见；
3. 左键拖动时有无黑帧、递归、残影或两位置闪现；
4. 右键切换到绿色 Backdrop 后，失焦状态是否仍连续；
5. 放到副屏后采样位置是否正确；
6. OBS/串流画面中的卡片是否可见且稳定。

## 用户视觉确认

- 2026-09-05：用户确认当前探针“效果可以”。
- 探针默认启动在青色状态点的 HostBackdrop 模式，因此 Phase 1 以 **HostBackdrop + GPU Gaussian Blur** 为主路径。
- Backdrop 模式继续保留为诊断对照，不作为默认路径。

该反馈使 Phase 0 从“合成管线可运行”升级为“主机上的基础视觉可用”。副屏往返、持续拖动、完整 DesktopBox UI、串流和长期资源占用仍属于 Phase 1/2 验收范围，不能据此直接替换稳定版。

## Phase 1 接入进展（2026-09-05）

- 保留现有 DirectComposition 内容/输入宿主，新增位于其正下方的 click-through WUC 背景宿主；两层共用同一组盒子几何。
- 每个显示器只创建一个 WUC Target；同屏所有盒子共享一个 HostBackdrop EffectFactory 和 Brush。
- 移动、缩放、展开/收缩只同步 Visual 的 Offset、Size 与圆角 Clip，不截图、不重建效果链、不增加逐帧定时器。
- 实时路径创建失败时自动回退到原有静态壁纸磨砂，不阻止盒子显示。
- 启用实时路径时不再启动旧的 Explorer 框选重绘钩子，避免重复框选层和额外输入处理。
- 托盘隐藏、恢复和显示器宿主重建会同步管理内容层与背景层可见性。

自动检查结果：

- `cargo fmt --check`：通过；
- `cargo clippy --all-targets --offline -- -D warnings`：通过；
- `cargo test --release --offline`：36 项全部通过；
- 双显示器跨屏/宿主重建自检：通过，测试盒从显示器 0 迁移至显示器 1 并复用原内容 Surface；
- Release 构建：通过，实验 EXE 537,088 bytes。
- 完整实验版首次 20 秒空闲采样：CPU 时间增量 0 秒、Working Set 44.66 MiB、Private Memory 58.17 MiB、488 个句柄；句柄增量 2，进程保持响应。

Phase 1 使用独立互斥体和独立 `boxes.json`，可与稳定版并行验证且不会改写用户配置。仍需用户完成视觉、持续交互、Win+D 与串流回归，验证通过后才进入正式主题开关和自动降级阶段。

## Phase 1.1 模糊度调节（2026-09-05）

- 新增配置字段 `settings.acrylicBlurRadius`，旧配置缺省为 24；可调范围后续由 0–48 扩展为 0–96。
- “主题样式”菜单新增“调整实时模糊度…”滑条。
- 滑动时只修改共享 `CompositionEffectBrush` 的 `Blur.BlurAmount` 属性，所有屏幕即时同步，不重建效果链和 Visual。
- 取消恢复进入对话框前的数值；确定后原子写回配置。
- Clippy 零警告；Release 全量测试由 36 项增加至 37 项，全部通过。

## Phase 1.1 点击穿透修正（2026-09-05）

- 首版 WUC 背景 HWND 虽使用 `WS_EX_TRANSPARENT` 和 `HTTRANSPARENT`，透明的整屏窗口在部分窗口层级下仍可能参与命中，表现为桌面存在不可点击遮罩。
- 背景 HWND 现同时使用 `WS_DISABLED`，并在每次盒子几何同步时设置与内容宿主一致的稀疏 HRGN；盒子外区域从物理窗口范围中剔除。
- 只读窗口审计确认：主屏内容层与实时背景层均为复杂区域，边界一致；空副屏两层均为空区域，背景不再覆盖整屏。
- 修正后 Clippy 零警告，37 项 Release 测试全部通过。

## Phase 1.1 滑条视觉统一（2026-09-05）

- 模糊度面板改为 Windows 11 深色原生对话框：沉浸式深色标题栏、系统圆角、Segoe UI Variable 字体与 24 DIP 页面边距。
- 信息层次调整为标题、实时数值、说明、系统 Trackbar、两端语义标签和底部主/次按钮。
- EXE 内嵌 Common Controls v6、Per-Monitor V2 和长路径清单；`mt.exe` 已确认三项均存在于 Release 资源。
- 布局继续按当前窗口 DPI 缩放；滑条的实时属性更新和取消恢复逻辑不变。

## Phase 1.2 宽幅模糊与自动收边（2026-09-05）

- 实时模糊范围扩展为 0–96；滑动时仍只修改共享 GPU Brush 属性，不重建效果链。
- 自动收边采用二次向外拖动手势：盒子必须先处于工作区上、左或右侧的内缩边界，再向外超过 32 DIP 才会触发，避免普通移动和跨屏迁移误触；底部保留给任务栏和盒子调整操作，不触发收边。
- 按 12 DIP 吸附间距和投影重叠关系计算传递组；整组使用同一个刚性位移收边，保留盒子间距、对齐和相对尺寸。
- 隐藏后仅保留 8 DIP 的稀疏窗口区域用于唤醒；隐藏状态没有轮询。鼠标进入后使用 180ms 合成动画弹出，弹出期间才以 100ms 低频检测鼠标离开，650ms 后收回。
- 收边组存在期间内容宿主进入 Topmost 层，实时背景宿主继续紧邻其下；托盘“找回盒子”会取消收边并恢复普通窗口层级。
- 配置快照始终保存收边前的可见位置，避免重启后将盒子恢复到屏幕外。
- 新增收边触发、传递吸附组、刚性隐藏位移测试；Release 测试共 40 项全部通过，Clippy 零警告。
- 双屏调试自检覆盖跨屏迁移、收边、收边恢复、可见位置持久化、显示器宿主重建和托盘恢复，全部通过。
