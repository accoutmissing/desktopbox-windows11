using System;
using System.ComponentModel;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Threading;
using DesktopBox.Controls;
using DesktopBox.Services;
using DesktopBox.ViewModels;
using Microsoft.Extensions.DependencyInjection;

namespace DesktopBox.Views;

public sealed class BoxWindow : IDisposable
{
    private static readonly HashSet<BoxWindow> LiveWindows = [];
    private const int WS_CHILD = 0x40000000;
    private const int WS_VISIBLE = 0x10000000;
    private const int WS_CLIPSIBLINGS = 0x04000000;
    private const int WS_CLIPCHILDREN = 0x02000000;
    private const int WS_EX_TOOLWINDOW = 0x00000080;
    private readonly HwndSource _source;
    private readonly IntPtr _handle;
    private readonly BoxControl _content;
    private readonly SettingsViewModel _settingsVm;
    private bool _disposed;
    private bool _moveResizeScheduled;
    private int _lastPreviewX = int.MinValue;
    private int _lastPreviewY = int.MinValue;
    private int _lastPreviewWidth = int.MinValue;
    private int _lastPreviewHeight = int.MinValue;
    private int _roundedRegionWidth = int.MinValue;
    private int _roundedRegionHeight = int.MinValue;
    private int _roundedRegionDiameter = int.MinValue;
    private int _lastClientX = int.MinValue;
    private int _lastClientY = int.MinValue;
    private int _lastWindowWidth;
    private int _lastWindowHeight;
    private bool _backdropPreviewScheduled;
    private bool _backdropRefreshPending;

    public BoxWindow(BoxViewModel box, MainViewModel mainVm, IntPtr parent)
    {
        MainVm = mainVm;
        Box = box;
        var clientPosition = Native.User32.ScreenPointToClient(parent, box.X, box.Y);

        var parameters = new HwndSourceParameters(box.Header)
        {
            ParentWindow = parent,
            WindowStyle = WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
            ExtendedWindowStyle = WS_EX_TOOLWINDOW,
            PositionX = clientPosition.X,
            PositionY = clientPosition.Y,
            Width = Math.Max(1, (int)Math.Round(box.Width)),
            Height = Math.Max(1, (int)Math.Round(box.Height)),
            // WorkerW 下的子 HWND 不可靠地支持逐像素透明；用窗口 alpha + 原生圆角区域
            // 可在所有 Windows 11 桌面环境中稳定呈现半透收纳盒，且不会留下黑色直角。
            UsesPerPixelOpacity = false
        };

        _source = new HwndSource(parameters);
        _handle = _source.Handle;
        _source.Disposed += OnSourceDisposed;
        // 与面板底色一致，确保原生圆角区域边缘不会露出黑色底层像素。
        _source.CompositionTarget.BackgroundColor = System.Windows.Media.Color.FromRgb(39, 49, 61);
        _content = new BoxControl
        {
            DataContext = box
        };
        _settingsVm = App.Services.GetRequiredService<SettingsViewModel>();
        _content.SetAcrylicEnabled(_settingsVm.UseAcrylicStyle);
        PropertyChangedEventManager.AddHandler(
            _settingsVm, OnSettingsPropertyChanged, nameof(SettingsViewModel.UseAcrylicStyle));
        _content.BackdropRefreshRequested += OnBackdropRefreshRequested;
        BoxControl.GeometryAnimationCompleted += OnGeometryAnimationCompleted;
        DesktopBackdropCache.Changed += OnBackdropCacheChanged;
        _source.RootVisual = _content;
        MoveResize(Native.User32.HWND_TOP);
        ApplyRoundedRegion();
        if (_settingsVm.UseAcrylicStyle)
            _source.Dispatcher.BeginInvoke(DispatcherPriority.Loaded, new Action(() => RefreshAcrylicBackdrop()));
        box.PropertyChanged += OnBoxPropertyChanged;
        LiveWindows.Add(this);
    }

    public MainViewModel MainVm { get; }

    public BoxViewModel Box { get; }

    public IntPtr Handle => _disposed || _source.IsDisposed ? IntPtr.Zero : _handle;
    public bool IsDisposed => _disposed;
    public bool IsHandleAlive => !_disposed && !_source.IsDisposed && Native.User32.IsWindow(_handle);

