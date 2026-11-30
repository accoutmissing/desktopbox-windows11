using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32;

namespace DesktopBox.WinUI.Interop;

/// <summary>
/// Win32 desktop integration helpers matching DesktopBox 0.2.13 / 0.5.0:
/// - SHELLDLL_DefView owner attachment (survives Win+D without cross-process SetParent)
/// - WS_EX_TOOLWINDOW (hidden from Alt+Tab and taskbar)
/// - DWM rounded corners (DWMWCP_ROUND)
/// - WndProc subclassing for WM_HOTKEY (Ctrl+Alt+D Peek)
/// - WinEvent foreground/minimize hook for Win+D Z-order recovery
/// - Desktop icons visibility toggle & HKCU auto-start
/// </summary>
public static class Win32DesktopHost
{
    private const int GWL_EXSTYLE = -20;
    private const int GWLP_HWNDPARENT = -8;
    private const nint WS_EX_TOOLWINDOW = 0x00000080;
    private const nint WS_EX_APPWINDOW = 0x00040000;
    private const uint SWP_NOSIZE = 0x0001;
    private const uint SWP_NOMOVE = 0x0002;
    private const uint SWP_NOZORDER = 0x0004;
    private const uint SWP_NOACTIVATE = 0x0010;
    private const uint SWP_FRAMECHANGED = 0x0020;
    private const uint SWP_NOOWNERZORDER = 0x0200;
    private const uint SWP_NOSENDCHANGING = 0x0400;
    private const int SW_HIDE = 0;
    private const int SW_SHOWNA = 8;
    private const int SW_SHOWNOACTIVATE = 4;
    private static readonly nint HWND_TOP = 0;
    private static readonly nint HWND_TOPMOST = -1;
    private static readonly nint HWND_NOTOPMOST = -2;
    private static readonly nint HWND_BOTTOM = 1;
    private const uint GW_HWNDPREV = 3;
    private const int GCLP_HBRBACKGROUND = -10;
    private const int GCL_STYLE = -26;
    private const nint CS_VREDRAW = 0x0001;
    private const nint CS_HREDRAW = 0x0002;
    private const uint DWMWA_EXTENDED_FRAME_BOUNDS = 9;
    private const uint DWMWA_USE_IMMERSIVE_DARK_MODE = 20;
    private const uint DWMWA_WINDOW_CORNER_PREFERENCE = 33;
    private const uint DWMWA_BORDER_COLOR = 34;
    private const uint DWMWA_CAPTION_COLOR = 35;
    private const uint DWMWA_SYSTEMBACKDROP_TYPE = 38;
    private const int DWMWCP_ROUND = 2;
    private const int DWMWA_COLOR_DEFAULT = unchecked((int)0xFFFFFFFF);
    private const int DWMSBT_NONE = 1;
    private const int DWMSBT_TRANSIENTWINDOW = 3;
    private const uint WM_COMMAND = 0x0111;
    private const uint WM_ERASEBKGND = 0x0014;
    private const uint WM_GETMINMAXINFO = 0x0024;
    private const uint WM_NCDESTROY = 0x0082;
    private const uint WM_NCLBUTTONDOWN = 0x00A1;
    private const uint WM_LBUTTONDOWN = 0x0201;
    private const uint WM_SIZING = 0x0214;
    private const uint WM_MOVING = 0x0216;
    private const uint WM_ENTERSIZEMOVE = 0x0231;
    private const uint WM_EXITSIZEMOVE = 0x0232;
    private const uint MONITOR_DEFAULTTONEAREST = 2;
    private const nint HTCAPTION = 2;

