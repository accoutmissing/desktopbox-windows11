# DesktopBox Slint 0.3.6 测试交接

交接日期：2026-10-27，Asia/Shanghai。本文面向接手测试的 agent，不是“全部验收通过”的声明。

## 1. 可直接转交的任务

> 请先完整阅读本文，再测试 DesktopBox Slint 0.3.6。重点验证：缩入上/左/右边缘后，透明置顶窗口是否仍阻挡下方其他程序的点击；悬停弹出及缩回动画是否闪白或残影；整组吸附、副屏混合 DPI、Win+D 是否正常。先隔离测试，再做获得授权的实机操作。区分历史自动化结果、本轮实际观察和未测项目，输出复现步骤、环境、证据、严重程度及复测建议。默认只测试和报告，不修改代码、不替换安装、不改自启动、不重启 Explorer、不发布 GitHub。不要以回调自检或离屏截图通过代替真实鼠标和 DWM 验收。

用户核心取舍：低资源占用、效果美观、副屏兼容。外观/交互参考旧 WPF 1.14 优化版，但当前 Slint 重构版尚未完整迁移其全部功能；Native 0.2.13 也不是当前 Slint 前端。

## 2. 本机基线与定位

2026-10-27 交接时做了只读核实，**没有重新运行测试套件或操作界面**：

| 项目 | 当前核实结果 |
| --- | --- |
| 安装登记 | DesktopBox Slint Preview 0.3.6 |
| 常驻实例 | 1 个；当时 PID 25472，仅供定位，后续必须重新查询 |
| 配置 | 2 个盒子；当时配置最后修改时间为 2026-10-07 19:21 |
| 启动错误日志 | `runtime.err.log` 当时为 0 字节，不代表长期无故障 |
| 自启动 | `DesktopBox Slint.lnk`；目标为当前安装 exe，无命令行参数 |
| 自启动描述 | DesktopBox Slint 0.3.6 |
| 旧版备份 | 下文所列 2026-10-07 更新备份仍存在 |

绝对路径：

```text
源码根目录：
D:\Backup\Documents\ChatGPT\New project\desktopbox-windows11

当前安装 exe：
C:\Users\Administrator\AppData\Local\Programs\DesktopBox Slint Preview\DesktopBox-Slint-Preview.exe

当前用户配置及图标缓存目录：
C:\Users\Administrator\AppData\Local\DesktopBoxSlint
  boxes.json
  icons\
  runtime.out.log
  runtime.err.log

当前启动项：
C:\Users\Administrator\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup\DesktopBox Slint.lnk

本地安装包：
D:\Backup\Documents\ChatGPT\New project\desktopbox-windows11\release\slint-0.3.6\DesktopBox-Slint-Preview-0.3.6-Setup-x64.exe

历史 QA 证据：
D:\Backup\Documents\ChatGPT\New project\desktopbox-windows11\release\slint-0.3.6\qa-20261006-2c7c357a5dc640d68bfec2f76e2749bb

更新前备份：
D:\Backup\Documents\ChatGPT\New project\desktopbox-windows11\release\slint-0.3.6\upgrade-20261007-af8b5f25924a4986a3a77e5f7453617b
  Slint-0.3.5-install\
  profile-before-update\
  profile-after-close\
  startup-before-update.lnk
  install.log
```

本轮复核的当前安装 exe 和 `native\DesktopBox.Slint\target\release\desktopbox-slint.exe` SHA256 相同，也与历史交付的 0.3.6 应用哈希一致；不要仅靠文件名或 PID 判断版本。

```text
0.3.6 应用 SHA256：
7B76F8151A7DE7D20740AB6772FBF5FD4104441F8733E7BEA27F43139D7CA5CE

0.3.6 安装包 SHA256（6,182,628 字节，本轮复核）：
0D006E2A8B21390C9973C81280DE93273F2EC80370C9D2C0FA59871E4BA93060

0.3.5 应用 SHA256（历史回退基线）：
722FD925B0E20CC758A2BC09A0C6EEF2DDA0F4467619437F2744CE7E0492B5DA
```

重要：Git HEAD 仍为 `6cf98b67e131e2568ef537a7ea040ed6ae2479e1`（0.3.3 预览提交）。0.3.4～0.3.6 的源码变化、服务模块及部分设计记录仍在脏工作区，含未跟踪文件；本轮未提交/推送，也未发布 0.3.6 GitHub Release。**重新 clone 仓库不能视为拿到当前安装版源码。** 不要 reset、clean、checkout 覆盖这些文件。`release/`、工具链和历史 QA 证据被 Git 忽略，需本机访问或另行授权交付。

