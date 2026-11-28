# Slint 0.3.4 日常服务候选

2026-10-03。用户要求先补齐配置、托盘、Win+D 桌面行为和自动索引，随后明确要求直接切换。现已从 Native 0.2.13 切换到 Slint 0.3.4 本地实测；安装、配置缓存迁移和登录启动项更新完成，旧版及配置保留备份。此阶段未重新提交或发布 GitHub。

## 实现边界

独立可写 profile 默认位于 `%LOCALAPPDATA%/DesktopBoxSlint/boxes.json`。`--config` 保持只读；`--seed-config` 必须配合显式的新 `--profile`，拒绝覆盖已有目标。导入的相对 PNG 图标缓存路径转为源目录的绝对引用；部署时需另外保留/复制缓存，不能据此认为配置已经可脱离旧缓存目录。

350ms 单次合并任务避免拖动/动画中逐帧写盘；一个 512KiB 栈写入线程阻塞等待工作。保存递归合并未知字段，跨盒条目保留附加字段并更新 boxId；写入前检测外部变化，备份失败拒绝替换，create_new 临时文件 + sync + MoveFileExW 替换。profile 的独占 sidecar 文件锁防止两个本程序实例同时写入；不是对任意第三方写入程序的完全事务锁。

布局使用物理尺寸和显示器设备名/工作区相对比例。临时缺屏或分辨率降低只投影呈现，不覆盖 canonical 位置；折叠高度和边缘隐藏坐标不误写为永久位置。标签通过 ID 恢复，边缘组记录方向/组 ID，重启恢复隐藏状态。WM_QUERYENDSESSION 同步提交稳定动画目标并等待保存；会话真正结束时不弹阻塞式失败对话框。

托盘共享 Native 图标资源，支持显示、隐藏、设置、找回、退出。隐藏消息窗口接收 TaskbarCreated/显示变化和索引消息。Explorer 暂未就绪时 bounded 重试，不因一次托盘失败退出；通知区重建时重新注册。

GPU 窗口保持顶层工具窗口，真实 SHELLDLL_DefView 容器只作为 owner，不做跨进程 SetParent/WS_CHILD。前台变化和仅本进程的最小化通知合并触发层级恢复；普通盒子在应用之下，缩入边缘才置顶。此路径避免复用早期导致黑屏的 GPU 子窗口方案，但**仍须真实 Win+D/Explorer 重启验收**，不能仅以 owner 属性和自身最小化测试代替。

复用 Native 的目录变化通知线程，初始扫描一次，变化突发按已有 250ms/最长 1000ms 合并。只更新桌面整理盒子的引用；手动盒子不被清空，移入其中的路径不再重复加入整理盒子，不可访问的根不当作空目录。没有定时全桌面扫描、屏幕截图或空闲刷新循环。

## 已完成验证

- Slint 18 个单元测试、Native 53 个 library + 3 个 executable 回归通过；OpenGL、D3D 严格 Clippy 通过（D3D 非默认发行物）。
- 隔离目录的真实新增、改名、删除通知更新通过；真实托盘注册、顶层工具窗口/桌面 owner、自己的隐藏/显示/设置/最小化恢复通过。
- 实际折叠中途同步保存、配置原子写入/备份、未知字段、视图/主题/72 模糊/开关/标签及几何重读通过；第二独立进程恢复通过。
- 配置独占锁、外部修改防覆盖、备份失败、已有临时文件保护、不同分辨率/缺屏和多次折叠重启不漂移、三个边缘组恢复通过。
- 最终回调、菜单/Composition 0/24/48/72/96、双向标签和折叠展开检查通过；边缘套件对本程序实际 GPU 窗口帧缓冲 228 次 alpha 检查通过。
- 从 Native 的隔离备份导入保持两盒 ID 与 canonical placement，源文件 SHA256 不变；再次导入已有目标返回失败且目标 SHA256 不变。
- 安装包 `/PACKAGETEST=1` 在新目录解包，594 个文件逐一 SHA256 匹配，无卸载器/快捷方式/启动项登记；解包后的实际程序也通过隔离服务自检。

日志和生成文件只在忽略的 `release/slint-0.3.4/`；不上传用户配置/缓存或测试记录。以上不是桌面 DWM 截图、真实鼠标/IME 或完整长期回归。

## 最终候选与短样本

应用：`native/DesktopBox.Slint/runtime-daily/DesktopBox-Slint-Preview.exe`，10,231,296 字节，SHA256 `C24ED30E6443C6AB2C8F06BB1F0A725AE782F580544D43FFE649D6D6C053863F`。

本地安装包：`release/slint-0.3.4/DesktopBox-Slint-Preview-0.3.4-Setup-x64.exe`，6,177,782 字节，SHA256 `2D13DDFEE90DD3305953B3FBA120D04D476A8AFDBE68AA78959C38DF0DFC4EC6`。已本地安装，未发布 GitHub。

隔离集成测试两个展开盒子、72 模糊、托盘和阻塞等待的目录/配置线程，预热约 7 秒后取本进程 12.087 秒样本：工作集 108.27 MiB，私有内存 188.45 MiB，CPU 时间增量 0 秒（计数精度内），句柄 787→787。仅单机短样本，不能称长期零 CPU、最低内存或无泄漏；未测 DWM/驱动 GPU 和串流，不直接比较不同配置的历史样本。

切换前只读核对，原 Native 0.2.13 程序与自启动快捷方式 SHA256 与备份一致；切换时停止该确切程序的进程，未删除旧版安装。

## 本地实测切换

用户明确要求直接切换后，运行 `tools/switch-desktopbox-local.ps1`：校验安装包/应用哈希、备份旧版、复制去重的缓存、导入两个盒子并检查 ID/canonical placement、启动新版、替换确切的登录启动快捷方式。原安装完整保留；旧启动快捷方式移至忽略的 `release/slint-0.3.4/switch-20261003-*` 备份目录，不再在登录时启动。新版使用独立 `%LOCALAPPDATA%/DesktopBoxSlint/boxes.json`，旧配置未就地覆盖。

四个旧系统图标缓存失效；通过 Windows Shell PIDL/系统图标列表重新提取透明 PNG，并在停止新版、备份当前 profile 后原子更新引用，随后重新启动。`tools/repair-profile-shell-icons.ps1` 使用 Windows PowerShell 5.1；没有对系统图标设置或用户文件做修改。

真实 Win+D（不消失、不黑屏、点击其他应用也正常）、副屏/DPI、Explorer 重启及长期资源占用仍待用户实测；直接切换不等于这些项目已通过验收。完整 OLE/Shell 菜单、桌面图标开关、按需图标提取和管理等仍不具备完整 1.14 功能，不称全量稳定版替代。

依据：[Microsoft Window Features](https://learn.microsoft.com/en-us/windows/win32/winmsg/window-features)、[SetWinEventHook](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwineventhook)、[通知区](https://learn.microsoft.com/en-us/windows/win32/shell/notification-area)、[Rust share_mode](https://doc.rust-lang.org/std/os/windows/fs/trait.OpenOptionsExt.html)。