    public bool NeedsDesktopRepair(IntPtr expectedParent) =>
        IsHandleAlive
        && (Native.User32.GetParent(_handle) != expectedParent
            || !Native.User32.IsWindowVisible(_handle)
            || Native.User32.IsIconic(_handle));

    public void EnsureVisibleOnDesktopHost(IntPtr parent)
    {
        if (_disposed || _source.IsDisposed || parent == IntPtr.Zero)
            return;

        if (Native.User32.GetParent(_handle) != parent)
        {
            Native.User32.SetParent(_handle, parent);
            _roundedRegionWidth = int.MinValue;
            _roundedRegionHeight = int.MinValue;
        }

        var clientPosition = Native.User32.ScreenPointToClient(parent, Box.X, Box.Y);
        var windowWidth = Math.Max(1, (int)Math.Round(Box.Width));
        var windowHeight = Math.Max(1, (int)Math.Round(Box.Height));
        if (Native.User32.IsIconic(_handle))
            Native.User32.ShowWindow(_handle, Native.User32.SW_RESTORE);
        else if (!Native.User32.IsWindowVisible(_handle))
            Native.User32.ShowWindow(_handle, Native.User32.SW_SHOWNOACTIVATE);
        Native.User32.SetWindowPos(
            _handle,
            Native.User32.HWND_TOP,
            clientPosition.X,
            clientPosition.Y,
            windowWidth,
            windowHeight,
            Native.User32.SWP_NOACTIVATE | Native.User32.SWP_SHOWWINDOW | Native.User32.SWP_NOCOPYBITS);
        _lastClientX = clientPosition.X;
        _lastClientY = clientPosition.Y;
        _lastWindowWidth = windowWidth;
        _lastWindowHeight = windowHeight;
        ApplyRoundedRegion();
    }

    public void CloseForRemoval() => Dispose();

    private void OnBoxPropertyChanged(object? sender, PropertyChangedEventArgs e)
    {
        if (_disposed || _source.IsDisposed)
            return;

        if (e.PropertyName is nameof(BoxViewModel.X) or nameof(BoxViewModel.Y) or nameof(BoxViewModel.Width) or nameof(BoxViewModel.Height))
        {
            ScheduleMoveResize();
            if (BoxControl.IsGeometryAnimationActive)
                _backdropRefreshPending = true;
            else
                ScheduleBackdropPreview();
        }
        else if (e.PropertyName == nameof(BoxViewModel.Header))
            Native.User32.SetWindowText(_handle, Box.Header);
    }

    private void ScheduleBackdropPreview()
    {
        if (_backdropPreviewScheduled || _disposed || _source.IsDisposed) return;
        _backdropPreviewScheduled = true;
        _source.Dispatcher.BeginInvoke(DispatcherPriority.Render, new Action(() =>
        {
            _backdropPreviewScheduled = false;
            if (!_disposed && !_source.IsDisposed)
                RefreshAcrylicBackdrop(animate: false);
        }));
    }

    /// <summary>同一帧内 X/Y/Width/Height 可能连续变化，只执行一次 SetWindowPos。</summary>
    private void ScheduleMoveResize()
    {
        if (_moveResizeScheduled || _disposed || _source.IsDisposed) return;
        _moveResizeScheduled = true;
        _source.Dispatcher.BeginInvoke(DispatcherPriority.Render, new Action(() =>
        {
            _moveResizeScheduled = false;
            if (!_disposed && !_source.IsDisposed)
                MoveResize(Native.User32.HWND_TOP);
        }));
    }