    [StructLayout(LayoutKind.Sequential)]
    private struct MARGINS
    {
        public int cxLeftWidth;
        public int cxRightWidth;
        public int cyTopHeight;
        public int cyBottomHeight;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct POINT
    {
        public int X;
        public int Y;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct MINMAXINFO
    {
        public POINT ptReserved;
        public POINT ptMaxSize;
        public POINT ptMaxPosition;
        public POINT ptMinTrackSize;
        public POINT ptMaxTrackSize;
    }
    private const nint TOGGLE_DESKTOP_ICONS_CMD = 0x7073;
    private const uint MOD_ALT = 0x0001;
    private const uint MOD_CONTROL = 0x0002;
    private const uint MOD_NOREPEAT = 0x4000;
    private const uint EVENT_SYSTEM_FOREGROUND = 0x0003;
    private const uint EVENT_SYSTEM_MINIMIZESTART = 0x0016;
    private const uint EVENT_SYSTEM_MINIMIZEEND = 0x0017;
    private const uint WINEVENT_OUTOFCONTEXT = 0x0000;

    public const int WM_HOTKEY = 0x0312;
    public const int PEEK_HOTKEY_ID = 0x4442;

    private delegate bool EnumWindowsProc(nint hwnd, nint lParam);
    private delegate nint SubclassProcDelegate(nint hWnd, uint uMsg, nint wParam, nint lParam, nuint uIdSubclass, nuint dwRefData);
    private delegate void WinEventDelegate(nint hWinEventHook, uint eventType, nint hwnd, int idObject, int idChild, uint dwEventThread, uint dwmsEventTime);

    private static readonly SubclassProcDelegate s_subclassProc = SubclassCallback;
    private static readonly Dictionary<nint, Action> s_hotkeyCallbacks = new();
    private static readonly Dictionary<nint, Action> s_enterSizeMoveCallbacks = new();
    private static readonly Dictionary<nint, Action> s_exitSizeMoveCallbacks = new();
    private static readonly Dictionary<nint, Func<bool>> s_edgeRevealClickCallbacks = new();
    private static readonly Dictionary<nint, Func<int, int, int, int, (int X, int Y)>> s_movingSnapCallbacks = new();
    private static readonly Dictionary<nint, Func<int, int, int, int, int, (int L, int T, int R, int B)>> s_sizingCallbacks = new();

    private static readonly WinEventDelegate s_winEventProc = WinEventCallback;
    private static Action? s_desktopRecoveryCallback;

    [DllImport("user32.dll")]
    private static extern nint FindWindowW([MarshalAs(UnmanagedType.LPWStr)] string? lpClassName, [MarshalAs(UnmanagedType.LPWStr)] string? lpWindowName);

    [DllImport("user32.dll")]
    private static extern nint FindWindowExW(nint parent, nint childAfter, [MarshalAs(UnmanagedType.LPWStr)] string? className, [MarshalAs(UnmanagedType.LPWStr)] string? windowName);

    [DllImport("user32.dll")]
    private static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, nint lParam);

    [DllImport("user32.dll", EntryPoint = "GetWindowLongPtrW")]
    private static extern nint GetWindowLongPtr(nint hWnd, int nIndex);

    [DllImport("user32.dll", EntryPoint = "SetWindowLongPtrW")]
    private static extern nint SetWindowLongPtr(nint hWnd, int nIndex, nint dwNewLong);

    [DllImport("user32.dll", EntryPoint = "GetClassLongPtrW")]
    private static extern nint GetClassLongPtr(nint hWnd, int nIndex);

    [DllImport("user32.dll", EntryPoint = "SetClassLongPtrW")]
    private static extern nint SetClassLongPtr(nint hWnd, int nIndex, nint dwNewLong);

    [DllImport("user32.dll")]
    private static extern bool SetWindowPos(nint hWnd, nint hWndInsertAfter, int x, int y, int cx, int cy, uint uFlags);

    [DllImport("user32.dll")]
    private static extern nint SendMessageW(nint hWnd, uint msg, nint wParam, nint lParam);

    [DllImport("user32.dll")]
    private static extern bool ReleaseCapture();

    [DllImport("user32.dll")]
    private static extern uint GetDpiForWindow(nint hwnd);

    [StructLayout(LayoutKind.Sequential)]
    private struct RECT
    {
        public int Left, Top, Right, Bottom;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct MONITORINFO
    {
        public uint cbSize;
        public RECT rcMonitor;
        public RECT rcWork;
        public uint dwFlags;
    }

    [DllImport("user32.dll")]
    private static extern nint MonitorFromWindow(nint hwnd, uint dwFlags);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern bool GetMonitorInfoW(nint hMonitor, ref MONITORINFO lpmi);

