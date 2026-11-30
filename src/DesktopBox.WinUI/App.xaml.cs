using DesktopBox.WinUI.Interop;
using DesktopBox.WinUI.Models;
using DesktopBox.WinUI.Views;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using WinRT.Interop;

namespace DesktopBox.WinUI;

public partial class App : Application
{
    public static App CurrentApp => (App)Current;

    public AppConfig Config { get; private set; } = new();
    public string ConfigPath { get; }
    public bool PeekActive { get; private set; }
    public bool BoxesVisible { get; private set; } = true;

    private readonly List<BoxWindow> _windows = new();
    private readonly List<FileSystemWatcher> _desktopWatchers = new();
    private Win32TrayIcon? _trayIcon;
    private IDisposable? _desktopHook;
    private DispatcherQueue? _uiQueue;
    private CancellationTokenSource? _desktopDebounce;
    private CancellationTokenSource? _saveDebounce;
    private Mutex? _singleInstanceMutex;

    public App()
    {
        InitializeComponent();
        var dir = Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
            "DesktopBoxWinUI");
        ConfigPath = Path.Combine(dir, "boxes.json");

        UnhandledException += (_, e) => LogError("Xaml.UnhandledException", e.Exception);
        AppDomain.CurrentDomain.UnhandledException += (_, e) =>
        {
            if (e.ExceptionObject is Exception ex)
                LogError("Domain.UnhandledException", ex);
        };
    }

    public static void LogError(string context, Exception ex)
    {
        try
        {
            var dir = Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                "DesktopBoxWinUI");
            Directory.CreateDirectory(dir);
            var logPath = Path.Combine(dir, "crash.log");
            var line = $"[{DateTimeOffset.Now:yyyy-MM-dd HH:mm:ss.fff zzz}] [{context}] {ex}{Environment.NewLine}";
            File.AppendAllText(logPath, line);
        }
        catch
        {
            // Never throw from crash logger.
        }
    }

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        try
        {
            _singleInstanceMutex = new Mutex(true, @"Local\DesktopBox.WinUI.SingleInstance", out bool createdNew);
            if (!createdNew)
            {
                _singleInstanceMutex.Dispose();
                _singleInstanceMutex = null;
                Exit();
                return;
            }

            _uiQueue = DispatcherQueue.GetForCurrentThread();
            LoadOrCreateConfig();
            foreach (var box in Config.Boxes)
            {
                SpawnBoxWindow(box);
            }
            _trayIcon = new Win32TrayIcon(
                onShowAll: ShowAllBoxes,
                onHideAll: HideAllBoxes,
                onToggleIcons: Win32DesktopHost.ToggleDesktopIcons,
                onTogglePeek: () => TogglePeek(),
                onTidyDesktop: TidyDesktop,
                onNewBox: AddNewBox,
                onExit: ExitApplication);
            _desktopHook = Win32DesktopHost.InstallDesktopRecoveryHook(RecoverDesktopOrder);
            StartDesktopWatchers();
        }
        catch (Exception ex)
        {
            LogError("OnLaunched", ex);
            throw;
        }
    }

    private void LoadOrCreateConfig()
    {
        if (File.Exists(ConfigPath))
        {
            try
            {
                Config = CoreBridge.LoadConfig(ConfigPath);
                if (Config.Boxes.Count > 0) return;
            }
            catch
            {
                // Fall through to clean initial organize box on first run.
            }
        }

        var organize = CoreBridge.NewBox("桌面整理");
        organize.Key = "box.organize";
        organize.Width = 440;
        organize.Height = 360;
        organize.ExpandedHeight = 360;
        var res = CoreBridge.ReconcileDesktop(organize, GetDesktopRoots(), Config.Settings.OrganizeRules);
        Config.Boxes.Add(res.Config);
        SaveConfig();
    }

    public static IReadOnlyList<string> GetDesktopRoots()
    {
        var roots = new List<string>();
        var userDesktop = Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory);
        var commonDesktop = Environment.GetFolderPath(Environment.SpecialFolder.CommonDesktopDirectory);
        if (Directory.Exists(userDesktop)) roots.Add(userDesktop);
        if (Directory.Exists(commonDesktop) && !roots.Contains(commonDesktop, StringComparer.OrdinalIgnoreCase))
            roots.Add(commonDesktop);
        return roots;
    }

    public BoxWindow SpawnBoxWindow(BoxConfig box)
    {
        var win = new BoxWindow(box);
        _windows.Add(win);
        win.Activate();
        return win;
    }

    public void AddNewBox()
    {
        bool en = Config.Settings.Language.StartsWith("en", StringComparison.OrdinalIgnoreCase);
        var box = CoreBridge.NewBox(en ? "New Box" : "新建盒子");
        box.X = 100 + (_windows.Count % 6) * 32;
        box.Y = 100 + (_windows.Count % 6) * 32;
        Config.Boxes.Add(box);
        SpawnBoxWindow(box);
        SaveConfig();
    }

    public void AddSystemIconsBox()
    {
        bool en = Config.Settings.Language.StartsWith("en", StringComparison.OrdinalIgnoreCase);
        var box = CoreBridge.NewSystemIconsBox(en);
        box.X = 140 + (_windows.Count % 6) * 32;
        box.Y = 140 + (_windows.Count % 6) * 32;
        Config.Boxes.Add(box);
        SpawnBoxWindow(box);
        SaveConfig();
    }

    public void AddFolderPortalBox(string dirPath)
    {
        var items = CoreBridge.ScanDirectory(dirPath);
        var name = Path.GetFileName(dirPath.TrimEnd('\\', '/'));
        if (string.IsNullOrWhiteSpace(name)) name = dirPath;
        var box = CoreBridge.NewBox(name);
        box.Key = $"portal:{dirPath}";
        box.Width = 420;
        box.Height = 340;
        box.ExpandedHeight = 340;
        box.Items = items;
        Config.Boxes.Add(box);
        SpawnBoxWindow(box);
        SaveConfig();
    }

    public void TidyDesktop()
    {
        var existing = Config.Boxes.FirstOrDefault(b => b.Key == "box.organize");
        if (existing is null)
        {
            existing = CoreBridge.NewBox("桌面整理");
            existing.Key = "box.organize";
            Config.Boxes.Add(existing);
            SpawnBoxWindow(existing);
        }
        var res = CoreBridge.ReconcileDesktop(existing, GetDesktopRoots(), Config.Settings.OrganizeRules);
        var idx = Config.Boxes.IndexOf(existing);
        if (idx >= 0) Config.Boxes[idx] = res.Config;
        foreach (var win in _windows)
        {
            if (win.Box.Id == res.Config.Id)
                win.ReplaceBoxConfig(res.Config);
        }
        SaveConfig();
    }

    public void RemoveBox(BoxWindow window)
    {
        if (_windows.Count <= 1) return;
        _windows.Remove(window);
        Config.Boxes.RemoveAll(b => b.Id == window.Box.Id);
        Win32DesktopHost.RemoveHotkeySubclass(WindowNative.GetWindowHandle(window));
        window.Close();
        foreach (var remaining in _windows)
            remaining.RefreshAppearance();
        SaveConfig();
    }

    public void TogglePeek(bool? force = null)
    {
        var next = force ?? !PeekActive;
        if (PeekActive == next) return;
        PeekActive = next;
        if (PeekActive && !BoxesVisible)
            ShowAllBoxes();
        foreach (var win in _windows)
        {
            var hwnd = WindowNative.GetWindowHandle(win);
            Win32DesktopHost.SetTopmost(hwnd, PeekActive);
            win.RefreshAppearance();
        }
    }

    public void ShowAllBoxes()
    {
        BoxesVisible = true;
        foreach (var win in _windows)
        {
            var hwnd = WindowNative.GetWindowHandle(win);
            Win32DesktopHost.SetWindowVisible(hwnd, true);
            Win32DesktopHost.RestoreDesktopZOrder(hwnd, PeekActive);
        }
    }

    public void HideAllBoxes()
    {
        BoxesVisible = false;
        PeekActive = false;
        foreach (var win in _windows)
        {
            Win32DesktopHost.SetWindowVisible(WindowNative.GetWindowHandle(win), false);
        }
    }

    private void RecoverDesktopOrder()
    {
        if (!BoxesVisible) return;
        foreach (var win in _windows)
        {
            Win32DesktopHost.RestoreDesktopZOrder(WindowNative.GetWindowHandle(win), PeekActive);
        }
    }

    private void StartDesktopWatchers()
    {
        foreach (var root in GetDesktopRoots())
        {
            try
            {
                var watcher = new FileSystemWatcher(root)
                {
                    IncludeSubdirectories = false,
                    NotifyFilter = NotifyFilters.FileName | NotifyFilters.DirectoryName,
                    EnableRaisingEvents = true
                };
                FileSystemEventHandler onFs = (_, e) =>
                {
                    if (!ShouldIgnoreDesktopFile(e.Name))
                        ScheduleDesktopReconcile();
                };
                RenamedEventHandler onRenamed = (_, e) =>
                {
                    if (!ShouldIgnoreDesktopFile(e.Name) || !ShouldIgnoreDesktopFile(e.OldName))
                        ScheduleDesktopReconcile();
                };
                watcher.Created += onFs;
                watcher.Deleted += onFs;
                watcher.Renamed += onRenamed;
                _desktopWatchers.Add(watcher);
            }
            catch
            {
                // Keep running if a root cannot be watched.
            }
        }
    }

    private static bool ShouldIgnoreDesktopFile(string? name)
        => string.IsNullOrWhiteSpace(name) ||
           name.Equals("desktop.ini", StringComparison.OrdinalIgnoreCase) ||
           name.Equals("thumbs.db", StringComparison.OrdinalIgnoreCase) ||
           name.EndsWith(".tmp", StringComparison.OrdinalIgnoreCase);

    private void ScheduleDesktopReconcile()
    {
        _desktopDebounce?.Cancel();
        var cts = new CancellationTokenSource();
        _desktopDebounce = cts;
        Task.Delay(350, cts.Token).ContinueWith(t =>
        {
            if (t.IsCanceled) return;
            _uiQueue?.TryEnqueue(ReconcileOrganizeBoxIfPresent);
        }, TaskScheduler.Default);
    }

    private void ReconcileOrganizeBoxIfPresent()
    {
        var existing = Config.Boxes.FirstOrDefault(b => b.Key == "box.organize");
        if (existing is null) return;
        var res = CoreBridge.ReconcileDesktop(existing, GetDesktopRoots(), Config.Settings.OrganizeRules);
        if (!res.Changed) return;
        var idx = Config.Boxes.IndexOf(existing);
        if (idx >= 0) Config.Boxes[idx] = res.Config;
        foreach (var win in _windows)
        {
            if (win.Box.Id == res.Config.Id)
                win.ReplaceBoxConfig(res.Config);
        }
        SaveConfig();
    }

    public void ScheduleSave()
    {
        _saveDebounce?.Cancel();
        var cts = new CancellationTokenSource();
        _saveDebounce = cts;
        Task.Delay(350, cts.Token).ContinueWith(t =>
        {
            if (t.IsCanceled) return;
            _uiQueue?.TryEnqueue(SaveConfig);
        }, TaskScheduler.Default);
    }

    public void ExitApplication()
    {
        _saveDebounce?.Cancel();
        _desktopDebounce?.Cancel();
        foreach (var w in _desktopWatchers)
            w.Dispose();
        _desktopWatchers.Clear();

        SaveConfig();
        _desktopHook?.Dispose();
        _desktopHook = null;
        _trayIcon?.Dispose();
        _trayIcon = null;
        foreach (var win in _windows.ToList())
        {
            Win32DesktopHost.RemoveHotkeySubclass(WindowNative.GetWindowHandle(win));
            win.Close();
        }
        _windows.Clear();
        _singleInstanceMutex?.Dispose();
        _singleInstanceMutex = null;
        Exit();
    }

    public void BroadcastAppearance()
    {
        foreach (var win in _windows)
            win.RefreshAppearance();
        ScheduleSave();
    }

    private sealed record ResizeFollowerState(
        BoxWindow Window,
        nint Hwnd,
        (int Left, int Top, int Right, int Bottom) Insets,
        int OrigVisL, int OrigVisT, int OrigVisR, int OrigVisB,
        int EdgeX, int EdgeY);

    private BoxWindow? _activeResizeWindow;
    private (int L, int T, int R, int B) _activeResizeOriginVis;
    private readonly List<ResizeFollowerState> _activeResizeFollowers = new();

    private sealed record CachedBoxRect(int L, int T, int R, int B);

    private BoxWindow? _activeMoveWindow;
    private double _moveScale = 1.0;
    private (int Left, int Top, int Right, int Bottom) _moveInsets;
    private (int Left, int Top, int Right, int Bottom) _moveWork;
    private readonly List<CachedBoxRect> _moveOtherRects = new();

    public void BeginMoveDrag(BoxWindow moving)
    {
        _activeMoveWindow = moving;
        _moveOtherRects.Clear();
        var hwnd = WindowNative.GetWindowHandle(moving);
        _moveScale = Win32DesktopHost.GetDpiScale(hwnd);
        _moveInsets = Win32DesktopHost.GetFrameInsets(hwnd);
        _moveWork = Win32DesktopHost.GetWorkAreaForWindow(hwnd);

        foreach (var other in _windows)
        {
            if (ReferenceEquals(other, moving) || other.IsEdgeHidden) continue;
            var otherHwnd = WindowNative.GetWindowHandle(other);
            if (Win32DesktopHost.TryGetVisibleRect(otherHwnd, out int ol, out int ot, out int or, out int ob))
                _moveOtherRects.Add(new CachedBoxRect(ol, ot, or, ob));
        }
    }

    public void EndMoveDrag()
    {
        _activeMoveWindow = null;
        _moveOtherRects.Clear();
    }

    public (int X, int Y) ComputeSnappedPosition(BoxWindow moving, int x, int y, int width, int height)
    {
        if (!Config.Settings.EnableBoxSnap || Win32DesktopHost.IsAltPressed())
            return (x, y);

        if (!ReferenceEquals(_activeMoveWindow, moving))
            BeginMoveDrag(moving);

        double scale = _moveScale;
        int workSnapDist = (int)Math.Round(10 * scale);
        int boxSnapDist = (int)Math.Round(10 * scale);
        int gap = (int)Math.Round(12 * scale);
        int nearMargin = (int)Math.Round(40 * scale);

        var insets = _moveInsets;
        int visLeft = x + insets.Left;
        int visTop = y + insets.Top;
        int visW = Math.Max(1, width - insets.Left - insets.Right);
        int visH = Math.Max(1, height - insets.Top - insets.Bottom);
        int visRight = visLeft + visW;
        int visBottom = visTop + visH;

        var work = _moveWork;
        int bestVisX = visLeft;
        int bestVisY = visTop;
        int bestDx = Math.Max(workSnapDist, boxSnapDist) + 1;
        int bestDy = Math.Max(workSnapDist, boxSnapDist) + 1;

        void TrySnapX(int candidateVisX, int maxDist)
        {
            int d = Math.Abs(candidateVisX - visLeft);
            if (d <= maxDist && d < bestDx) { bestDx = d; bestVisX = candidateVisX; }
        }
        void TrySnapY(int candidateVisY, int maxDist)
        {
            int d = Math.Abs(candidateVisY - visTop);
            if (d <= maxDist && d < bestDy) { bestDy = d; bestVisY = candidateVisY; }
        }

        // Snap visible edges flush to monitor work-area edges.
        TrySnapX(work.Left, workSnapDist);
        TrySnapX(work.Right - visW, workSnapDist);
        TrySnapY(work.Top, workSnapDist);
        TrySnapY(work.Bottom - visH, workSnapDist);

        // Snap only to nearby boxes (prevents phantom traps from distant boxes).
        foreach (var o in _moveOtherRects)
        {
            bool nearY = visBottom >= o.T - nearMargin && visTop <= o.B + nearMargin;
            bool nearX = visRight >= o.L - nearMargin && visLeft <= o.R + nearMargin;

            if (nearY)
            {
                TrySnapX(o.R + gap, boxSnapDist);
                TrySnapX(o.L - gap - visW, boxSnapDist);
                TrySnapX(o.L, boxSnapDist);
                TrySnapX(o.R - visW, boxSnapDist);
            }
            if (nearX)
            {
                TrySnapY(o.B + gap, boxSnapDist);
                TrySnapY(o.T - gap - visH, boxSnapDist);
                TrySnapY(o.T, boxSnapDist);
                TrySnapY(o.B - visH, boxSnapDist);
            }
        }

        return (bestVisX - insets.Left, bestVisY - insets.Top);
    }

    public void EndResizeFollow()
    {
        bool hadFollowers = _activeResizeFollowers.Count > 0;
        _activeResizeWindow = null;
        _activeResizeFollowers.Clear();
        if (hadFollowers)
            ScheduleSave();
    }

    public (int L, int T, int R, int B) HandleResizeFollow(BoxWindow active, int wmszEdge, int l, int t, int r, int b)
    {
        if (!Config.Settings.EnableBoxSnap || !Config.Settings.EnableResizeFollow)
            return (l, t, r, b);

        var hwnd = WindowNative.GetWindowHandle(active);
        double scale = Win32DesktopHost.GetDpiScale(hwnd);
        int gap = (int)Math.Round(12 * scale);
        int tol = Math.Max(4, (int)Math.Round(5 * scale));
        int minW = (int)Math.Round(140 * scale);
        int minH = (int)Math.Round(44 * scale);

        int edgeX = wmszEdge is 1 or 4 or 7 ? -1 : wmszEdge is 2 or 5 or 8 ? 1 : 0;
        int edgeY = wmszEdge is 3 or 4 or 5 ? -1 : wmszEdge is 6 or 7 or 8 ? 1 : 0;
        if (edgeX == 0 && edgeY == 0)
            return (l, t, r, b);

        var insets = Win32DesktopHost.GetFrameInsets(hwnd);
        var work = Win32DesktopHost.GetWorkAreaForWindow(hwnd);

        // Capture adjacent followers on first WM_SIZING frame of a drag.
        if (!ReferenceEquals(_activeResizeWindow, active))
        {
            _activeResizeWindow = active;
            _activeResizeFollowers.Clear();
            if (!Win32DesktopHost.TryGetVisibleRect(hwnd, out int al, out int at, out int ar, out int ab))
                return (l, t, r, b);
            _activeResizeOriginVis = (al, at, ar, ab);

            bool Near(int a, int c) => Math.Abs(a - c) <= tol;
            foreach (var other in _windows)
            {
                if (ReferenceEquals(other, active) || other.IsEdgeHidden || Config.Settings.LockedBoxIds.Contains(other.Box.Id))
                    continue;
                var ohwnd = WindowNative.GetWindowHandle(other);
                if (!Win32DesktopHost.TryGetVisibleRect(ohwnd, out int ol, out int ot, out int or, out int ob))
                    continue;

                bool overlapsX = or > al && ol < ar;
                bool overlapsY = ob > at && ot < ab;
                bool side = Near(ol, ar + gap) || Near(or + gap, al);

                int fx = edgeX > 0 && overlapsY && Near(ol, ar + gap) ? 1
                       : edgeX < 0 && overlapsY && Near(or + gap, al) ? -1
                       : 0;
                int fy = edgeY > 0 && overlapsX && Near(ot, ab + gap) ? 1
                       : edgeY < 0 && ((overlapsX && Near(ob + gap, at)) || (side && Near(ot, at))) ? -1
                       : 0;

                if (fx != 0 || fy != 0)
                {
                    _activeResizeFollowers.Add(new ResizeFollowerState(
                        other, ohwnd, Win32DesktopHost.GetFrameInsets(ohwnd), ol, ot, or, ob, fx, fy));
                }
            }
        }

        if (_activeResizeFollowers.Count == 0)
            return (l, t, r, b);

        int desL = l + insets.Left;
        int desT = t + insets.Top;
        int desR = r - insets.Right;
        int desB = b - insets.Bottom;

        // Constrain active box so followers stay within monitor work area & minimum size.
        foreach (var f in _activeResizeFollowers)
        {
            if (f.EdgeX > 0)
                desR = Math.Min(desR, _activeResizeOriginVis.R + work.Right - minW - f.OrigVisL);
            if (f.EdgeX < 0)
                desL = Math.Max(desL, _activeResizeOriginVis.L + work.Left - f.OrigVisL);
            if (f.EdgeY > 0)
                desB = Math.Min(desB, _activeResizeOriginVis.B + work.Bottom - minH - f.OrigVisT);
            if (f.EdgeY < 0)
                desT = Math.Max(desT, _activeResizeOriginVis.T + work.Top - f.OrigVisT);
        }

        // Move/resize each follower synchronously with the active box.
        foreach (var f in _activeResizeFollowers)
        {
            int dx = f.EdgeX switch
            {
                -1 => desL - _activeResizeOriginVis.L,
                1 => desR - _activeResizeOriginVis.R,
                _ => 0
            };
            int dy = f.EdgeY switch
            {
                -1 => desT - _activeResizeOriginVis.T,
                1 => desB - _activeResizeOriginVis.B,
                _ => 0
            };

            int nl = f.OrigVisL + dx;
            int nt = f.OrigVisT + dy;
            int nr = Math.Min(work.Right, f.OrigVisR + dx);
            int nb = Math.Min(work.Bottom, f.OrigVisB + dy);
            if (nr - nl < minW) nr = nl + minW;
            if (nb - nt < minH) nb = nt + minH;

            int wx = nl - f.Insets.Left;
            int wy = nt - f.Insets.Top;
            int ww = (nr - nl) + f.Insets.Left + f.Insets.Right;
            int wh = (nb - nt) + f.Insets.Top + f.Insets.Bottom;

            Win32DesktopHost.SetWindowBounds(f.Hwnd, wx, wy, ww, wh);
            f.Window.Box.X = wx;
            f.Window.Box.Y = wy;
            f.Window.Box.Width = ww;
            f.Window.Box.Height = wh;
            if (!f.Window.Box.IsCollapsed)
                f.Window.Box.ExpandedHeight = wh;
        }

        return (desL - insets.Left, desT - insets.Top, desR + insets.Right, desB + insets.Bottom);
    }

    public void SaveConfig()
    {
        try
        {
            CoreBridge.SaveConfig(ConfigPath, Config);
        }
        catch
        {
            // Surface save errors in status bar in future polish pass.
        }
    }
}