## 3. 最近两次修复及预期边界

### 0.3.5：动画闪烁与右侧白色长线

- 白线来自零溢出时误显示的自绘滚动条：Rust/Slint 对分数 DIP 高度取整不同。改用 Rust 布局的 `max_scroll` 判断，折叠或无实际溢出时不显示。
- 背景 HWND 在边缘动画中曾逐帧缩放、裁切和重复 restack。0.3.5 改成屏内固定尺寸，只平移 WUC visual，并缓存几何/模糊/层级更新。
- 这修正了代码中的潜在闪烁路径，不等于已证明所有 DWM/驱动组合无闪烁。

### 0.3.6：缩入置顶后阻挡下方点击

- 0.3.5 遗漏背景 HWND 的结束态区域：内容虽只剩边缘条，置顶背景窗口却仍占完整矩形。
- 透明、禁用输入和 `HTTRANSPARENT` 不能当作可靠的跨进程点击穿透保证。
- 0.3.6 让背景与内容在静止缩入后都仅保留 **8 DIP 激活条**；开始弹出时恢复完整区域，结束缩回时再收窄，缓存后每轮弹出/缩回最多两次背景区域变化，不逐帧裁切。
- 另一个盒子的动画不应解除已缩入盒子的窄条裁切。完全隐藏的组成员不应留下可见内容 HWND 或背景宿主。
- 保留全局置顶、悬停弹出、整组缩入及拖出后取消置顶。

目前设计参数：标题 44 DIP、圆角 14 DIP、工作区内缩 12 DIP；边缘外拖门槛 32 DIP；激活条 8 DIP；空间过渡约 240ms；离开约 700ms 后缩回；标签切换约 180ms。实际机器应记录缩放比例，不将 DIP 当作物理像素。

缩入手势：先把盒子拖到本屏工作区内缩边界，松开，再继续向外拖至少 32 DIP 并松开。支持上/左/右，**不支持底边**。相邻显示器接缝处的跨屏拖动不应误触缩入。开吸附时捕获拖动前同屏连接组；组尺寸大于工作区时仅缩入当前盒子是现有退化策略。

已知边界：约 240ms 动画期间为了稳定 GPU drawable，会暂时恢复参与动画成员的完整输入矩形；结束后必须变回窄条。若仅在过渡期间短暂挡点，应单独报告交互限制；**等待动画结束后仍挡点则是本次修复失败**。

## 4. 测试安全与隔离

- 测试任务本身不授权覆盖生产配置、安装/卸载、修改启动项、重启 Explorer、变更真实显示器设置、重启系统或推送仓库；这些需另行确认。
- 先记录真实盒子布局和设置。能用隔离 profile 的测试不要改当前 profile；实机拖动会自动保存生产布局，应先获同意、备份并约定恢复方式。
- 活配置有独占锁 `boxes.json.slint-lock`。在线备份应跳过此锁以及 `runtime.out.log`、`runtime.err.log`；复制 `boxes.json`、其备份及 `icons/`。严格一致的快照应在用户同意正常保存退出后取得，不能强删锁来并发写入。
- 文件操作优先使用测试夹具目录；不得为了测试删除真实桌面文件。真实桌面新增/删除索引验收若需造文件，先明确范围与用户同意。
- 不按进程名批量结束程序。超时最多结束自己启动、经路径/PID/创建时间核实的测试进程，并将超时记为失败。
- 截图/录屏可能包含个人文件名、壁纸和其他应用内容；仅保留本地授权目录，不上传凭据、用户配置或媒体。本文不包含访问令牌，不需要提供令牌才能本机测试。
- UI 自动化使用当前环境允许的计算机控制接口并先读适用 skill；不可用时明确标记待人工测试，不用私自注入键鼠/窗口消息绕过限制。
- 普通启动且不带参数会读取/写回真实 AppData。未知/拼错参数不保证被拒绝：尤其必须写 **`--integration-reopen-test`**，不能写 `--integration-reopen`。

## 5. 历史已验证与尚未验证

以下是 2026-10-06 的隔离回归结果，不是 2026-10-27 重跑结果：

