# Slint + Rust 整体重构

2026-10-01，按用户指定技术栈实施。1.14 优化版功能为基准，Native 0.2.13 与静态玻璃预览保留，不替换安装版或更改自启动。

## 架构与边界

- `DesktopBox.Native` 的 config / geometry / layout / index / management / theme 是现有共享 Rust 核心。新增 `windows-platform` feature；Slint 项目关闭该 feature，复用同一份代码，不链接旧 Win32 界面，不复制业务模块。
- `DesktopBox.Slint/ui` 用声明式组件实现标题、标签、文件视图、选择、菜单和弹窗，动画由属性状态驱动。
- Slint 控制器只发布变化后的 UI 模型；文件、布局约束和选择状态仍由 Rust 处理。避免每帧重新创建整个文件模型。
- 独立 Windows 适配层负责 HWND、多屏物理坐标、Shell 文件打开及后续托盘、OLE、桌面 owner。Slint 自带普通窗口不等于桌面盒子；Win+D / 收边置顶必须单独回归。
- GPU 渲染已比较 FemtoVG/OpenGL 与 FemtoVG-WGPU/D3D12，当前默认 OpenGL，保留 D3D12 独立构建；不启用 Qt、软件渲染或 Skia。是否比现版低占用只能实测决定，不能以框架宣传值代替程序数据。
- 亚克力不是 Slint 半透明颜色。现有 HostBackdrop + 每屏共享合成链为后续接入基准，不用截图/CPU 模糊替代实时背景；光学折射继续实验性处理。

## 执行顺序

1. 独立工程、锁定依赖、共享核心与迁移清单。
2. 可运行 Slint 盒子：标题、八方向缩放、标签方向过渡、折叠、选择、滚动、重命名、主题和基础设置；独立演示 / 显式配置只读导入。
3. 布局控制器：吸附、联动缩放、视窗约束、自动折叠、位置持久化；跨盒批量索引操作。
4. Windows 桌面层：托盘、Win+D、Explorer 生命周期、上下左右边缘行为、混合 DPI / 负坐标 / 热插拔。
5. OLE、文件右键、索引通知、配置原子保存/迁移、实时背景桥接。补齐 1.14 对齐表中的未完成项。
6. 逐项功能回归、长期 CPU / GPU / 内存 / 句柄 / 动画帧时和串流验收，通过后才制作安装包并讨论替换。

## 完成条件

界面编译或演示运行仅代表新前端可用，不代表整个软件已重构完成。每项明确区分代码接入、自动测试和真实桌面验收。配置默认不读取 AppData 或修改运行中的安装版；测试文件与布局单独隔离。

## 0.3.0 执行结果（保留历史）· 2026-10-01

阶段 1 与界面/控制器主干已完成；阶段 2、3 的基础交互已接入但未完成真实桌面验收，阶段 4–6 尚未完成。整个软件重构仍在进行，当前没有生成稳定安装包。

| 范围 | 当前实现 | 验证边界 |
| --- | --- | --- |
| 新前端 | Rust + Slint 1.18.1，共享现有 Rust 核心，不链接旧渲染器 | 两种 GPU 后端通过严格 Clippy 与单元测试 |
| 窗口与外观 | 44 DIP 标题、14 DIP 圆角、物理像素描边、工具窗口标志，声明式八方向缩放 | 渲染输出的圆角外侧 Alpha 为 0，HWND 工具窗口样式自检通过；不是 Win+D 或桌面 DWM 验收 |
| 动画 | 180ms 双向标签平移、240ms 折叠/展开及下方堆叠跟随 | 两方向和折叠均实际取样到中间帧；结束后动画计时器停止 |
| 选择/文件 | 单选、Ctrl/Shift、Ctrl+A、框选、滚动虚拟化、双击打开引用、菜单批量跨盒移动索引 | 自检调用自身回调；没有移动真实磁盘文件，没有验证 OLE 鼠标拖放 |
| 布局 | 吸附开关、联动开关、工作区内缩、联动压缩/自动折叠、堆叠展开约束 | 单元测试覆盖负坐标和 144 DPI 工作区；实际混合 DPI/热插拔待回归 |
| 管理 | 盒子/标签重命名、添加标签、六种基础视图、主题透明配方预览 | 中文 IME、菜单位置、详细信息元数据和标签溢出待接入/人工回归 |
| 配置 | 默认演示、显式 `--config` 只读导入 | 不自动读取或写回 AppData，不更改旧安装版、自启动或用户布局 |
| 实时背景 | 尚未桥接；默认实色，透明主题只标为配方预览 | 不把半透明颜色当作亚克力，没有实时截图/CPU 模糊实现 |

