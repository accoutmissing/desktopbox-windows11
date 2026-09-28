# DesktopBox 完整实时亚克力方案与可行性评审

- 日期：2026-09-05
- 当前原生基线：`DesktopBox.Native 0.2.5`
- 目标系统：Windows 11；当前测试机为 Build 22631.5768
- 状态：方案评审通过，可进入隔离原型；未达到本文验收门槛前不得替换静态磨砂稳定版

## 1. 结论

完整实时亚克力可以继续使用 **Rust + windows-rs** 实现，不需要为了这一项功能改回 .NET、WPF 或 WinUI 3。

推荐方案是：

1. 保留现有 Rust/Win32 的窗口、输入、文件管理、布局和配置逻辑。
2. 将每个显示器窗口的唯一合成根从当前 DirectComposition 树迁到公开的 `Windows.UI.Composition`（WUC）Visual Layer。
3. 通过 `CompositionBackdropBrush` / `CompositionHostBackdropBrush` 让 Windows 合成器直接采样视觉后方内容。
4. 用一个共享的 GPU 效果链完成模糊、颜色校正、色调和少量噪点；盒子移动只更新 Visual 的 `Offset`，不截图、不重新生成位图、不在 CPU 上逐帧模糊。
5. 保留现有“静态壁纸磨砂”和“实色”作为自动降级路径。

技术可行性高，但当前“一块覆盖整屏的 HWND、内部承载多个盒子 Visual”的结构，必须先证明 `Backdrop` 在 `WS_EX_NOACTIVATE`、不激活窗口、多屏和串流场景下都能采到正确的 Explorer 桌面内容。因此本评审批准的是 **隔离原型**，不是直接合并正式版。

## 2. 当前实现为什么不是真正的实时亚克力

当前 `win32.rs` 的磨砂背景流程是：读取各屏壁纸，生成约 1/6 分辨率的 DirectComposition Surface，执行一次高斯模糊，然后随着盒子位置移动该缓存图层。

它的优点是空闲占用低、结果稳定；局限是只能反映壁纸，不能实时显示：

- Explorer 桌面的框选矩形；
- 桌面图标及其状态变化；
- 盒子后方的其他窗口内容；
- 动态壁纸或其他实时桌面内容。

目前的实验性框选功能只是捕获鼠标后在 DesktopBox 自己的合成树中重画一个选择框，不等同于实时采样桌面。

## 3. API 选择

### 3.1 首选：WUC Backdrop / HostBackdrop

微软公开支持 Win32 程序使用 Windows Composition Visual Layer。`CreateHostBackdropBrush` 会在当前窗口绘制前采样 Visual 后方的区域，应用无法把像素读回 CPU；这正好满足“只显示、不复制、不轮询”的低占用目标。

候选分为两种，原型必须做 A/B 测试：

| 候选 | 优点 | 风险 | 定位 |
|---|---|---|---|
| `CreateHostBackdropBrush` | 系统直接管理，最有机会获得最低功耗；能避开窗口自身造成的递归反馈 | 透明度受系统设置和电源策略控制；失焦行为和自定义效果能力需在当前 Win32 宿主上实测 | 优先测试的低功耗候选 |
| `CreateBackdropBrush` + 自定义效果链 | 可控制模糊、色调、饱和度、噪点；Windows Terminal 已有“失焦 Backdrop”思路可参考 | 当前全屏透明宿主是否始终采到窗口后方而不是本 Visual 树，需要原型证明；效果链实现和 GPU 成本更高 | HostBackdrop 不满足视觉/失焦要求时的主候选 |

Win32 使用 HostBackdrop 时设置 `DWMWA_USE_HOSTBACKDROPBRUSH`。该公开属性从 Windows 11 Build 22000 开始支持；当前测试机 Build 22631 满足要求。

### 3.2 只作对照：DWM Desktop Acrylic

`DWMWA_SYSTEMBACKDROP_TYPE = DWMSBT_TRANSIENTWINDOW` 能让 DWM 绘制 Desktop Acrylic，但它作用于整个 HWND。当前 DesktopBox 每块屏幕只有一个覆盖整屏的宿主窗口，盒子只是该窗口内的稀疏 Visual，因此直接开启会把整屏窗口当作材质范围，无法独立控制每个盒子的圆角、色调和边界。

把架构改成“一盒一 HWND”可以绕开这个限制，但会增加窗口数量、跨屏迁移、Z 序、Win+D、托盘恢复、吸附联动和拖动重影的复杂度。它可以作为性能对照，不作为正式架构。

### 3.3 明确排除