| 项目 | 历史结果 | 不能据此推断 |
| --- | --- | --- |
| Slint 单元测试 | 19 项通过 | 真实鼠标、中文 IME、DWM 效果正常 |
| Native 共用核心回归 | 53 library + 3 executable 通过；与 Slint 合计 75 | Slint 已迁移 Native 的所有前端功能 |
| Clippy | OpenGL/D3D 严格检查通过 | D3D 已完成实机性能/显示验收 |
| `--edge-test` | 三方向/组/实际原生区域/缓存更新/无关动画/置顶检查通过；428 次 GPU alpha 取样 | 其他进程真实点击、最终桌面合成无问题；取样次数不是固定断言 |
| `--menu-test` / `--self-test` | 模糊、滚动条、重命名回调、双向标签、折叠中间帧及停表检查通过 | 实际输入、菜单失焦、字体对比度等均正常 |
| 集成及第二进程重读 | 真实目录通知、托盘、自身最小化恢复、原子保存/元数据/布局通过 | 真实 Win+D、Explorer 重启、显示器热插拔通过 |
| 安装包 QA | 测试模式解包 594 文件哈希匹配，无附加卸载器 | 其他电脑安装/驱动/长期使用兼容 |
| 2026-10-07 本机更新 | 正常安装器升级并启动；2 盒布局、图标、自启动保留 | 用户已确认点击遮挡修复；会话中尚无该确认 |

## 6. 可复制的隔离自动化命令

### 6.1 构建与静态检查

需 PowerShell、MSVC C++ Build Tools、Rust 1.92+。工程锁定 Slint 1.18.1；默认发行物是 OpenGL，D3D 是单独可选构建。脚本优先使用源码根目录 `.toolchains/`，否则从 PATH/vswhere 查找；不要为测试擅自安装工具链。

```powershell
Set-Location -LiteralPath 'D:\Backup\Documents\ChatGPT\New project\desktopbox-windows11'
$ErrorActionPreference = 'Stop'
& .\native\DesktopBox.Slint\build.ps1 -Test
& .\native\DesktopBox.Native\build.ps1 -Test
& .\native\DesktopBox.Slint\build.ps1 -Check
& .\native\DesktopBox.Slint\build.ps1 -Check -Renderer d3d
```

如要测当前发行物，优先使用下文现有且哈希匹配的 Release exe。若重新构建 `build.ps1 -Release`，会替换 `target/release` 的开发产物但不会更新安装版；记录新哈希，不能继续冒称是原 0.3.6 二进制。Windows 下测试进程仍持有 exe 时不要覆盖编译。

### 6.2 回调、实际 HWND 与服务自检

下列代码只生成全新 workspace 夹具；不要把 `$taskExe` 改为无测试参数的生产启动，也不要把服务 profile 指向真实 AppData。按顺序运行，不并发跑多个 UI 自检。`--edge-test` 等三种模式禁止带 `--profile`。

```powershell
Set-Location -LiteralPath 'D:\Backup\Documents\ChatGPT\New project\desktopbox-windows11'
$ErrorActionPreference = 'Stop'
$taskRepo = (Get-Location).Path
$taskExe = Join-Path $taskRepo 'native\DesktopBox.Slint\target\release\desktopbox-slint.exe'
if ((Get-FileHash -LiteralPath $taskExe).Hash -ne
    '7B76F8151A7DE7D20740AB6772FBF5FD4104441F8733E7BEA27F43139D7CA5CE') {
    throw '不是已验收的 0.3.6 二进制；先确认本轮要测的构建和哈希。'
}
$taskQa = Join-Path $taskRepo ('release\slint-0.3.6\agent-qa-' + [guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $taskQa

function Invoke-TaskSuite([string]$taskMode, [string]$taskOutput, [string]$taskProfile = '') {
    $taskArgs = @('--' + $taskMode, '--test-output', ('"' + $taskOutput + '"'))
    if ($taskProfile) { $taskArgs += @('--profile', ('"' + $taskProfile + '"')) }
    $taskOutLog = Join-Path $taskQa ($taskMode + '.out.log')
    $taskErrLog = Join-Path $taskQa ($taskMode + '.err.log')
    $taskProcess = Start-Process -FilePath $taskExe -ArgumentList $taskArgs `
        -WorkingDirectory (Split-Path -Parent $taskExe) -WindowStyle Hidden -PassThru `
        -RedirectStandardOutput $taskOutLog -RedirectStandardError $taskErrLog
    # UI 套件通常数秒至数十秒；工具等待时每次不超过 60 秒，并留意新用户输入。
    if (!$taskProcess.WaitForExit(60000)) {
        if (!$taskProcess.HasExited) { $taskProcess.Kill() }
        throw ('自检超时，只结束本次测试进程：' + $taskMode)
    }
    Get-Content -LiteralPath $taskOutLog
    Get-Content -LiteralPath $taskErrLog
    if ($taskProcess.ExitCode -ne 0) { throw ('自检失败：' + $taskMode) }
    if ((Get-Item -LiteralPath $taskErrLog).Length -ne 0) { throw ('需审查错误日志：' + $taskMode) }
}

Invoke-TaskSuite 'edge-test' (Join-Path $taskQa 'edge')
Invoke-TaskSuite 'menu-test' (Join-Path $taskQa 'menu')
Invoke-TaskSuite 'self-test' (Join-Path $taskQa 'self')

# 首次服务测试的目录必须尚不存在，不要提前创建 services 子目录。
$taskServices = Join-Path $taskQa 'services'
$taskTestProfile = Join-Path $taskServices 'boxes.json'
Invoke-TaskSuite 'integration-test' $taskServices $taskTestProfile
# 必须复用上一项生成、带正确夹具标记的 profile，不可换成真实用户配置。
Invoke-TaskSuite 'integration-reopen-test' $taskServices $taskTestProfile
Write-Output $taskQa
```