    [DllImport("user32.dll")]
    private static extern bool GetWindowRect(nint hWnd, out RECT lpRect);

    [DllImport("user32.dll")]
    private static extern bool GetClientRect(nint hWnd, out RECT lpRect);

    [DllImport("user32.dll")]
    private static extern bool GetCursorPos(out POINT lpPoint);

    [DllImport("user32.dll")]
    private static extern short GetAsyncKeyState(int vKey);

    public static bool IsAltPressed() => (GetAsyncKeyState(0x12) & 0x8000) != 0;

    [DllImport("dwmapi.dll")]
    private static extern int DwmGetWindowAttribute(nint hwnd, uint dwAttribute, out RECT pvAttribute, int cbAttribute);

    [DllImport("user32.dll")]
    private static extern bool IsWindowVisible(nint hWnd);

    [DllImport("user32.dll")]
    private static extern bool IsIconic(nint hWnd);

    [DllImport("user32.dll")]
    private static extern bool ShowWindow(nint hWnd, int nCmdShow);

    [DllImport("user32.dll")]
    private static extern nint GetForegroundWindow();

    [DllImport("user32.dll")]
    private static extern nint GetWindow(nint hWnd, uint uCmd);

    [DllImport("user32.dll")]
    private static extern bool IsChild(nint hWndParent, nint hWnd);

    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(nint hWnd, out uint lpdwProcessId);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetClassNameW(nint hWnd, StringBuilder lpClassName, int nMaxCount);

    [DllImport("user32.dll")]
    private static extern bool RegisterHotKey(nint hWnd, int id, uint fsModifiers, uint vk);

    [DllImport("user32.dll")]
    private static extern bool UnregisterHotKey(nint hWnd, int id);

    [DllImport("user32.dll")]
    private static extern nint SetWinEventHook(uint eventMin, uint eventMax, nint hmodWinEventProc, WinEventDelegate lpfnWinEventProc, uint idProcess, uint idThread, uint dwFlags);

    [DllImport("user32.dll")]
    private static extern bool UnhookWinEvent(nint hWinEventHook);

    [DllImport("comctl32.dll")]
    private static extern bool SetWindowSubclass(nint hWnd, SubclassProcDelegate pfnSubclass, nuint uIdSubclass, nuint dwRefData);

    [DllImport("comctl32.dll")]
    private static extern bool RemoveWindowSubclass(nint hWnd, SubclassProcDelegate pfnSubclass, nuint uIdSubclass);

    [DllImport("comctl32.dll")]
    private static extern nint DefSubclassProc(nint hWnd, uint uMsg, nint wParam, nint lParam);

    [DllImport("dwmapi.dll")]
    private static extern int DwmSetWindowAttribute(nint hwnd, uint dwAttribute, ref int pvAttribute, int cbAttribute);

    [DllImport("dwmapi.dll")]
    private static extern int DwmExtendFrameIntoClientArea(nint hwnd, ref MARGINS pMarInset);

    public static nint FindDesktopDefViewContainer()
    {
        var progman = FindWindowW("Progman", null);
        if (progman != nint.Zero && FindWindowExW(progman, nint.Zero, "SHELLDLL_DefView", null) != nint.Zero)
            return progman;

        nint found = nint.Zero;
        EnumWindows((hwnd, _) =>
        {
            if (FindWindowExW(hwnd, nint.Zero, "SHELLDLL_DefView", null) != nint.Zero)
            {
                found = hwnd;
                return false;
            }
            return true;
        }, nint.Zero);
        return found;
    }

    public static void ConfigureDesktopBoxWindow(nint hwnd)
    {
        var ex = GetWindowLongPtr(hwnd, GWL_EXSTYLE);
        ex = (ex | WS_EX_TOOLWINDOW) & ~WS_EX_APPWINDOW;
        SetWindowLongPtr(hwnd, GWL_EXSTYLE, ex);

        var desktop = FindDesktopDefViewContainer();
        if (desktop != nint.Zero)
            SetWindowLongPtr(hwnd, GWLP_HWNDPARENT, desktop);

        _ = SetClassLongPtr(hwnd, GCLP_HBRBACKGROUND, nint.Zero);
        var clsStyle = GetClassLongPtr(hwnd, GCL_STYLE);
        _ = SetClassLongPtr(hwnd, GCL_STYLE, clsStyle & ~(CS_VREDRAW | CS_HREDRAW));

        int corner = DWMWCP_ROUND;
        _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, ref corner, sizeof(int));

