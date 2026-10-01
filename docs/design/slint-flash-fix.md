# Slint 边缘展开亮闪与残影 · 0.3.3

## 证据与推断

用户录屏 `20261001-1347-37.9237696.mp4`：668×964、30fps、187 帧、6.272 秒。只读取这一个用户附件，临时分析帧不上传、也不进入源码仓库。

实际打开检查了逐帧对照 `native/DesktopBox.Slint/runtime-flash/contact-0.png`、`contact-1.png`、`contact-2.png`。约 1.0、2.8、4.7 秒三次边缘展开过程中出现重复的细边框、顶部按钮和文件图标，稳定展开后恢复。录屏中没有发现覆盖全屏的纯白矩形；亮闪伴随旧 UI 残留，不能只归因于主题色。

代码中，0.3.2 同时逐帧平移 Slint 画布并更新 `SetWindowRgn(..., true)`，没有与 GPU 绘制阶段协调。动态原生区域改变了 WGL 默认帧缓冲可写像素范围，GDI 还可能复制保留旧像素。这是依据录屏和代码提出的主要故障路径，不是对驱动/DWM 内部行为的直接跟踪结果。

依据：[Microsoft Pixel Ownership Test](https://learn.microsoft.com/en-us/windows/win32/opengl/pixel-ownership-test)、[Khronos 默认帧缓冲的像素归属及清理限制](https://wikis.khronos.org/opengl/Per-Sample_Processing/Pixel_ownership_test)、[SetWindowRgn 的重绘与窗口消息](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowrgn)。Slint 1.18.1 本地源码显示 `BeforeRendering` 在原先 clear 后、内容绘制前，`AfterRendering` 在 swap/present 前；因此新区域需再清理一次，不能把 AfterRendering 当作已呈现。

## 修改

- 240ms 边缘动画期间内容 HWND 保持完整可绘制矩形，由 Slint 透明画布平移实现视觉变化，不在每个时钟 tick 改区域。结束后恢复 8 DIP 原生激活条。
- 区域变化先保存最新待提交值，再在该窗口 `BeforeRendering` 通知中提交。使用 `bRedraw=false`，立即由 GPU 绘制，不插入独立 GDI 擦底。
- 原生区域扩大/复位后清理 RGBA，包括 alpha。保存并恢复清理色、颜色写入掩码与 scissor 状态；不更换现有透明主题或降低透明度。
- 原生移动使用 `SWP_NOCOPYBITS`，不让 GDI 复制旧内容来跟随新画布。
- Slint 的独立背景宿主先安装几何与层级再首次显示，避免暴露空视觉树。共享 Native 的默认 `windows-platform` 显示路径保持原行为。
- 没有常驻截图、鼠标轮询、GPU 等待或新的空闲动画任务。临时完整 HWND 的输入范围会在动画的 240ms 内覆盖原屏内矩形；静止时恢复边缘条输入范围。

## 验证

- 12 项 Slint 单元测试和 56 项 Native 默认回归通过；OpenGL 与 D3D 严格 Clippy 通过。发行物仍仅 OpenGL，D3D 本轮只做编译检查。
- 最终边缘自检：三方向、单盒及组、悬停/收回、所属菜单保护、置顶/取消置顶、隐藏成员恢复和停止计时器通过。检查中间帧没有原生裁切，每次过渡最多一个区域提交；结束后实际 HWND 区域等于 8 DIP 激活条。
- 自检在 `AfterRendering` 中读回**本程序自己的实际 OpenGL 窗口帧缓冲**，排除离屏 FBO，校验画布之外的透明区域。229 次检查未发现 alpha 残留。读回仅在显式 `--edge-test` 启用，正常软件运行不会执行。读回保存/恢复 pixel packing，并检查 GL 错误，不能把失败读取的零缓冲当作通过。
- 菜单自检通过模糊 0 清理、24/48/72/96 效果属性、非零宿主复用、重命名、滚动、关于/重开/清理；原交互自检通过左右标签过渡和折叠展开，过渡中间进度约 0.551 / 0.557，折叠中间高度 161 物理像素。

这些是回调、实际 HWND/GPU 缓冲与渲染检查，不是修复后的桌面录屏验收。实际鼠标、DWM 最终合成、混合 DPI、副屏、全屏应用与串流仍需设备回归；请用户重复原录屏中的悬停展开操作确认。

## 产物

`native/DesktopBox.Slint/runtime-flash/DesktopBox-Slint-Preview.exe`，0.3.3，10,073,600 字节。

SHA256：`F7676144D8BDEA0E732746C85586A77E1A7ECD7314EACBE06D25E57F07C816A5`。

0.3.2 原预览保留，没有替换安装版、启动项或用户配置，没有上传源码/视频或生成安装包。

## 空闲短样本

最终 SHA 对应 OpenGL 发行物、当前 96 DPI、两个展开演示盒子（自身渲染为 440×350）；实色预热 3 秒，模糊预热 8 秒（菜单回调结束后恢复原尺寸、24 模糊并关闭菜单）。各约 12 秒，仅读取本进程计数，不包含显式边缘 GPU 读回测试。

| 状态 | 工作集 | 私有内存 | CPU 时间增量 | 句柄开始→结束 |
| --- | --- | --- | --- | --- |
| 实色 | 93.12 MiB | 161.23 MiB | 0.015625 秒 | 643→643 |
| 模糊 24 | 124.09 MiB | 211.36 MiB | 0 秒（计数精度内） | 934→934 |

没有新增常驻刷新；采样存在初始化/缓存/显示设置波动，不能据此称长期零 CPU、最低内存或没有泄漏，亦未测量 DWM/驱动的 GPU、功耗和串流。不同 DPI 的历史样本不直接比较。
