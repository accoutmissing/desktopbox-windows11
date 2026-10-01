# DesktopBox Slint 重构

独立 Rust + Slint 1.18.1 工程。**目前是重构第一阶段，不是稳定版替代品，也不是完整实时玻璃。** 未替换现有安装版、自启动或配置。

最新可运行产物：`runtime-flash/DesktopBox-Slint-Preview.exe`（0.3.3 OpenGL Release）。双击显示隔离演示盒子，`⋯` → 关于 / 退出预览可退出。0.3.3 针对边缘展开时的亮闪/重影调整原生区域与 GPU 绘制顺序，见 [修复记录](../../docs/design/slint-flash-fix.md)。0.3.2 `runtime-edge/`、0.3.1 `runtime-menu/`、0.3.0 `runtime-migration/` 产物保留；[菜单 QA](design-qa.md) 是 0.3.1 的历史渲染验收。

## 运行与验证

```powershell
.\build.ps1 -Release
.\target\release\desktopbox-slint.exe
# 仅显式读取，不写回；不自动加载 AppData 或旁边的用户配置。
.\target\release\desktopbox-slint.exe --config "D:\Test\boxes.json"
.\build.ps1 -Test
.\build.ps1 -Check
.\build.ps1 -Renderer d3d -Release
# 构建独立的预览版安装包（Inno Setup 6.7+、x64 VC 运行库）。
.\package.ps1
# 已完成 Release 编译时，可跳过重复编译。
.\package.ps1 -SkipBuild
```

无需安装 .NET；构建需要本地 MSVC、Rust 1.92+，依赖版本由 Cargo.lock 锁定。默认试用 OpenGL GPU 渲染，D3D12/WGPU 为可选比较构建，两者不会一起进入默认发行物；本轮短样本 OpenGL 更省内存，不代表所有显卡或串流兼容性更好。不存在常驻截图、背景轮询或空闲动画计时器。

默认两个隔离演示盒子。标题空白处拖动，边缘八方向缩放，顶部 `⋯` 菜单管理/设置/退出，箭头折叠展开。单击 / Ctrl / Shift 选择、空白处框选、Ctrl+A、滚轮、双击文件引用；菜单可将选中索引移至下一盒子，不移动磁盘文件。所有变化只在内存中，退出后恢复演示/导入配置。

演示图标为内置 SVG；导入时使用已有 PNG 缓存，缺失图标先用文件夹替代。Shell 图标提取、完整详情元数据和索引监听待接入。默认实色；选择磨砂/玻璃会启用实验 Windows Composition 实时背景桥接。菜单模糊度 0–96，同时作用于盒子和菜单，一键恢复 24，与透明度独立；**0 表示关闭，移除所有背景宿主，仅保留 Slint 半透色层**，非零恢复背景。实色禁用，不支持时回退实色并提示。这里只做 GaussianBlur，不是完整光学折射。桌面图标按钮明确提示尚未迁移，不修改 Explorer。

上、左、右支持边缘缩入：先把盒子放到工作区的内缩边界，再向外拖至少 32 DIP 并松开。保留 8 DIP 激活条，悬停以 240ms 过渡展开，离开约 700ms 后收回。缩入状态及临时展开均全局置顶，拖回普通位置取消；鼠标在菜单操作时不收回。吸附开关开启时，会捕获拖动前的同屏吸附组一起缩入/展开，保持间距；超过工作区大小的组只缩入当前盒子，不压缩同伴尺寸。拖往相邻显示器不按缩入处理。暂不支持底边。

动画期间保持完整的原屏 GPU 可绘制区域，由 Slint 画布的透明部分实现视觉缩入；结束后才设置实际 8 DIP 原生裁切。裁切更新在渲染通知中提交，不单独触发 GDI 擦底，并清除新可绘区域的旧 RGBA 像素；移动不复制 GDI 旧内容。动画的短暂期间，完整 HWND 的输入范围会覆盖其原屏内矩形，静止时恢复精确边缘条。

菜单是按需创建并复用的独立工具窗口，沿用盒子的圆角、细描边和深色配色，按工作区内缩定位，小屏可滚动；重命名和关于在同一菜单中切换子页。所有修改仍仅保存在本次进程内。

## 代码结构

- `ui/desktop-box.slint`：44 DIP 标题、14 DIP 圆角、物理像素描边、方向标签过渡、文件卡片。
- `ui/menu.slint`：独立工具浮层、分组管理/外观/布局/视图、Fluent 滑条/开关/输入框、重命名与 AboutSlint 子页。
- `src/backdrop.rs`：共享 Native 的 `native-backdrop` feature；一个合成器/效果工厂、每个可见表面一个小面积点击穿透背景宿主，不链接旧 UI。非零滑条只更新 GPU 标量，16ms 单次合并；0、隐藏、实色移除背景宿主，非零重新创建；工厂和 dispatcher 保留至退出，避免反复初始化。
- `src/state.rs`：选择、框选、窗口约束、吸附、联动压缩、过小折叠、堆叠展开计划、批量索引移动、边缘组的完整/隐藏/可见几何。
- `src/presenter.rs`：只更新变化的模型行，虚拟化可见文件，最多 256 项图标缓存。
- `src/windows_host.rs`：显示器工作区、物理鼠标坐标、工具窗口样式、Shell 打开；不注入键鼠事件、不监控屏幕。
- `src/render_sync.rs`：动画期间保持 drawable 稳定，渲染阶段变更原生区域并清理旧像素，保存/恢复所有触及的 OpenGL 状态。
- `desktopbox-slint.manifest`：启动前声明 Per-Monitor V2；启动校验清单生效，防止首次工作区读取被 DPI 虚拟化。
- `src/main.rs`：单 UI 线程协调；重复时钟只在 240ms 空间动画期间运行，模糊调整使用会停止的单次任务，标签动画使用 Slint 属性时钟；没有两套事件循环。
- `desktopbox-core` 依赖：复用现有 Native 的配置/布局/索引/管理模块，关闭 `windows-platform`，不链接旧前端。

