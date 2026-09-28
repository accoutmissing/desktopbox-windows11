using System.Windows;

namespace DesktopBox.Services;

public sealed class DesktopMarqueeChangedEventArgs(bool isActive, Rect screenBounds) : EventArgs
{
    public bool IsActive { get; } = isActive;
    /// <summary>Windows 物理屏幕坐标。</summary>
    public Rect ScreenBounds { get; } = screenBounds;
}

public interface IDesktopInteractionService
{
    event EventHandler<DesktopMarqueeChangedEventArgs>? DesktopMarqueeChanged;

    /// <summary>注册一个盒子使用者；首个使用者启用全局跟踪。</summary>
    void Attach(bool enabled);
    void Detach();
    void SetEnabled(bool enabled);
}
