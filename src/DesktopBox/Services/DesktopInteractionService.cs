using System.Runtime.InteropServices;
using System.Text;
using System.Windows;
using System.Windows.Threading;

namespace DesktopBox.Services;

/// <summary>
/// 轻量镜像 Explorer 桌面框选矩形。只观察鼠标坐标并绘制矢量覆盖层，
/// 不截图、不读取桌面像素，因此不会产生递归残影或与串流争抢捕获管线。
/// </summary>
public sealed class DesktopInteractionService : IDesktopInteractionService, IDisposable
{
    private const int WhMouseLl = 14;
    private const int WmMouseMove = 0x0200;
    private const int WmLButtonDown = 0x0201;
    private const int WmLButtonUp = 0x0202;
    private const int MinimumDragDistance = 4;

    private readonly object _gate = new();
    private readonly MouseHookProc _hookProc;
    private IntPtr _hook;
    private int _attachments;
    private bool _enabled;
    private bool _candidate;
    private bool _active;
    private NativePoint _origin;
    private Rect _latestBounds;
    private bool _latestActive;
    private int _renderPending;
    private bool _disposed;

    public DesktopInteractionService()
    {
        _hookProc = HookCallback;
    }

    public event EventHandler<DesktopMarqueeChangedEventArgs>? DesktopMarqueeChanged;

    public void Attach(bool enabled)
    {
        lock (_gate)
        {
            if (_disposed) return;
            _attachments++;
            SetEnabledCore(enabled);
        }
    }

    public void Detach()
    {
        lock (_gate)
        {
            if (_attachments > 0) _attachments--;
            if (_attachments == 0)
            {
                StopTrackingCore();
                UninstallHookCore();
            }
        }
    }

    public void SetEnabled(bool enabled)
    {
        lock (_gate)
        {
            if (_disposed) return;
            SetEnabledCore(enabled);
        }
    }

    private void SetEnabledCore(bool enabled)
    {
        _enabled = enabled;
        if (_enabled && _attachments > 0)
            InstallHookCore();
        else
        {
            StopTrackingCore();
            UninstallHookCore();
        }
    }

    private void InstallHookCore()
    {
        if (_hook != IntPtr.Zero) return;
        var module = GetModuleHandle(null);
        _hook = SetWindowsHookEx(WhMouseLl, _hookProc, module, 0);
        if (_hook == IntPtr.Zero)
            App.LogError(new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error()),
                "DesktopInteraction.InstallMouseHook");
    }

    private void UninstallHookCore()
    {
        if (_hook == IntPtr.Zero) return;
        try { UnhookWindowsHookEx(_hook); }
        finally { _hook = IntPtr.Zero; }
    }

    private IntPtr HookCallback(int nCode, IntPtr wParam, IntPtr lParam)
    {
        if (nCode >= 0 && _enabled && !_disposed)
        {
            var message = unchecked((int)wParam.ToInt64());
            var data = Marshal.PtrToStructure<MsllHookStruct>(lParam);
            switch (message)
            {
                case WmLButtonDown:
                    _origin = data.Point;
                    _candidate = IsDesktopTarget(data.Point);
                    _active = false;
                    break;

                case WmMouseMove when _candidate:
                    var dx = Math.Abs(data.Point.X - _origin.X);
                    var dy = Math.Abs(data.Point.Y - _origin.Y);
                    if (!_active && dx < MinimumDragDistance && dy < MinimumDragDistance)
                        break;

                    _active = true;
                    PublishOnRenderFrame(true, Normalize(_origin, data.Point));
                    break;

                case WmLButtonUp when _candidate:
                    StopTrackingCore();
                    break;
            }
        }

        return CallNextHookEx(_hook, nCode, wParam, lParam);
    }

    private void StopTrackingCore()
    {
        var wasTracking = _candidate || _active;
        _candidate = false;
        _active = false;
        if (wasTracking)
            PublishOnRenderFrame(false, Rect.Empty);
    }

    private void PublishOnRenderFrame(bool active, Rect bounds)
    {
        _latestActive = active;
        _latestBounds = bounds;
        if (Interlocked.Exchange(ref _renderPending, 1) != 0)
            return;

        var dispatcher = Application.Current?.Dispatcher;
        if (dispatcher is null || dispatcher.HasShutdownStarted || dispatcher.HasShutdownFinished)
        {
            Interlocked.Exchange(ref _renderPending, 0);
            return;
        }

        dispatcher.BeginInvoke(DispatcherPriority.Render, new Action(() =>
        {
            Interlocked.Exchange(ref _renderPending, 0);
            if (!_disposed)
                DesktopMarqueeChanged?.Invoke(this,
                    new DesktopMarqueeChangedEventArgs(_latestActive, _latestBounds));
        }));
    }

    private static Rect Normalize(NativePoint first, NativePoint second) => new(
        Math.Min(first.X, second.X),
        Math.Min(first.Y, second.Y),
        Math.Abs(second.X - first.X),
        Math.Abs(second.Y - first.Y));

    private static bool IsDesktopTarget(NativePoint point)
    {
        var hwnd = WindowFromPoint(point);
        if (hwnd == IntPtr.Zero) return false;

        GetWindowThreadProcessId(hwnd, out var processId);
        if (processId == (uint)Environment.ProcessId)
            return false;

        for (var depth = 0; hwnd != IntPtr.Zero && depth < 6; depth++)
        {
            var className = new StringBuilder(64);
            if (GetClassName(hwnd, className, className.Capacity) > 0
                && className.ToString() is "SysListView32" or "SHELLDLL_DefView" or "WorkerW" or "Progman")
                return true;
            hwnd = GetParent(hwnd);
        }

        return false;
    }

    public void Dispose()
    {
        lock (_gate)
        {
            if (_disposed) return;
            _disposed = true;
            _attachments = 0;
            StopTrackingCore();
            UninstallHookCore();
        }
        GC.SuppressFinalize(this);
    }

    private delegate IntPtr MouseHookProc(int nCode, IntPtr wParam, IntPtr lParam);

    [StructLayout(LayoutKind.Sequential)]
    private struct NativePoint
    {
        public int X;
        public int Y;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct MsllHookStruct
    {
        public NativePoint Point;
        public uint MouseData;
        public uint Flags;
        public uint Time;
        public UIntPtr ExtraInfo;
    }

    [DllImport("user32.dll", SetLastError = true)]
    private static extern IntPtr SetWindowsHookEx(int idHook, MouseHookProc callback, IntPtr module, uint threadId);

    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool UnhookWindowsHookEx(IntPtr hook);

    [DllImport("user32.dll")]
    private static extern IntPtr CallNextHookEx(IntPtr hook, int nCode, IntPtr wParam, IntPtr lParam);

    [DllImport("user32.dll")]
    private static extern IntPtr WindowFromPoint(NativePoint point);

    [DllImport("user32.dll")]
    private static extern IntPtr GetParent(IntPtr hwnd);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetClassName(IntPtr hwnd, StringBuilder className, int maxCount);

    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint processId);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    private static extern IntPtr GetModuleHandle(string? moduleName);
}