    private void MoveResize(IntPtr insertAfter)
    {
        if (_disposed || _source.IsDisposed)
            return;

        var scale = GetDpiScale();
        _content.UpdateChromeForDpi(scale.X, scale.Y);
        _content.Width = Math.Max(1, Box.Width / scale.X);
        _content.Height = Math.Max(1, Box.Height / scale.Y);
        var parent = Native.User32.GetParent(_handle);
        var clientPosition = Native.User32.ScreenPointToClient(parent, Box.X, Box.Y);
        var windowWidth = Math.Max(1, (int)Math.Round(Box.Width));
        var windowHeight = Math.Max(1, (int)Math.Round(Box.Height));
        var moved = _lastClientX != int.MinValue
                    && (_lastClientX != clientPosition.X || _lastClientY != clientPosition.Y);
        Native.User32.SetWindowPos(
            _handle,
            insertAfter,
            clientPosition.X,
            clientPosition.Y,
            windowWidth,
            windowHeight,
            Native.User32.SWP_NOACTIVATE | Native.User32.SWP_SHOWWINDOW | Native.User32.SWP_NOCOPYBITS);

        if (moved)
        {
            var immediate = !BoxControl.IsGeometryAnimationActive;
            Native.User32.RedrawDesktopRegion(
                parent, _lastClientX, _lastClientY, _lastWindowWidth, _lastWindowHeight, immediate);
            if (immediate)
                RepaintIntersectingSiblings(parent, _lastClientX, _lastClientY, _lastWindowWidth, _lastWindowHeight);
        }

        _lastClientX = clientPosition.X;
        _lastClientY = clientPosition.Y;
        _lastWindowWidth = windowWidth;
        _lastWindowHeight = windowHeight;
        ApplyRoundedRegion();
    }

    private void RepaintIntersectingSiblings(IntPtr parent, int oldX, int oldY, int oldWidth, int oldHeight)
    {
        var oldBounds = new Rect(oldX, oldY, oldWidth, oldHeight);
        foreach (var sibling in LiveWindows.ToArray())
        {
            if (ReferenceEquals(sibling, this) || !sibling.IsHandleAlive)
                continue;
            if (Native.User32.GetParent(sibling._handle) != parent)
                continue;

            var position = Native.User32.ScreenPointToClient(parent, sibling.Box.X, sibling.Box.Y);
            var siblingBounds = new Rect(position.X, position.Y, sibling.Box.Width, sibling.Box.Height);
            if (!oldBounds.IntersectsWith(siblingBounds))
                continue;

            Native.User32.RedrawWindow(
                sibling._handle, IntPtr.Zero, IntPtr.Zero,
                Native.User32.RDW_INVALIDATE | Native.User32.RDW_FRAME | Native.User32.RDW_UPDATENOW);
        }
    }

    private void OnGeometryAnimationCompleted(object? sender, EventArgs e)
    {
        if (!_backdropRefreshPending || _disposed || _source.IsDisposed)
            return;
        _backdropRefreshPending = false;
        _source.Dispatcher.BeginInvoke(DispatcherPriority.Render, new Action(() =>
        {
            if (!_disposed && !_source.IsDisposed)
                RefreshAcrylicBackdrop(animate: false);
        }));
    }

    private void OnBackdropRefreshRequested(object? sender, EventArgs e)
    {
        // 拖动、缩放和展开/收缩结束时，窗口几何已经发生变化。
        // 直接替换裁图，避免旧、新尺寸图像交叉淡入时出现一帧拉伸或闪白。
        RefreshAcrylicBackdrop(animate: false);
        // 等本帧最后一次合并移动完成后再刷新所有兄弟窗口，清除被移动盒子覆盖过的区域。
        _source.Dispatcher.BeginInvoke(DispatcherPriority.ContextIdle, new Action(() =>
        {
            if (_disposed || _source.IsDisposed) return;
            Native.User32.RedrawDesktopTree();
            try { Native.DwmApi.DwmFlush(); } catch { }
        }));
    }

    private void OnBackdropCacheChanged(object? sender, EventArgs e)
    {
        if (_disposed || _source.IsDisposed || !_settingsVm.UseAcrylicStyle) return;
        _source.Dispatcher.BeginInvoke(DispatcherPriority.Background,
            new Action(() => RefreshAcrylicBackdrop(animate: true)));
    }