资源控制：显示器拓扑缓存，不在每帧枚举；图标缓存上限 256 项；可见项模型原位更新；16ms 时钟仅在空间动画期间启动，无空闲背景轮询。模型更新减少重建并不等于所有重绘都消失。

### 测试记录

- 新 Slint 状态层：7 项测试通过，OpenGL 与 D3D12 配置各验证一遍。
- 关闭旧前端 feature 的共享核心：27 项测试通过。
- 原 Native 默认构建：56 项测试通过，保持原有功能 feature 默认开启。后两组部分重叠，不计为 90 个独立测试。
- 两种渲染配置均通过 `clippy --all-targets -- -D warnings`。
- 最终 OpenGL Release 的隔离回调自检和默认演示快照均退出码 0。
- 渲染图存于 `native/DesktopBox.Slint/runtime-migration/verified/`：`initial.png`、`tab-right.png`、`tab-left.png`、`fold-middle.png`、`folded.png`；默认演示为 `runtime-migration/preview.png`。它们是 Slint 渲染器输出，不是操作系统屏幕抓图。

已修正首次自检发现的两个问题：Slint 标题 Rectangle 默认居中导致标题错位；Winit 的跳过任务栏设置不等于 HWND 的工具窗口样式。现分别显式设置标题原点和 WS_EX_TOOLWINDOW / 清除 WS_EX_APPWINDOW。拖动采用物理鼠标坐标和单一共享布局计算路径，避免系统默认拖动与约束校正相互争夺坐标；这仍需真实鼠标和副屏验证。

最终审查再修正首次显示器读取早于 Winit DPI 初始化的问题：MSVC 构建嵌入 Per-Monitor V2 / asInvoker / longPathAware 清单，启动时验证线程 DPI context，避免先按虚拟坐标创建演示布局再改为物理坐标。新的默认渲染图为 660×525 物理像素，对应此屏幕 150% 下的 440×350 DIP 盒子。两条渲染路径带清单的 Release 回调自检都通过；仍不能代替混合 DPI 屏幕之间的实际拖动验收。

### 空闲资源短样本

同一台机器、最终带 DPI 清单的 Release、两个隔离演示盒子、实色、150% 缩放、无真实亚克力或用户索引；启动后约 3 秒预热、约 12 秒取样，进程约 20 秒自动退出。数据不是长期压力测试，也没有测量 GPU、功耗或串流。

| 渲染路径 | 末次工作集 | 末次私有内存 | 12 秒 CPU 时间增量 | 句柄开始→结束 |
| --- | --- | --- | --- | --- |
| FemtoVG-WGPU / D3D12 | 134.82 MiB | 230.12 MiB | 0 秒（计数精度内） | 504→506 |
| FemtoVG / OpenGL | 94.79 MiB | 171.99 MiB | 0.015625 秒 | 593→593 |

OpenGL 样本的末次工作集减少约 40.03 MiB，故暂作为默认后端；0 秒不是绝对零 CPU，短时句柄稳定或增加 2 也不能证明无泄漏。原 Native 曾测得更低内存，但场景不同，因此没有做“换 Slint 后比原版更省”的结论。是否达到低占用目标仍需相同真实配置、动画、目录变化、跨屏和长时稳定性比较。补清单前的一轮数据仅作调试观察，不再用其不同初始物理尺寸做最终比较。

### 0.3.0 保留产物

`native/DesktopBox.Slint/runtime-migration/DesktopBox-Slint-Preview.exe`，0.3.0 OpenGL 隔离预览，9,892,352 字节。

SHA256：`ACE12C125A9404CD1080B0EEC8D784AE4725CBD5091942B87E12C8B832FDA719`。

同提交源的 D3D12 比较构建为 `runtime-migration/d3d/DesktopBox-Slint-Preview.exe`，13,325,824 字节，SHA256：`CB813325BAE1DA8180D7A5937C426CF4DD5B653C2C07158A0E9AAC977B403CB2`。这些是未提交的本地构建产物，不是正式发行。