调试 CLI：`--self-test --test-output <隔离目录>` 调用程序自身回调并取样；`--snapshot <PNG>` 验证渲染标题像素及透明圆角；`--close-after-ms 20000` 用于短时资源采样。取样是渲染器输出，不是桌面 DWM 视觉验收；自检不操纵真实鼠标、Explorer、安装版或用户文件。

`--menu-test --test-output <隔离目录>` 顺序验证菜单与实际 Composition 模糊属性，测试不与配置导入组合；可加 `--test-hold-ms 22000` 在两盒恢复展开/24 模糊后停留，供 `tools/measure-preview.ps1` 对本程序取样。仅此显式测试模式不因外部程序获得焦点而收起菜单；正常运行保留失焦关闭，不能把回调自检算成实际点击外部验证。渲染器快照不包含单独的原生背景 HWND，不能用快照代替 DWM 外观验收。

`--edge-test --test-output <隔离目录>` 验证三个边缘、实际内容区域与背景的置顶样式、整组缩入/展开、完全隐藏成员的背景清理、菜单保护和拖出复位。和其他回调模式一样，不注入真实输入，原生焦点/悬停事件不影响显式检查。当前屏幕 HWND 检查不能替代混合 DPI 多屏、真实鼠标和全屏应用层级验收。

OpenGL 边缘自检还读回本程序实际 GPU 窗口帧缓冲的透明区域，检查动画中的旧 alpha 残留；不把离屏 PNG 当作已呈现窗口检查。此读回仅存在于显式 `--edge-test`，正常启动不会读像素或捕获桌面。仍不等同于 DWM 桌面最终画面的验收。

## 尚未迁移 / 验收

Windows 桌面 owner、Win+D、托盘、Explorer 恢复、真实多屏与热插拔；边缘行为及实验背景桥接的真实 DWM 层级与失效恢复验收；完整 OLE 拖放 / Shell 右键 / 目录监听；完整管理与设置、位置持久化、未知字段合并和配置原子保存。详细信息视图目前只有基础布局，标签宽度仍为估算且溢出导航未实现。Slint 文本输入 / 中文 IME、实际鼠标拖动、长时与 GPU / 串流均需人工/设备回归。

阶段、取样数据与验收记录见 [重构记录](../../docs/design/slint-rust-reconstruction.md)。现有 Native、WPF 1.14 和 A1/A2/A3 预览全部保留。

## 第三方许可

本项目自身继续保留原仓库 MIT 许可。Slint 按其 Royalty-free 2.0 桌面应用许可使用，顶层菜单“关于 / 退出预览”可访问官方 AboutSlint 展示；`package.ps1` 自动收集第三方许可、附带微软签名的应用本地 VC 运行库及其许可条款，安装包不包含用户配置、SDK、日志或测试录屏。

## 安装与发布

`DesktopBox.Slint.iss` 使用独立 AppId，安装到 `{localappdata}/Programs/DesktopBox Slint Preview`，不接管旧版自启动或迁移配置。安装包当前仍是 **Pre-release**，功能限制见上文及 [0.3.3 说明](../../docs/releases/slint-v0.3.3.md)。

构建脚本优先使用项目本地工具链，否则使用 PATH 中的 Cargo 与 `vswhere` 发现的 MSVC；可传入 `-CargoPath` / `-VcvarsPath`。安装包脚本可传入 `-InnoCompiler` / `-VcRuntimeDll`（x64 Microsoft VC143 CRT 的 `vcruntime140.dll`）；产物位于根目录 `release/slint-0.3.3/`。缺失的 workspace 根许可只从依赖清单指定的官方仓库下载，并固定到 crate 自带的提交 SHA，不跟随主分支。

安装器的显式 `/PACKAGETEST=1 /DIR="全新测试目录"` 模式仅用于隔离解包验收，不创建卸载登记、快捷方式或自启动、不运行程序，且拒绝写入已有目录。普通安装始终提供卸载器。

源码提交并将 `slint-v0.3.3` 标签推至 `origin` 后，可用根目录 `tools/github-private-release.ps1` 发布。它只允许当前私有仓库，读取本机 Git 凭据至内存、先创建草稿，上传并校验资产 SHA256 后再发布预览；拒绝替换已有 Release。

- [Slint license](https://github.com/slint-ui/slint/blob/v1.18.1/LICENSE.md)
- [Royalty-free 2.0](https://slint.dev/agreements/slint-royalty-free-license.pdf)