预期 stdout 分别含 `EDGE-TEST OK`、`MENU-TEST OK`、`SELF-TEST OK`、`INTEGRATION OK`、`INTEGRATION-REOPEN OK`，并核对退出码和错误日志。服务测试需要真实用户桌面会话/托盘权限；沙箱里托盘注册失败应记录环境限制，不得改断言强行判通过。需要权限时按平台流程申请，不能把受限运行失败偷换为产品回归。

仅自检窗口的 PNG 不含单独 WUC 背景宿主；`--edge-test` GPU alpha 读回也是本程序 framebuffer，不是 DWM 最终桌面截图。

## 7. 实机测试矩阵（本次最重要）

先在隔离配置/夹具做可做项目；当前安装版会自动保存用户操作，变更真实布局前按第 4 节取得同意。记录 Windows 版本、GPU/驱动、屏幕分辨率/缩放/排列/主副屏、任务栏位置、HDR/串流是否开启。无副屏或不能操作时明确写“未测”。

| 编号/优先级 | 操作 | 预期与证据 |
| --- | --- | --- |
| M01 / P0 | 单盒左边缩入，等动画结束，在它原完整矩形范围内点击另一个进程的空白测试编辑区/滚动区；避开 8 DIP 条 | 输入、光标定位、滚轮正常；不能有看不见的遮罩。记录位置和普通展开状态对照 |
| M02 / P0 | 分别重复右边、顶边；每方向至少 10 轮缩入→悬停弹出→离开缩回 | 三方向均不挡下层；只有实际激活条能唤出；无透明区误触、闪白、残影 |
| M03 / P0 | 一个盒子已缩入，操作另一独立盒子的折叠/展开或移动过渡，再点击第一个盒子原占区域 | 第一个盒子仍保持窄条，不被无关动画解除裁切；本轮曾特意修复该路径 |
| M04 / P0 | 在普通应用覆盖桌面时悬停边缘条；移开，再把盒子拖回普通位置 | 边缘条及临时展开盒子全局置顶；离开约 700ms 后回收；拖出后不再压住其他正常应用 |
| M05 / P0 | 开吸附，测试上下组和左右组，共同缩入/展开；包含顶边垂直叠放时完全隐藏的成员 | 组间距保留；下层可点击；完全隐藏成员不留透明遮罩；拖出不遗留置顶背景 |
| M06 / P0 | 缩入状态、临时展开、完全隐藏成员时切换磨砂/玻璃/实色，模糊度 0→24→96→0 | 不留幽灵背景/遮罩；非零恢复，0 移除实时背景；实色无实时背景宿主 |
| M07 / P0 | 混合 DPI 主副屏分别测 M01～M06；跨屏往返、负坐标屏、屏幕接缝拖动 | 不在两个位置疯狂闪现，壁纸/背景采样不错位；接缝跨屏不误缩入；区域宽度按 DIP 换算 |
| M08 / P0 | 普通/折叠/边缘状态分别按一次 Win+D、再次 Win+D，再点击其他窗口 | 普通盒子应维持桌面用途，不因最小化丢失；无黑块、重复背景、闪白；真实按键结果与“自身最小化恢复”分开记 |
| M09 / P1 | 冷启动第一次折叠、展开、快速交替；另一个盒子位于下方；靠近底部放置 | 有可见过渡、下方跟随、不推出工作区；被压得过小会折叠，首次不明显卡顿 |
| M10 / P1 | 单盒拖过另一个盒子的空白区；八方向缩放、吸附/联动开关、左右吸附顶部调整 | 无跨盒残影；间距及顶对齐正确；联动与关闭联动行为可区分；整体不越界 |
| M11 / P1 | 稀疏内容、真正溢出、折叠三种状态，尤其 125%/150% 缩放 | 无溢出不显示右侧长白滚动条；有溢出可滚到最后项；四角细边无锯齿/粗细突变 |
| M12 / P1 | 标签左右切换、框选/Ctrl/Shift/Ctrl+A、批量移至另一盒子 | 180ms 左右方向过渡可见；选择状态与内容一致；“移动”仅移动索引，不移动磁盘文件 |
| M13 / P1 | 菜单、重命名盒子/标签、真实中文 IME、模糊滑条、实色、关于、失焦关闭 | 输入文字可见且可提交；菜单与盒子质感一致，无透明层拦点；滑条 0–96 并有清楚变化 |
| M14 / P1 | 只在隔离 fixture 新增/改名/删除文件，保存退出/重开；含边缘组、折叠状态 | 自动索引增减及时；手动盒子引用不被自动重新加入；布局、名称、标签、主题、模糊、开关保留 |
| M15 / P1 | 托盘隐藏/显示/设置/找回/保存退出；重开后查看任务栏 | 托盘可用、没有常规任务栏图标；普通盒子不永久置顶；无第二实例或丢失盒子 |
| M16 / P2 | 经另行授权后测登录自启动、重启/分辨率变更、热插拔、Explorer 重启、全屏及串流 | canonical 相对位置合理保留，恢复时不出屏；桌面宿主/托盘可恢复。不得用 M08 或模拟回调替代这些测试 |