- 不使用未公开的 `SetWindowCompositionAttribute` 或私有 `Dwmp*` 接口：系统版本兼容性不可控，已有开源实践报告拖动/缩放卡顿。
- 不用 Desktop Duplication 或 Windows Graphics Capture 作为背景源：需要持续取帧、纹理复制、逐屏同步和设备丢失处理，还要解决捕获到自身后的递归残影。
- 不用 `WDA_EXCLUDEFROMCAPTURE` 规避自身捕获：这可能让盒子也从 OBS、远程串流或系统捕获结果中消失。
- 不做屏幕截图轮询、CPU 模糊、定时器刷新或逐帧回调。

## 4. 推荐合成结构

每个进程只创建一套 Composition 资源：

- 一个 UI 线程 DispatcherQueue；
- 一个 `Compositor`；
- 一个共享的 D3D/D2D 设备；
- 一个共享 EffectFactory；
- 一张共享的 64×64 或 128×128 静态噪点纹理；
- 每个显示器 HWND 对应一个 `DesktopWindowTarget` 和一个根 ContainerVisual。

每个盒子只保留轻量的独立 Visual 参数：

```text
MonitorTarget
└─ RootContainer
   └─ BoxContainer (Offset / Size / rounded geometric Clip)
      ├─ BackdropSprite (Backdrop -> blur -> luminosity/exclusion -> tint -> noise)
      ├─ ChromeAndContentSurface (现有 D2D / DirectWrite 内容)
      ├─ HoverAndSelectionVisual
      └─ InnerBorderVisual (1 个物理像素)
```

WUC 必须成为一个显示器 HWND 上的**唯一根合成树**。不能让旧 DirectComposition 树和新的 WUC 树分别争用同一 HWND，否则容易重新引入空白帧、Z 序错乱和拖动残影。现有 D2D/DirectWrite 内容可绘制到 `CompositionDrawingSurface`，无需重写文字、图标和文件项目渲染。

圆角只能由同一份几何定义驱动：背景、内容、选中层和描边都引用同一个圆角尺寸。描边在 Clip 内侧按物理像素对齐，避免此前四角锯齿、白线粗细不一和 UI 盖住边线的问题。

## 5. 每帧行为与资源控制

### 5.1 移动

拖动盒子时只更新 `BoxContainer.Offset`。背景采样、模糊和合成由 DWM/WUC 在 GPU 上完成：

- 不重建 Brush；
- 不重建 EffectFactory；
- 不重新抓取壁纸；
- 不重画没有变化的项目内容；
- 不在 Rust 消息循环中建立 60/120/144 Hz 定时器。

这也是解决副屏拖动“两处闪现”的关键：鼠标位置、盒子 Visual 和点击区域必须都使用同一个目标屏幕的客户区坐标；跨屏只发生一次目标切换，不能在两个坐标系间反复换算和纠正。

### 5.2 缩放、展开和收缩

缩放时更新 `Size` 与 `Clip`；只有项目网格真正换行时才重画内容 Surface。展开/收缩动画复用现有 Backdrop Brush，只动画 Size、Clip 和必要的 Opacity，禁止在动画开始或结束时销毁再创建背景。这可避免展开闪白、收缩残影和首次动画卡顿。

### 5.3 静止

静止时 DesktopBox 自己不应持续提交帧或唤醒线程。若壁纸、桌面框选或后方窗口变化，更新由系统合成器负责。应用仅在输入、文件索引变化、系统设置变化和设备事件到达时处理消息。

### 5.4 视觉配方

先采用范围值并以真实截图和对比度测试校准，不硬编码成唯一视觉参数：

- 中等半径模糊，避免“大半径 + 大面积”组合；
- 暗色色调初始 Alpha 约 0.48–0.62；
- 饱和度约 1.05–1.15；
- 少量 luminosity/exclusion 层稳定明暗对比；
- 共享静态噪点透明度约 1%–2%；
- 1 个物理像素的内描边，白色 Alpha 约 18%–26%；
- 标题栏可比内容区多一点色调覆盖，但不能叠加第二层独立背景亚克力；
- 正文文字最低对比度目标 4.5:1。

相邻吸附盒子不能把多个模糊层互相覆盖；重叠时也不得产生递归放大或明显接缝。

## 6. 自动能力选择与降级

主题提供三种用户可理解的选择：

1. **实时亚克力（自动）**：硬件、系统设置和运行场景允许时使用 WUC Backdrop。
2. **静态磨砂（省电）**：继续使用当前一次生成并缓存的壁纸模糊。
3. **实色**：完全不使用透明和模糊。

在实时模式内，按事件而不是轮询决定降级：

