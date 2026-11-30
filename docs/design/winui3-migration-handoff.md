# DesktopBox WinUI 3 + Rust Core 迁移交接文档（v0.6.0 Starter）

本文档记录从 Slint 向 **WinUI 3（C# Fluent 2 UI）+ Rust `desktopbox_core.dll`（C-ABI 核心引擎）** 迁移的当前完成度、Windows 本机构建方式，以及因 Linux 沙盒限制**尚未编译/实测、需在 Windows 端接手完成的具体事项**。

## 1. 架构总览

* **Rust 核心动态库（`native/DesktopBox.CoreFfi` → `desktopbox_core.dll`）**：
  * 复用 `desktopbox-core` 的配置兼容（`boxes.json` camelCase）、盒子/标签管理、Unicode 通配符归类规则（`*` / `?`）、目录扫描（Folder Portal）与多维排序。
  * 通过 panic-safe C-ABI 导出 10 个函数：`dbx_free_string`、`dbx_version`、`dbx_load_config`、`dbx_save_config`、`dbx_new_box`、`dbx_new_system_icons_box`、`dbx_scan_directory`、`dbx_reconcile_roots_with_rules`、`dbx_sort_items`、`dbx_wildcard_match`。
* **WinUI 3 前端工程（`src/DesktopBox.WinUI`）**：
  * .NET 8（`net8.0-windows10.0.19041.0`）+ `Microsoft.WindowsAppSDK 1.6` + `Microsoft.Graphics.Win2D 1.3.1`，非打包自包含部署（`WindowsPackageType=None`）。
  * `Interop/CoreBridge.cs`：P/Invoke 安全封装，自动管理 UTF-8 JSON 与 `dbx_free_string`。
  * `Interop/CustomAcrylicBackdrop.cs`：基于 `Microsoft.UI.Composition` `HostBackdropBrush` + `Win2D` `GaussianBlurEffect` 的**单窗口**实时模糊背景（支持 0–96 连续模糊滑块、磨砂/液态玻璃/实色、深浅主题）。
  * `Interop/Win32DesktopHost.cs`：`SHELLDLL_DefView` Owner 归属、`WS_EX_TOOLWINDOW`、DWM 圆角、`Ctrl+Alt+D` 热键注册、桌面图标显隐、HKCU 开机自启。
  * `Views/BoxWindow.xaml(.cs)` & `App.xaml(.cs)`：无边框 44px 标题栏、Folder Portal 目录浏览与返回、可滚动标签栏、`Ctrl+F` 盒内搜索、拖放接收、位置锁定、闲置淡化与设置/通配符规则浮层。

## 2. 已验证项 vs. 未验证项（诚实边界）

| 模块 | 当前状态 | 说明 |
| --- | --- | --- |
| `native/DesktopBox.Native` | **已通过测试** | 32 项单元测试 + 严格 Clippy 全绿 |
| `native/DesktopBox.CoreFfi` (`desktopbox_core.dll`) | **已编译并验证** | 2 项 FFI 测试 + 严格 Clippy + `x86_64-pc-windows-gnu` Release 编译通过（1.2 MB，零 MinGW 运行库依赖，10 个 `dbx_*` 导出符号已用 `objdump` 核验） |
| `src/DesktopBox.WinUI`（C# / XAML） | **代码已就绪，未在 Windows 上编译** | Linux 环境无 Windows SDK / WinUI XAML 编译器，首次编译需在 Windows 本机或 GitHub Actions `windows-latest` 执行 |

## 3. Windows 端快速构建方式

### 方式 A：GitHub Actions 自动构建（推荐）
将压缩包内新增/更新的文件提交并推送到 GitHub 后，`.github/workflows/winui-ci.yml` 会在 `windows-latest` 上自动执行：
1. 编译 MSVC 版 `desktopbox_core.dll` 并复制到 `src/DesktopBox.WinUI/Native/`；
2. 执行 `dotnet publish` 输出自包含 `release/winui-x64`；
3. 上传可下载产物 `desktopbox-winui3-windows-x64`。

### 方式 B：Windows 本机一键编译
前提：安装 [.NET 8 SDK](https://dotnet.microsoft.com/download/dotnet/8.0)、Visual Studio 2022（含 Windows App SDK / C++ 桌面工具集）及 Rust 工具链。
```powershell
.\build-winui.ps1
# 若直接使用包内已预编译好的 src\DesktopBox.WinUI\Native\desktopbox_core.dll：
.\build-winui.ps1 -SkipRust
```

## 4. 需在 Windows 端接手补齐与验收的清单（按优先级）

1. **首次 XAML/C# 编译纠偏（P0）**
   * 在 Windows 上运行 `.\build-winui.ps1`，修复可能存在的 WinUI 3 1.6 / Win2D 1.3.1 API 签名差异（重点检查 `CustomAcrylicBackdrop.cs` 中 `CompositionTarget.GetCompositorForCurrentThread()` 与 `BlendEffectMode` 的视觉混合效果；若 `Multiply` 在浅色/深色下偏暗，建议改为 `CompositeEffect` 或 `ArithmeticCompositeEffect` 叠加 Tint + 极轻微噪点）。
2. **补齐 WndProc 子类化监听 `WM_HOTKEY` 与托盘图标（P0）**
   * `Win32DesktopHost.RegisterPeekHotkey(hwnd)` 已写好，但在 WinUI 3 中需通过 `Comctl32.SetWindowSubclass`（或 `WinUIEx`）截获 `WM_HOTKEY`（`0x0312`）回调并调用 `App.CurrentApp.TogglePeek()`。
   * 同步接入系统托盘图标（可直接复用 `src/DesktopBox` 或 `H.NotifyIcon.WinUI`）及 `EVENT_SYSTEM_FOREGROUND` Win+D 恢复钩子。
3. **接入真实 Windows Shell 图标与原生右键菜单（P1）**
   * 当前 `BoxWindow.xaml` 的 `DataTemplate` 使用了 `<FontIcon Glyph="&#xE8A5;" />` 占位图标；建议直接复用仓库里原 WPF 版的 `src/DesktopBox/Services/IconExtractorService.cs`（转换为 WinUI `SoftwareBitmapSource` 或内存 PNG `BitmapImage`）并开启 256 项 LRU 缓存。
   * 右键菜单可直接复用仓库里现有的 `src/DesktopBox/Native/ShellContextMenu.cs` 或 `DesktopBox.ShellMenu.exe`。
4. **对齐 6 种视图、边缘缩入动画与目录实时监听（P1）**
   * 为 `BoxWindow` 补齐 6 种视图（大/中/小/列表/详细信息多列/平铺）模板切换。
   * 补齐上/左/右边缘缩入（8 DIP 激活条、`edgeClickToReveal` 防误触、240ms 平滑展开）以及多盒吸附/联动缩放（可直接通过 `CoreBridge` 暴露 `desktopbox_core::layout` 的计算函数）。
   * 为 `box.organize` 和 Folder Portal 接入 `FileSystemWatcher`（带 300ms 防抖），实现文件增删改实时同步。
5. **真机硬件与资源回归（P2）**
   * 在 Windows 11 混合 DPI 双屏环境下验收：Win+D 不黑屏/不丢失、Explorer 重启恢复、0–96 模糊滑块无闪烁、空闲 CPU 增量归零及内存基线测量。
