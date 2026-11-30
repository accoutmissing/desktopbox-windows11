<div align="center">

# 🗂️ DesktopBox for Windows 11

**Modern, open-source Windows 11 desktop organizer — powered by WinUI 3 (Fluent 2) + Rust Core FFI.**

免费开源的 Windows 11 桌面整理工具 · 只引用不移动文件 · 零联网零遥测

![WinUI 3](https://img.shields.io/badge/UI-WinUI%203%20(Fluent%202)-0078D4?logo=windows)
![.NET 8](https://img.shields.io/badge/.NET-8.0-512BD4?logo=dotnet)
![Rust Core](https://img.shields.io/badge/Core-Rust%20FFI-DEA584?logo=rust)
![Platform](https://img.shields.io/badge/Platform-Windows%2011%20x64-0078D4)
![License](https://img.shields.io/badge/License-MIT-success)

</div>

---

> 将桌面散乱文件按类型或自定义通配符规则自动归类进**带标签页的桌面盒子**——**只保存路径引用、绝不移动原始文件**，脚本与快捷方式照常工作。支持 Windows 11 原生磨砂/液态玻璃材质、多盒磁性吸附与联动调整、贴边自动缩入、文件夹映射与原生右键菜单。

---

## ✨ 核心特性 · Features

| 模块 | 说明 |
| --- | --- |
| 🧹 **一键整理 & 通配符规则** | 扫描用户桌面与公共桌面，按类型（文件夹 / 图片 / 快捷方式 / 压缩包 / 文档 / 其他）增量归入标签盒子；支持自定义通配符规则（如 `*发票*`、`*.psd`）。 |
| 📌 **只引用、不移动文件** | 盒子仅存储文件路径引用，文件原地不动；桌面与文件夹映射目录均支持 `FileSystemWatcher` 实时同步。 |
| 🎨 **Fluent 2 视觉与动效** | 基于 Windows App SDK `DesktopAcrylicController`，支持**磨砂 / 液态玻璃 / 实色**与 `0–96` 连续通透度滑块、**深色 / 浅色 / 跟随系统**主题；内置方向感知的左右标签滑移动效、3 页分段卡片式设置浮层与可打断的闲置呼吸淡化过渡。 |
| 🧲 **多盒吸附与联动调整** | 拖动时按可见边框自动与屏幕边缘及其他盒子对齐（`12 DIP` 整齐间距，按住 `Alt` 临时跳过）；拉伸边缘时相邻盒子自动联动跟随。 |
| 📐 **边缘缩入与 6 种视图** | 支持上/左/右边缘自动缩入（仅留 `8 DIP` 激活条，可选点击防误触展开）；内置**中图标 / 大图标 / 小图标 / 列表 / 详细信息 / 平铺** 6 种视图。 |
| 📂 **文件夹映射 & 系统图标盒** | 可将任意本地目录映射为桌面盒子（支持进入子目录与返回上一级），支持一键创建包含「此电脑 / 回收站 / 控制面板 / 网络」的系统图标盒。 |
| 🖱️ **原生 Shell 图标与右键菜单** | 异步提取 48×48 Windows Shell 高清图标（256 项缓存），STA 独立线程承载原生 `IContextMenu` 右键菜单并追加「打开所在位置 / 复制路径 / 从盒子移除引用」。 |
| 🖥️ **深度桌面层集成** | 挂靠 `SHELLDLL_DefView` 桌面层（`Win+D` 自动恢复 Z-order）、单实例互斥保护、原生 Win32 托盘（Explorer 重启自动重建）、桌面图标一键显隐与开机自启。 |
| 🔒 **零联网、零遥测** | 完全离线运行，不收集或上传任何数据。 |

---

## 🖼️ 界面预览 · Preview

<p align="center">
  <img src="docs/preview-winui3.png" alt="DesktopBox WinUI 3 桌面整理效果" width="460">
</p>

---

## ⌨️ 快捷操作 · Shortcuts

| 快捷键 / 手势 | 功能 |
| --- | --- |
| `Ctrl + Alt + D` | **临时置顶 (Peek)** — 将所有盒子浮于普通窗口之上，再按或按 `Esc` 归位 |
| `Ctrl + F` | 打开 / 关闭盒内实时搜索栏 |
| `Alt + 拖动` | 临时跳过磁性吸附，像素级自由定位 |
| `双击项目` / `Enter` | 打开选中文件/应用（文件夹映射模式下进入子目录） |
| `Backspace` | 文件夹映射模式返回上一级目录 |
| `Delete` | 从盒子移除选中引用（不删除磁盘原文件） |
| `右键项目` | 弹出原生 Windows Shell 右键菜单 + 盒子引用操作 |
| `拖到上/左/右边缘` | 贴边自动缩入为 `8 DIP` 激活条，悬停或点击滑出 |

---

## 🔨 从源码构建 · Build from Source

### 环境要求 · Prerequisites

- **Windows 10 / 11 (x64)**
- [.NET 8 SDK](https://dotnet.microsoft.com/download/dotnet/8.0)（8.0+）
- [Rust 工具链](https://rustup.rs/) + MSVC Build Tools（仅重新编译 `desktopbox_core.dll` 时需要）

### 克隆与一键构建 · Clone & Build

```powershell
git clone https://github.com/accoutmissing/desktopbox-windows11.git
cd desktopbox-windows11

# 完整构建（编译 Rust 核心库 + 发布 WinUI 3 自包含版本到 release\winui-x64）
.\build-winui.ps1

# 或直接使用仓库预编译好的 desktopbox_core.dll 快速发布 WinUI 3
.\build-winui.ps1 -SkipRust
```

手动发布命令：

```powershell
dotnet publish src\DesktopBox.WinUI\DesktopBox.WinUI.csproj `
  -c Release -r win-x64 -p:Platform=x64 --self-contained true -o release\winui-x64
```

构建完成后直接运行 `release\winui-x64\DesktopBox.WinUI.exe` 即可使用（已包含完整 .NET 8 与 Windows App SDK 运行时，无需额外安装）。

### 运行 Rust 核心测试 · Run Tests

```powershell
cargo test --manifest-path native\DesktopBox.Native\Cargo.toml
cargo test --manifest-path native\DesktopBox.CoreFfi\Cargo.toml
```

---

## 🏗️ 项目结构 · Architecture

```text
desktopbox-windows11/
├── src/
│   ├── DesktopBox.WinUI/              # 当前主线：WinUI 3 (C# / .NET 8 / Fluent 2)
│   │   ├── App.xaml(.cs)              # 单实例、托盘、桌面监听、多盒吸附与联动算法
│   │   ├── Views/BoxWindow.xaml(.cs)  # 无边框盒子、6 种视图、方向动效、3 页设置浮层、贴边缩入
│   │   ├── Models/BoxModels.cs        # 与 Rust 核心兼容的 boxes.json 模型
│   │   ├── Interop/
│   │   │   ├── CoreBridge.cs          # P/Invoke 封装 desktopbox_core.dll
│   │   │   ├── CustomAcrylicBackdrop.cs # DesktopAcrylicController 连续材质控制
│   │   │   ├── Win32DesktopHost.cs    # 桌面层归属、热键、DWM 主题、WM_MOVING/WM_SIZING 子类化
│   │   │   ├── Win32TrayIcon.cs       # 原生 Win32 托盘与 TaskbarCreated 恢复
│   │   │   ├── ShellIconExtractor.cs  # 48×48 Shell 图标提取（WriteableBitmap + 256 缓存）
│   │   │   └── ShellContextMenuHost.cs# STA 线程原生 IContextMenu 右键菜单宿主
│   │   └── Native/desktopbox_core.dll # 预编译 Rust FFI 核心库
│   ├── DesktopBox/                    # 历史版本：WPF (.NET 8)
│   └── DesktopBox.ShellMenu/          # 历史版本：C++ 右键菜单 helper
├── native/
│   ├── DesktopBox.CoreFfi/            # Rust C-ABI FFI 动态库（供 WinUI 3 调用）
│   ├── DesktopBox.Native/             # Rust 核心逻辑（配置、分类、通配符规则、布局、索引）
│   └── DesktopBox.Slint/              # 历史预览：Slint + Rust 重构版本
├── docs/
│   └── design/winui3-migration-handoff.md  # WinUI 3 迁移与设计文档
└── build-winui.ps1                    # Windows 一键构建脚本
```

---

## ❓ 常见问题 · FAQ

**Q: 一键整理会移动或修改我的桌面文件吗？**  
**不会。** 盒子只保存文件路径引用，原始文件始终留在原位置。

**Q: 配置文件和日志保存在哪里？如何备份？**  
- 配置文件：`%LOCALAPPDATA%\DesktopBoxWinUI\boxes.json`（备份或迁移只需复制该文件即可）。
- 异常日志（如有）：`%LOCALAPPDATA%\DesktopBoxWinUI\crash.log`。
- 与旧版 Slint（`%LOCALAPPDATA%\DesktopBoxSlint`）和 WPF 配置目录完全隔离，互不干扰。

**Q: 首次运行出现 Windows SmartScreen 提示怎么办？**  
因个人开源构建未购买商业代码签名证书，点击「更多信息 → 仍要运行」即可。

---

## 📄 开源许可与致谢 · License

本项目采用 [MIT](LICENSE) 开源许可。

- 原始项目基于 [kof2000git/desktop_box](https://github.com/kof2000git/desktop_box)（MIT © kof2000git）演进，现已完成 WinUI 3 + Rust Core FFI 现代化重构。
- DesktopBox 为独立开源项目，与 Stardock Fences 无任何关联。