- `CompositionCapabilities.AreEffectsSupported/AreEffectsFast` 不满足；
- Windows“透明效果”关闭或变化；
- 高对比度模式；
- 节电模式开启；
- 远程会话/虚拟显示器无法稳定合成；
- D3D 设备丢失、WUC 初始化失败；
- 串流回归检测发现当前捕获路径不兼容。

降级顺序固定为：实时亚克力 → 静态磨砂 → 实色。切换时保留布局、透明度参数和 Visual 尺寸，不重建窗口，避免黑帧。

在原型未通过验收前，“实时亚克力”继续作为实验开关且默认关闭，稳定版仍默认静态磨砂。通过验收后才考虑把“自动”作为新设备默认值。

## 7. 多显示器规则

- 继续保持“一屏一个宿主和 Target”，不能用一张跨虚拟桌面的采样纹理。
- 进程统一使用 Per-Monitor V2 DPI 感知。
- 在原型阶段确定并固定 WUC 尺寸、Clip、BlurAmount 的单位；鼠标命中、工作区限制和窗口坐标最终必须落到目标显示器的物理像素。
- 跨屏时先根据指针/盒子中心确定最终显示器，再一次性转换为目标屏客户坐标；迁移当帧不再执行吸附纠正。
- 只有目标发生变化时迁移 BoxContainer 或重建该盒子的 backdrop brush；普通移动不触碰显示器级资源。
- 分别验证 100%、150%、200% 缩放，负坐标副屏、不同刷新率和不同分辨率组合。

## 8. 串流兼容策略

实时材质由 DWM 合成，是否能被某种捕获工具正确取得取决于其使用“显示器捕获、窗口捕获还是游戏捕获”。因此不能只在本地看起来正确就判定完成。

原则：

- DesktopBox 始终保留在正常 DWM 输出中，不设置排除捕获属性；
- 显示器捕获下盒子必须可见且背景无递归；
- 窗口捕获无法提供正确的后方内容时，允许自动改用静态磨砂；
- 串流开启期间不启动额外截图或捕获管线；
- 验证 OBS，以及用户实际使用的 Moonlight/Parsec/远程工具；
- 对比开启前后的编码器丢帧、DWM GPU busy time 和帧时间。

## 9. 验收门槛

所有数据都与当前静态磨砂基线在同一台机器、同一壁纸、同一盒子数量和同一采样时长下比较。

### 9.1 测试场景

- 单屏和双屏分别空闲 60 秒；
- 连续拖动一个盒子 20 秒；
- 连续缩放 20 秒；
- 展开/收缩 20 次；
- Explorer 桌面框选和桌面图标变化；
- 两盒吸附、重叠、联动调整；
- 主屏与副屏往返 50 次；
- 100%、150%、200% DPI，60/120/144 Hz 混合；
- 壁纸变化、透明效果开关、节电模式、设备丢失模拟；
- OBS 与实际串流工具在 1080p60/1440p60 或用户常用分辨率下运行。

### 9.2 功能和视觉

- 后方桌面选择框和内容变化在 2 个显示刷新周期内反映；
- 无黑帧、白闪、残影、自身递归影像或双位置闪现；
- 跨屏落点与命中区域误差不超过 1 个物理像素；
- 盒子圆角、背景 Clip、内容 Clip 和边线完全一致；
- 吸附盒子之间没有可见模糊接缝；
- 正文文字对比度不低于 4.5:1；
- 降级时不关闭窗口、不丢布局，最迟下一次合成提交显示静态或实色背景。

### 9.3 占用和稳定性

- 空闲 60 秒 DesktopBox CPU 中位数不高于 0.2%，且比静态版增加不超过 0.1 个百分点；
- 空闲时应用没有固定帧率定时器，非系统事件造成的唤醒平均不超过 1 次/秒；
- Working Set 与 Private Commit 相比静态基线增幅均不超过 15%；
- 每块屏额外 GPU 显存以 64 MiB 为警戒线；超过即调查 Surface 或效果实例是否重复；
- 空闲 DWM/GPU 引擎利用率相对基线增加不超过 0.5 个百分点；
- 交互停止后 2 秒内回到空闲基线；
- 50 次跨屏、100 次展开收缩后，窗口/GDI/USER 句柄和显存没有持续增长；
- 串流编码丢帧率相对基线增加不超过 0.1 个百分点；
- 60 Hz 下不出现超过 50 ms 的可见停顿；高刷新屏按刷新周期同比例收紧，并结合 GPUView/WPA 查看 DWM 队列。

工具上使用 PresentMon/ETW 查看帧时间，使用 GPUView/WPA 同时观察 DesktopBox、DWM 和编码器。只看任务管理器里的 DesktopBox CPU/GPU 百分比不足以证明低占用。

## 10. 分阶段实施

### Phase 0：独立探针

