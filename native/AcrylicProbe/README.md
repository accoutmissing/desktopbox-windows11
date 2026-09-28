# DesktopBox Acrylic Probe

这是与稳定版完全隔离的实时亚克力技术探针，不读取或写入 DesktopBox 配置。

## 操作

- 左键拖动整个卡片。
- 右键依次切换：HostBackdrop → Backdrop → 实色。
- 中键关闭。
- 也可使用参数 `--host`、`--backdrop` 或 `--solid` 指定启动模式。

左上角状态点颜色：

- 青色：HostBackdrop + GPU Gaussian Blur
- 绿色：Backdrop + GPU Gaussian Blur
- 橙色：实色降级

## 观察重点

1. 在桌面空白处框选，蓝色框是否能实时透过卡片。
2. 拖动卡片时背景是否连贯，有无黑帧、残影、自身递归或双位置闪现。
3. 放到副屏后背景位置是否正确。
4. OBS/串流中卡片是否可见、背景是否稳定。

该探针只验证合成路径，不代表正式版 UI。