建议 M01 的下层对象使用另一个进程中新建、无重要内容的编辑器窗口；同时测左键、右键和滚轮。不要只点击同线程菜单或仅用 `WindowFromPoint` 的结果判断跨进程点击已通过。最终闪烁/残影用获准的实机录屏或实际观察记录，标明窗口快照与屏幕录制的区别。

## 8. 性能与稳定性

不要把自检中的 GPU readback 当作生产空闲占用。现有采样脚本的正确位置是源码根目录下 **`native\DesktopBox.Slint\tools\measure-preview.ps1`**，不是根 `tools/`：

```powershell
# 在源码根目录运行；输出是新建的 Slint 子工程 runtime-* 忽略目录。
$taskSampleDir = 'runtime-agent-perf-' + [guid]::NewGuid().ToString('N')
& .\native\DesktopBox.Slint\tools\measure-preview.ps1 `
    -PreviewExe $taskExe -OutputDirectory $taskSampleDir
```

该脚本只测自己启动的演示进程：实色与两个展开磨砂盒子（24 模糊），暖机后约 12 秒记录 CPU 时间、Working Set、Private Bytes 和句柄。它不是当前安装进程或长时 GPU 测试，也不默认产生汇总 CSV。执行前确认 `$taskExe` 来自上文同一作用域且是目标构建。

进一步人工/性能验收至少区分：两盒实色、磨砂 24/96、边缘静止、连续弹出缩回、跨屏拖动、有无串流；记录样本时长、CPU 时间增量、归一化 CPU 百分比口径、内存、句柄以及可取得的 GPU 引擎/显存/DWM 指标。Windows 总 GPU、DWM 占用不等于本进程占用。

目前没有批准的硬性 MB/GPU 阈值，不要自造“0 占用”或拿单个瞬时截图做结论。关注：静止时计时器是否停止、是否持续占核/刷新；重复 100 轮后句柄/背景窗口是否无界增长；30 分钟以上有无泄漏/失效。长时项目需实际持续样本，不可从 12 秒外推；工具等待分段处理，给用户进度。若发生崩溃，先保全本地日志与明确操作，不立即覆盖现场重装。

## 9. 代码入口与常见误判

以下路径相对第 2 节源码根目录；行号仅是交接时定位提示，以符号搜索为准：

| 文件/符号 | 检查重点 |
| --- | --- |
| `native/DesktopBox.Slint/src/main.rs`：`Animation::moves_edge`（41）、`sync_backdrops`（620）、`apply_frames`（1003） | 只有真正动画成员恢复完整区域；内容/背景状态同步 |
| 同文件：`commit_clip_before_render`（1079）、`start_animation`、`edge_hover_at` | 内容裁切在 render notifier 提交，清理新像素；240ms 后停表，验证物理激活位置 |
| `native/DesktopBox.Slint/src/backdrop.rs`：`Backdrops::sync_inner` | 缓存 target/region/blur/topmost，禁止逐帧重建/缩放/restack；结束态裁切 |
| `native/DesktopBox.Native/src/platform/live_acrylic.rs`：`set_surface_region`（341） | 共享 WUC 背景；`SetWindowRgn` 所有权及完整区域恢复。Native 多盒稀疏区域路径不得顺手删改 |
| `native/DesktopBox.Slint/src/render_sync.rs`：`clip_region` | 动画区域与静止 8 DIP 区域；生产不读像素，只有显式边缘自检读回 |
| `native/DesktopBox.Slint/src/state.rs` | `rect`/`native_rect`/`visible_rect`、相对显示器 placement、组/吸附/联动约束 |
| `native/DesktopBox.Slint/src/persistence.rs` / `shell.rs` | 350ms 合并/原子写/独占锁、目录通知、托盘、桌面所有者和恢复事件 |
| `native/DesktopBox.Slint/ui/desktop-box.slint` / `ui/menu.slint` | `scroll-maximum`/`scrollbar-visible`、描边/圆角、真实菜单和动画 |
| `native/DesktopBox.Slint/src/edge_self_test.rs` / `menu_self_test.rs` / `integration_test.rs` | 自动化断言覆盖什么；自检模式可能刻意抑制原生失焦/悬停，不能等价实机行为 |

配置里的相对 `iconCachePath` 以配置目录解释。把 JSON 复制到另一目录却漏掉 `icons/` 会制造缺图标；优先用独立 fixture，而不是混用稳定版配置。`--config` 是只读配置，不测试持久化；`--profile` 是可写配置，首次缺失会建立桌面整理并读取真实桌面，若要避免真实文件引用则使用上述服务夹具。

已知未完整迁移：OLE 文件拖放、Shell 右键、Shell 图标提取、桌面图标显隐开关、完整管理设置、标签排序/合并/拆分、完整详情元数据和标签溢出导航。这些要记为功能缺口，不要冒称新回归，也不要宣称已与 1.14 完全一致。现有菜单“移到下一盒子”不代表已实现完整系统拖放。

## 10. 报告格式与结束条件

测试结论用“通过 / 失败 / 环境受限 / 未执行”，不默认勾选历史通过项。建议在本轮 `$taskQa` 中保存原始日志和私有媒体，另给用户简明报告：

```text
测试日期/机器/Windows/GPU/显示器缩放与排列：
代码 HEAD + 脏工作区状态：
被测 exe 的绝对路径、SHA256、渲染后端：
是否操作安装版 / 使用哪个隔离 profile：
执行项目：编号、实际步骤、预期、实际结果、重复次数、证据路径
问题：严重度、最短复现、出现频率、是否只在副屏/首次/某主题下发生
性能：模式、采样时长、指标定义、原始记录路径
未测项目及原因：
对用户配置/布局/文件产生的变化、是否按约恢复：
建议：是否可继续日用，阻断项、复测项；不自动实施修复/发布
```

最低交接验收：M01～M08 不能有未说明的失败；M01/M02 必须含跨进程真实点击证据，M07/M08 必须是实际设备/原生操作，否则保持未验收。没有副屏/控制接口时可以完成其余测试，但报告必须明说不满足完整验收，不伪造结论。

发现问题优先定位并报告。若用户之后授权修复，先保全证据、隔离修改并回归，再单独确认安装替换；不要直接运行 `release/slint-0.3.6/upgrade-local-0.3.6.ps1`（已完成的定点升级脚本，预检锁定旧版本，也不是通用回滚脚本）或 `tools/switch-desktopbox-local.ps1`（历史 Native→0.3.4 首次迁移脚本）。回退需要正常关闭、备份当下最新配置并使用旧安装包/对应 profile；2026-10-07 备份不等于今天最新用户布局。

后续上下文文件：源码根目录下 `docs/design/slint-edge-visual-fix.md`、`docs/design/slint-daily-services.md`、`docs/design/slint-edge-docking.md`、`native/DesktopBox.Slint/README.md`。以当前源码、哈希和实测为准，设计记录描述的是当时状态。