双击仅展示两个演示盒子；`⋯` → 关于 / 退出预览可退出。运行目录下旧比较构建只用于渲染路径实验，不应替代当前产物。未改动现有安装文件、开机启动或 GitHub 仓库。

### 下一步优先级

1. 可重用 Windows 桌面层：托盘、桌面 owner 与 Explorer 事件恢复，先消除 Win+D 黑屏/最小化回归风险；不得把 Slint 普通窗口直接认定为桌面窗口。
2. 配置快照、相对显示器定位、未知字段保留及原子写入，显式迁移测试通过后再启用写回；混合 DPI/热插拔与边缘缩入置顶同步接入。
3. Shell 图标、完整管理、真实 OLE/批量跨盒拖放、原生文件菜单与事件驱动索引监听。
4. 独立验证 Slint GPU 与现有原生 HostBackdrop 合成桥接，提供可调模糊及实色回退；不为通透感添加常驻截图或 CPU 模糊。
5. 使用实际配置做功能/资源/串流回归，再制作安装器和替换旧版；未完成这些步骤前不切换自启动。

## 0.3.1 菜单与模糊桥接 · 2026-10-01

本次以盒子的视觉语言重做菜单：独立、按需创建/复用的工具浮层，深色文本行、外观/布局/视图分组，Fluent 滑条、开关与输入框；重命名/关于在同一菜单子页显示。小屏按工作区内缩约束并滚动，折叠不裁掉菜单。设计范围和逐轮证据见 [菜单计划](slint-menu-blur-plan.md) 与 [菜单渲染 QA](../../native/DesktopBox.Slint/design-qa.md)。

原生 `live_acrylic.rs` 通过独立 `native-backdrop` feature 复用到 Slint，不复制模糊实现、不链接旧前端。透明主题启用 Windows Composition HostBackdrop + GaussianBlur，小面积背景 HWND 位于对应内容窗口下方；共享工厂/合成器，滑条改变真实 `Blur.BlurAmount` 标量。0–96 整数滑条和恢复 24 同时作用于菜单与盒子，与透明度独立；实色/不可用时禁用，错误回退实色。

调整合并为 16ms 单次任务，空闲停止；不截图、不在 CPU 上模糊、不反复创建效果或 HWND。关闭菜单/切换实色销毁对应宿主；工厂和 dispatcher 保留到进程退出，以避免重复初始化。背景桥接仍属实验：桌面 owner/Win+D、混合 DPI 和实际视觉层级并未因读回属性而得到验收，完整光学折射未实现。0.3.0 表格中的“尚未桥接”仅描述历史状态，不再代表最新源码。

### 本次验证

- Slint 8 项单元测试通过，Native 默认 53 库 + 3 启动路径测试通过。OpenGL 和可选 D3D 的严格 Clippy 通过；D3D 本次仅编译检查，不以旧 0.3.0 的运行结果代替新背景运行验收。
- 最终 OpenGL Release 菜单自检退出码 0：真实 GPU 属性读回 0/24/96；滑条不重建背景 HWND；工作区界限、任务栏隐藏工具样式、可见中文名称发布、菜单不受折叠裁切、短菜单/关于子页、共享菜单重开绑定和背景宿主清理通过；更新计时器结束。
- 原交互 Release 自检退出码 0：左右标签中间进度实际取样约 0.55，折叠中间高度 133 像素，模型同步、展开、停止计时器和隐藏任务栏样式通过。
- `--menu-test` 是明确的回调/渲染/GPU 属性隔离模式，不受外部窗口焦点变化收起菜单；正常运行保留失焦关闭。实际点击、Escape/键盘导航、中文 IME、跨屏和 GPU/串流仍需回归。
- PNG 位于 `native/DesktopBox.Slint/runtime-menu/release/`，合并对照输入 `comparison-full.png` / `comparison-details.png` 已实际打开检查。它们不包含原生背景 HWND，不证明 DWM 桌面磨砂外观。

### 最新产物

`native/DesktopBox.Slint/runtime-menu/DesktopBox-Slint-Preview.exe`，0.3.1 OpenGL 隔离预览，10,027,520 字节（约 9.56 MiB）。

SHA256：`51AD8F2B4347EE8B8266A5D3642EC55DC8F6161D902EFB37003105D383C02BBF`。