单独建立 `acrylic-probe.exe`，只包含一个无激活 HWND 和一个圆角盒子：

- A/B 切换 HostBackdrop 与 Backdrop 自定义效果；
- 验证失焦、Win+D、Explorer 框选是否实时；
- 验证没有自采样、黑底和圆角边线问题；
- 首轮采集空闲/拖动的 CPU、GPU、显存和帧时间。

任一候选无法在不激活宿主上稳定显示，就停止集成并保持静态磨砂，不扩大改动范围。

### Phase 1：单盒特性开关

- 在正式进程中只给一个测试盒子启用新根合成树；
- 保留一键切回静态磨砂；
- 记录 Brush/Effect/Target 重建次数、设备丢失次数和消息循环唤醒；
- 完成移动、缩放、圆角、展开收缩和文字对比度验证。

### Phase 2：多屏和串流回归

- 打开全部盒子和吸附联动；
- 验证混合 DPI、混合刷新率、负坐标副屏和冷启动；
- 执行 OBS/实际串流回归；
- 达到第 9 节门槛后，才把设置项从实验功能提升为正式主题。

## 11. 自行审核结果

| 项目 | 评估 | 说明 |
|---|---|---|
| Rust/windows-rs 可实现性 | 高 | 所需 WinRT/COM/Win32 API 均有公开接口，当前 windows-rs 版本可扩充相应 feature |
| 与当前代码整合难度 | 中 | 无需重写业务层，但必须把每屏合成根统一到 WUC，不能简单叠加一棵新树 |
| 低占用潜力 | 中高 | Retained-mode + 系统 backdrop 没有截图/CPU 模糊；真实 DWM/GPU 代价仍必须量化 |
| 视觉上限 | 高 | 可统一圆角 Clip、色调、噪点、描边和动画 |
| 副屏可靠性 | 中 | 架构支持，但跨 Target、混合 DPI 和显示器切换是主要风险 |
| 串流兼容性 | 中/待测 | 正常 DWM 合成大概率可见，但不同捕获方式不能靠文档保证 |
| 正式版准入 | 暂不通过 | 只批准 Phase 0 原型；通过全部门槛后复审 |

最终取舍：优先尝试 **HostBackdrop 的最低成本路径**；若它无法持续显示或视觉可控性不足，再测试 **Backdrop + 自定义效果链**。两者只要在低占用、副屏或串流中任一项不达标，就维持当前静态磨砂为正式方案，不引入 Desktop Duplication 兜底。

## 12. 主要资料

- Microsoft Learn：[Compositor.CreateHostBackdropBrush](https://learn.microsoft.com/en-us/uwp/api/windows.ui.composition.compositor.createhostbackdropbrush?view=winrt-26100)
- Microsoft Learn：[DWMWINDOWATTRIBUTE](https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/ne-dwmapi-dwmwindowattribute)
- Microsoft Learn：[DWM_SYSTEMBACKDROP_TYPE](https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/ne-dwmapi-dwm_systembackdrop_type)
- Microsoft Learn：[Acrylic material](https://learn.microsoft.com/en-us/windows/apps/design/style/acrylic)
- Microsoft Learn：[Using the Visual Layer with Win32](https://learn.microsoft.com/en-us/windows/uwp/composition/using-the-visual-layer-with-win32)
- Microsoft Learn：[CompositionCapabilities](https://learn.microsoft.com/en-us/uwp/api/windows.ui.composition.compositioncapabilities?view=winrt-26100)
- Microsoft Learn：[UISettings.AdvancedEffectsEnabled](https://learn.microsoft.com/en-us/uwp/api/windows.ui.viewmanagement.uisettings.advancedeffectsenabled?view=winrt-26100)
- Microsoft Learn：[PowerManager.EnergySaverStatus](https://learn.microsoft.com/en-us/uwp/api/windows.system.power.powermanager.energysaverstatus?view=winrt-26100)
- Microsoft Learn：[Desktop Duplication API](https://learn.microsoft.com/en-us/windows/win32/direct3ddxgi/desktop-dup-api)
- Microsoft：[Windows.UI.Composition Win32 samples](https://github.com/microsoft/Windows.UI.Composition-Win32-Samples)
- Microsoft Terminal：[unfocused acrylic implementation](https://github.com/microsoft/terminal/pull/15923/files)
- Intel：[PresentMon](https://github.com/GameTechDev/PresentMon)
- Microsoft Learn：[Using GPUView](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/using-gpuview)
- 参考性开源调查：[Win32-Acrylic-Effect](https://github.com/selastingeorge/Win32-Acrylic-Effect)
- 参考性开源调查：[window-vibrancy](https://github.com/tauri-apps/window-vibrancy)