    /// <summary>
    /// 从启动时的桌面缓存裁切盒子背景并交叉淡入。
    /// 不再隐藏/显示窗口，因此拖动或缩放结束后不会闪烁。
    /// </summary>
    private void RefreshAcrylicBackdrop(bool animate = true)
    {
        if (_disposed || _source.IsDisposed || _handle == IntPtr.Zero || !_settingsVm.UseAcrylicStyle)
            return;

        // 缓存已在整张虚拟桌面上预先模糊，无需再给每个窗口扩边。
        // 直接按物理窗口矩形裁切，可避免固定 WPF 逻辑像素边距在不同 DPI 副屏上被二次缩放而错位。
        var width = Math.Max(1, (int)Math.Round(Box.Width));
        var height = Math.Max(1, (int)Math.Round(Box.Height));
        var x = (int)Math.Round(Box.X);
        var y = (int)Math.Round(Box.Y);

        // 1/4 分辨率缓存中，少于 4 个屏幕像素的移动仍落在同一裁切像素上。
        if (!animate && Math.Abs(x - _lastPreviewX) < 4 && Math.Abs(y - _lastPreviewY) < 4 &&
            Math.Abs(width - _lastPreviewWidth) < 4 && Math.Abs(height - _lastPreviewHeight) < 4)
            return;

        _lastPreviewX = x;
        _lastPreviewY = y;
        _lastPreviewWidth = width;
        _lastPreviewHeight = height;

        try
        {
            var source = DesktopBackdropCache.GetRegion(x, y, width, height);
            if (source is not null)
                _content.SetAcrylicBackdrop(source, animate);
        }
        catch (Exception ex)
        {
            App.LogError(ex, "BoxWindow.RefreshAcrylicBackdrop");
        }
        finally { ApplyRoundedRegion(); }
    }

    private void OnSettingsPropertyChanged(object? sender, PropertyChangedEventArgs e)
    {
        if (_disposed || _source.IsDisposed || e.PropertyName != nameof(SettingsViewModel.UseAcrylicStyle))
            return;

        _content.SetAcrylicEnabled(_settingsVm.UseAcrylicStyle);
        if (_settingsVm.UseAcrylicStyle)
        {
            DesktopBackdropCache.Initialize();
            _lastPreviewX = int.MinValue;
            _lastPreviewY = int.MinValue;
            _lastPreviewWidth = int.MinValue;
            _lastPreviewHeight = int.MinValue;
            RefreshAcrylicBackdrop(animate: false);
        }
        else
        {
            DesktopBackdropCache.Release();
        }
    }

    /// <summary>裁剪真实 HWND，而非只裁剪 WPF Border，消除圆角外的黑色窗口像素。</summary>
    private void ApplyRoundedRegion()
    {
        var width = Math.Max(1, (int)Math.Round(Box.Width));
        var height = Math.Max(1, (int)Math.Round(Box.Height));
        var scale = GetDpiScale();
        var diameter = Math.Max(2, (int)Math.Round(28 * Math.Min(scale.X, scale.Y)));
        if (width == _roundedRegionWidth && height == _roundedRegionHeight && diameter == _roundedRegionDiameter)
            return;

        // 卡片现在占满 HWND，Region 只裁背景。白色描边在 WPF 内部另行内缩 1px，
        // 因此不会再被 GDI Region 的 right/bottom 排他边界切掉。
        var region = Native.Gdi32.CreateRoundRectRgn(0, 0, width, height, diameter, diameter);
        if (region == IntPtr.Zero)
            return;

        // 成功时 Windows 接管 region 的释放责任；失败时需由我们释放。
        if (Native.User32.SetWindowRgn(_handle, region, true) == 0)
            Native.Gdi32.DeleteObject(region);
        else
        {
            _roundedRegionWidth = width;
            _roundedRegionHeight = height;
            _roundedRegionDiameter = diameter;
        }
    }

    private (double X, double Y) GetDpiScale()
    {
        var transform = _source.CompositionTarget?.TransformToDevice ?? System.Windows.Media.Matrix.Identity;
        var x = transform.M11 == 0 ? 1 : transform.M11;
        var y = transform.M22 == 0 ? 1 : transform.M22;
        return (x, y);
    }

    public void Dispose()
    {
        if (_disposed)
            return;

        MarkDisposed();
        _content.BackdropRefreshRequested -= OnBackdropRefreshRequested;
        BoxControl.GeometryAnimationCompleted -= OnGeometryAnimationCompleted;
        DesktopBackdropCache.Changed -= OnBackdropCacheChanged;
        PropertyChangedEventManager.RemoveHandler(
            _settingsVm, OnSettingsPropertyChanged, nameof(SettingsViewModel.UseAcrylicStyle));
        LiveWindows.Remove(this);
        _source.Disposed -= OnSourceDisposed;
        _source.RootVisual = null;
        _source.Dispose();
    }

    private void OnSourceDisposed(object? sender, EventArgs e) => MarkDisposed();

    private void MarkDisposed()
    {
        if (_disposed)
            return;

        _disposed = true;
        Box.PropertyChanged -= OnBoxPropertyChanged;
    }
}