双击仍使用两个隔离演示盒子，默认实色；从 `⋯` 选择磨砂/玻璃启用实验背景及模糊滑条。未替换现有安装版、自启动、用户配置或上传 GitHub；本次没有生成稳定安装包。

### 0.3.1 最终产物空闲短样本

上述 SHA 对应文件，OpenGL、当前 96 DPI、两个展开的演示盒子；菜单回调模式恢复原始高度后关闭菜单，以 24 模糊停留。实色预热 3 秒，模糊预热 8 秒，各取样约 12.056 秒；只读本进程计数，随后自动退出。

| 状态 | 末次工作集 | 末次私有内存 | CPU 时间增量 | 句柄开始→结束 |
| --- | --- | --- | --- | --- |
| 实色 | 93.08 MiB | 160.75 MiB | 0 秒（计数精度内） | 643→643 |
| 模糊 24 | 124.70 MiB | 211.24 MiB | 0.015625 秒 | 934→934 |

模糊场景包含已创建但隐藏的菜单、合成器/dispatcher 和驱动缓存，差值不能全部归因于模糊算法。前一轮近终版短样本为约 91/111 MiB，存在初始化/缓存波动，以上以最终产物复测为准。不与历史 150% 样本或 Native/WPF 不同场景直接比较；不代表长期零 CPU 或无泄漏，未测量 DWM/驱动侧 GPU、功耗和串流。

## 0.3.2 边缘与关闭模糊补齐

最新产物改为 `native/DesktopBox.Slint/runtime-edge/DesktopBox-Slint-Preview.exe`。模糊 0 移除背景宿主，上/左/右支持二次向外拖动缩入、悬停展开、离开延迟收回、内容与背景同步置顶、拖出取消置顶；吸附组在拖动解锁之前捕获。独立预览保留，不替换现有安装版。

Slint 11 项、Native 56 项单元测试通过，OpenGL/D3D 严格检查通过。最终发行物三套回调/HWND/效果属性测试退出码 0；真实鼠标、桌面 owner/Win+D、混合 DPI、全屏应用、串流和长期资源仍待设备回归。实现、最终 SHA、渲染证据及本轮 150% 短样本见 [0.3.2 记录](slint-edge-docking.md)。以上 0.3.1 内容和资源样本保留为历史记录，不代替新版本验证。

## 0.3.3 边缘展开亮闪/残影

用户提供 6.272 秒 / 30fps 录屏，逐帧检查在约 1.0、2.8、4.7 秒的展开阶段有重复边框/按钮/图标。最新产物为 `native/DesktopBox.Slint/runtime-flash/DesktopBox-Slint-Preview.exe`，保持 OpenGL 和原透明色层，没有通过改成实色隐藏问题。动画中保持完整 GPU drawable，原生区域在绘制阶段提交并清理旧像素，移动禁止 GDI 旧像素复制；独立背景先布置几何再显示。

Slint 12 项、Native 56 项单元测试及 OpenGL/D3D 严格检查通过。发行物三套回调回归均通过；OpenGL 动画实际窗口帧缓冲的透明区域检查 229 次无残留。尚未获得修复后的用户录屏或验证最终 DWM 画面，不能据此断言真实设备亮闪已完全消失。分析、实现、产物和资源记录见 [0.3.3 记录](slint-flash-fix.md)。

## 官方依据

- [Backends & Renderers](https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backends_and_renderers/)：GPU / 软件能力和限制。
- [BackendSelector](https://docs.slint.dev/latest/docs/rust/slint/struct.BackendSelector)：锁定后端及 Winit 窗口创建 hook。
- [WinitWindowAccessor](https://docs.slint.dev/latest/docs/rust/i_slint_backend_winit/trait.WinitWindowAccessor)：访问真实窗口和事件过滤；标记为版本不稳定接口，因此固定 Slint 版本。
- [Slint Royalty-free 2.0](https://slint.dev/agreements/slint-royalty-free-license.pdf)：分发时保留合适的归属展示。本应用预览提供可访问的 AboutSlint，不改变原项目 MIT 声明；后续安装包另附第三方许可证。
- [Microsoft DPI 默认设置](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setprocessdpiawarenesscontext)：优先通过应用清单设置进程 DPI awareness，在任何 DPI 相关 UI/坐标 API 前确定。