        int backdropType = DWMSBT_NONE;
        _ = DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, ref backdropType, sizeof(int));

        RestoreDesktopZOrder(hwnd, false);
    }

    public static void ApplyDwmTheme(nint hwnd, bool isLightTheme, bool isSolid = false)
    {
        if (hwnd == nint.Zero) return;
        int dark = isLightTheme ? 0 : 1;
        _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, ref dark, sizeof(int));
        int corner = DWMWCP_ROUND;
        _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, ref corner, sizeof(int));
        // COLORREF is 0x00BBGGRR: match theme tone so DWM never flashes a white caption strip on vertical resize.
        int captionColor = isLightTheme ? 0x00F8F5F4 : 0x00201C1C;
        _ = DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, ref captionColor, sizeof(int));
        // Use DWM's native ultra-thin translucent Fluent hairline border instead of an opaque solid rim.
        int borderColor = DWMWA_COLOR_DEFAULT;
        _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, ref borderColor, sizeof(int));
        // Keep DWM system backdrop disabled so DesktopAcrylicController is the single backdrop layer (no two-tone band on resize).
        int backdropType = DWMSBT_NONE;
        _ = DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, ref backdropType, sizeof(int));
    }

    public static void RestoreDesktopZOrder(nint hwnd, bool peekActive)
    {
        if (hwnd == nint.Zero) return;

        if (IsIconic(hwnd))
            _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);

        if (peekActive)
        {
            SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
            return;
        }

        var desktop = FindDesktopDefViewContainer();
        if (desktop == nint.Zero)
        {
            SetWindowPos(hwnd, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED);
            return;
        }

        if (GetWindowLongPtr(hwnd, GWLP_HWNDPARENT) != desktop)
            SetWindowLongPtr(hwnd, GWLP_HWNDPARENT, desktop);

        var fg = GetForegroundWindow();
        GetWindowThreadProcessId(desktop, out uint desktopPid);
        GetWindowThreadProcessId(fg, out uint fgPid);
        var cls = new StringBuilder(64);
        _ = GetClassNameW(fg, cls, cls.Capacity);
        var clsName = cls.ToString();
        bool showingDesktop = fg == desktop || IsChild(desktop, fg) ||
                              (desktopPid == fgPid && (clsName == "Progman" || clsName == "WorkerW"));

        nint after = showingDesktop ? HWND_TOP : GetWindow(desktop, GW_HWNDPREV);
        if (after == nint.Zero) after = HWND_TOP;
        uint selfPid = (uint)Environment.ProcessId;
        while (after != HWND_TOP && after != nint.Zero)
        {
            GetWindowThreadProcessId(after, out uint pid);
            if (pid != selfPid) break;
            after = GetWindow(after, GW_HWNDPREV);
            if (after == nint.Zero) after = HWND_TOP;
        }

        SetWindowPos(hwnd, after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOSENDCHANGING);
    }

    public static void SetTopmost(nint hwnd, bool topmost)
    {
        if (hwnd == nint.Zero) return;
        if (topmost)
        {
            // Temporarily detach Progman owner so HWND_TOPMOST can rise above unowned app windows.
            SetWindowLongPtr(hwnd, GWLP_HWNDPARENT, nint.Zero);
            SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        else
        {
            SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            RestoreDesktopZOrder(hwnd, false);
        }
    }

    public static bool IsSystemLightTheme()
    {
        try
        {
            using var key = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", false);
            return key?.GetValue("AppsUseLightTheme") is int v && v != 0;
        }
        catch
        {
            return false;
        }
    }

    public static void SetWindowVisible(nint hwnd, bool visible)
    {
        if (hwnd == nint.Zero) return;
        _ = ShowWindow(hwnd, visible ? SW_SHOWNA : SW_HIDE);
    }

    public static void BeginDragMove(nint hwnd)
    {
        if (hwnd == nint.Zero) return;
        _ = ReleaseCapture();
        _ = SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION, nint.Zero);
    }

    public static double GetDpiScale(nint hwnd)
    {
        if (hwnd == nint.Zero) return 1.0;
        uint dpi = GetDpiForWindow(hwnd);
        return dpi > 0 ? dpi / 96.0 : 1.0;
    }

    public static void SetClientHeightPx(nint hwnd, int clientHeightPx)
    {
        if (hwnd == nint.Zero) return;
        if (!GetWindowRect(hwnd, out var wr) || !GetClientRect(hwnd, out var cr)) return;
        int curW = wr.Right - wr.Left;
        int ncH = Math.Max(0, (wr.Bottom - wr.Top) - (cr.Bottom - cr.Top));
        int targetH = Math.Max(36, clientHeightPx + ncH);
        _ = SetWindowPos(hwnd, nint.Zero, 0, 0, curW, targetH, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    }

    public static void SetWindowPosXY(nint hwnd, int x, int y)
    {
        if (hwnd == nint.Zero) return;
        _ = SetWindowPos(hwnd, nint.Zero, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }

    public static void SetWindowBounds(nint hwnd, int x, int y, int width, int height)
    {
        if (hwnd == nint.Zero) return;
        _ = SetWindowPos(hwnd, nint.Zero, x, y, Math.Max(100, width), Math.Max(36, height), SWP_NOZORDER | SWP_NOACTIVATE);
    }

    public static (int Left, int Top, int Right, int Bottom) GetWorkAreaForWindow(nint hwnd)
    {
        var mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if (mon != nint.Zero)
        {
            var mi = new MONITORINFO { cbSize = (uint)Marshal.SizeOf<MONITORINFO>() };
            if (GetMonitorInfoW(mon, ref mi))
                return (mi.rcWork.Left, mi.rcWork.Top, mi.rcWork.Right, mi.rcWork.Bottom);
        }
        return (0, 0, 1920, 1080);
    }

    public static (int Left, int Top, int Right, int Bottom) GetFrameInsets(nint hwnd)
    {
        if (hwnd == nint.Zero) return (0, 0, 0, 0);
        if (GetWindowRect(hwnd, out var wr) &&
            DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, out var ext, Marshal.SizeOf<RECT>()) == 0)
        {
            return (
                Math.Max(0, ext.Left - wr.Left),
                Math.Max(0, ext.Top - wr.Top),
                Math.Max(0, wr.Right - ext.Right),
                Math.Max(0, wr.Bottom - ext.Bottom)
            );
        }
        return (0, 0, 0, 0);
    }

    public static bool TryGetVisibleRect(nint hwnd, out int left, out int top, out int right, out int bottom)
    {
        left = top = right = bottom = 0;
        if (hwnd == nint.Zero) return false;
        if (DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, out var ext, Marshal.SizeOf<RECT>()) == 0)
        {
            left = ext.Left; top = ext.Top; right = ext.Right; bottom = ext.Bottom;
            return true;
        }
        if (GetWindowRect(hwnd, out var wr))
        {
            left = wr.Left; top = wr.Top; right = wr.Right; bottom = wr.Bottom;
            return true;
        }
        return false;
    }

    public static bool TryGetCursorPos(out int x, out int y)
    {
        if (GetCursorPos(out var pt))
        {
            x = pt.X; y = pt.Y;
            return true;
        }
        x = y = 0;
        return false;
    }

    public static bool RegisterPeekHotkey(nint hwnd)
        => RegisterHotKey(hwnd, PEEK_HOTKEY_ID, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 'D');

    public static void UnregisterPeekHotkey(nint hwnd)
        => _ = UnregisterHotKey(hwnd, PEEK_HOTKEY_ID);

    public static void InstallHotkeySubclass(
        nint hwnd,
        Action onPeekHotkey,
        Action? onExitSizeMove = null,
        Func<int, int, int, int, (int X, int Y)>? onMovingSnap = null,
        Action? onEnterSizeMove = null,
        Func<bool>? onEdgeRevealClick = null,
        Func<int, int, int, int, int, (int L, int T, int R, int B)>? onSizing = null)
    {
        if (hwnd == nint.Zero) return;
        s_hotkeyCallbacks[hwnd] = onPeekHotkey;
        if (onEnterSizeMove is not null)
            s_enterSizeMoveCallbacks[hwnd] = onEnterSizeMove;
        if (onExitSizeMove is not null)
            s_exitSizeMoveCallbacks[hwnd] = onExitSizeMove;
        if (onEdgeRevealClick is not null)
            s_edgeRevealClickCallbacks[hwnd] = onEdgeRevealClick;
        if (onMovingSnap is not null)
            s_movingSnapCallbacks[hwnd] = onMovingSnap;
        if (onSizing is not null)
            s_sizingCallbacks[hwnd] = onSizing;
        _ = SetWindowSubclass(hwnd, s_subclassProc, 1, 0);
    }

    public static void RemoveHotkeySubclass(nint hwnd)
    {
        if (hwnd == nint.Zero) return;
        s_hotkeyCallbacks.Remove(hwnd);
        s_enterSizeMoveCallbacks.Remove(hwnd);
        s_exitSizeMoveCallbacks.Remove(hwnd);
        s_edgeRevealClickCallbacks.Remove(hwnd);
        s_movingSnapCallbacks.Remove(hwnd);
        s_sizingCallbacks.Remove(hwnd);
        _ = RemoveWindowSubclass(hwnd, s_subclassProc, 1);
    }

    private static nint SubclassCallback(nint hWnd, uint uMsg, nint wParam, nint lParam, nuint uIdSubclass, nuint dwRefData)
    {
        if (uMsg == WM_ERASEBKGND)
        {
            return 1;
        }
        if ((uMsg == WM_NCLBUTTONDOWN || uMsg == WM_LBUTTONDOWN) &&
            s_edgeRevealClickCallbacks.TryGetValue(hWnd, out var revealCb) &&
            revealCb())
        {
            return nint.Zero;
        }
        if (uMsg == WM_GETMINMAXINFO && lParam != nint.Zero)
        {
            var res = DefSubclassProc(hWnd, uMsg, wParam, lParam);
            var mmi = Marshal.PtrToStructure<MINMAXINFO>(lParam);
            mmi.ptMinTrackSize.X = Math.Min(mmi.ptMinTrackSize.X, 180);
            mmi.ptMinTrackSize.Y = 36;
            Marshal.StructureToPtr(mmi, lParam, false);
            return res;
        }
        if (uMsg == WM_ENTERSIZEMOVE)
        {
            if (s_enterSizeMoveCallbacks.TryGetValue(hWnd, out var enterCb))
                enterCb();
            return DefSubclassProc(hWnd, uMsg, wParam, lParam);
        }
        if (uMsg == WM_SIZING && lParam != nint.Zero)
        {
            if (s_sizingCallbacks.TryGetValue(hWnd, out var sizingCb))
            {
                var r = Marshal.PtrToStructure<RECT>(lParam);
                var (nl, nt, nr, nb) = sizingCb((int)wParam, r.Left, r.Top, r.Right, r.Bottom);
                if (nl != r.Left || nt != r.Top || nr != r.Right || nb != r.Bottom)
                {
                    r.Left = nl;
                    r.Top = nt;
                    r.Right = nr;
                    r.Bottom = nb;
                    Marshal.StructureToPtr(r, lParam, false);
                }
            }
            return DefSubclassProc(hWnd, uMsg, wParam, lParam);
        }
        if (uMsg == WM_MOVING && lParam != nint.Zero)
        {
            if (s_movingSnapCallbacks.TryGetValue(hWnd, out var snapCb))
            {
                var r = Marshal.PtrToStructure<RECT>(lParam);
                int w = r.Right - r.Left;
                int h = r.Bottom - r.Top;
                var (nx, ny) = snapCb(r.Left, r.Top, w, h);
                if (nx != r.Left || ny != r.Top)
                {
                    r.Left = nx;
                    r.Top = ny;
                    r.Right = nx + w;
                    r.Bottom = ny + h;
                    Marshal.StructureToPtr(r, lParam, false);
                }
            }
            return DefSubclassProc(hWnd, uMsg, wParam, lParam);
        }
        if (uMsg == WM_EXITSIZEMOVE)
        {
            var res = DefSubclassProc(hWnd, uMsg, wParam, lParam);
            if (s_exitSizeMoveCallbacks.TryGetValue(hWnd, out var cb))
                cb();
            return res;
        }
        if (uMsg == WM_HOTKEY && wParam == PEEK_HOTKEY_ID)
        {
            if (s_hotkeyCallbacks.TryGetValue(hWnd, out var cb))
                cb();
            return nint.Zero;
        }
        if (uMsg == WM_NCDESTROY)
        {
            RemoveHotkeySubclass(hWnd);
        }
        return DefSubclassProc(hWnd, uMsg, wParam, lParam);
    }

    public static IDisposable InstallDesktopRecoveryHook(Action onDesktopChanged)
    {
        s_desktopRecoveryCallback = onDesktopChanged;
        var fgHook = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, nint.Zero, s_winEventProc, 0, 0, WINEVENT_OUTOFCONTEXT);
        var minHook = SetWinEventHook(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND, nint.Zero, s_winEventProc, (uint)Environment.ProcessId, 0, WINEVENT_OUTOFCONTEXT);
        return new HookSubscription(fgHook, minHook);
    }

    private static void WinEventCallback(nint hWinEventHook, uint eventType, nint hwnd, int idObject, int idChild, uint dwEventThread, uint dwmsEventTime)
    {
        if (eventType == EVENT_SYSTEM_FOREGROUND && hwnd != nint.Zero)
        {
            GetWindowThreadProcessId(hwnd, out uint pid);
            if (pid == (uint)Environment.ProcessId)
                return;
        }
        s_desktopRecoveryCallback?.Invoke();
    }

    private sealed class HookSubscription(nint fgHook, nint minHook) : IDisposable
    {
        public void Dispose()
        {
            if (fgHook != nint.Zero) _ = UnhookWinEvent(fgHook);
            if (minHook != nint.Zero) _ = UnhookWinEvent(minHook);
            s_desktopRecoveryCallback = null;
        }
    }

    public static bool AreDesktopIconsHidden()
    {
        var container = FindDesktopDefViewContainer();
        if (container == nint.Zero) return false;
        var defView = FindWindowExW(container, nint.Zero, "SHELLDLL_DefView", null);
        if (defView == nint.Zero) return false;
        var listView = FindWindowExW(defView, nint.Zero, "SysListView32", null);
        return listView != nint.Zero && !IsWindowVisible(listView);
    }

    public static void ToggleDesktopIcons()
    {
        var container = FindDesktopDefViewContainer();
        if (container == nint.Zero) return;
        var defView = FindWindowExW(container, nint.Zero, "SHELLDLL_DefView", null);
        if (defView != nint.Zero)
        {
            SendMessageW(defView, WM_COMMAND, TOGGLE_DESKTOP_ICONS_CMD, nint.Zero);
            bool hidden = AreDesktopIconsHidden();
            using var key = Registry.CurrentUser.CreateSubKey(@"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced");
            key?.SetValue("HideIcons", hidden ? 1 : 0, RegistryValueKind.DWord);
        }
    }

    public static bool IsAutoStartEnabled()
    {
        using var key = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Run", false);
        return key?.GetValue("DesktopBoxWinUI") is string s && !string.IsNullOrWhiteSpace(s);
    }

    public static void SetAutoStartEnabled(bool enabled)
    {
        using var key = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Run", true);
        if (key is null) return;
        if (enabled)
        {
            var exe = Environment.ProcessPath;
            if (!string.IsNullOrWhiteSpace(exe))
                key.SetValue("DesktopBoxWinUI", $"\"{exe}\"");
        }
        else
        {
            key.DeleteValue("DesktopBoxWinUI", false);
        }
    }

    public static void OpenTarget(string targetPath)
    {
        if (string.IsNullOrWhiteSpace(targetPath)) return;
        Process.Start(new ProcessStartInfo
        {
            FileName = targetPath.StartsWith("::", StringComparison.Ordinal) ? "explorer.exe" : targetPath,
            Arguments = targetPath.StartsWith("::", StringComparison.Ordinal) ? $"shell:{targetPath}" : string.Empty,
            UseShellExecute = true
        });
    }
}
