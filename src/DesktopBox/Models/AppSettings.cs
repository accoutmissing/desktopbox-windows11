namespace DesktopBox.Models;

public class AppSettings
{
    public bool AutoStart { get; set; }
    public bool FollowSystemTheme { get; set; } = true;
    public string Theme { get; set; } = "Dark";
    /// <summary>界面语言:"auto"(跟随系统)/ "zh-CN" / "en-US"。默认跟随系统。</summary>
    public string Language { get; set; } = "auto";
    /// <summary>全局视图模式(所有盒子/标签共享)。默认大图标。</summary>
    public ViewMode GlobalViewMode { get; set; } = ViewMode.Large;
    /// <summary>盒子靠近时按固定间距自动吸附并对齐。默认开启。</summary>
    public bool EnableBoxSnap { get; set; } = true;
    /// <summary>盒子使用半透磨砂亚克力背景；关闭时使用不透明实色背景。</summary>
    public bool UseAcrylicStyle { get; set; } = true;
    /// <summary>在亚克力背后实时镜像桌面框选等轻量交互，不进行屏幕捕获。</summary>
    public bool EnableLiveAcrylicInteraction { get; set; } = true;
    /// <summary>已吸附盒子在相邻边缩放时自动平移并保持间距/对齐。</summary>
    public bool EnableResizeFollow { get; set; } = true;
}
