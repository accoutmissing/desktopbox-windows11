using System;
using System.Runtime.InteropServices;

namespace DesktopBox.Native;

public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

public static class User32
{
    [StructLayout(LayoutKind.Sequential)]
    private struct Point
    {
        public int X;
        public int Y;
    }

    public const int GWL_EXSTYLE = -20;
    public const int WS_EX_TOOLWINDOW = 0x00000080;
    public const int WS_EX_LAYERED = 0x00080000;
    public const uint LWA_ALPHA = 0x00000002;
    public const uint SMTO_NORMAL = 0x0000;
    public const uint WM_COMMAND = 0x0111;
    public const uint RDW_INVALIDATE = 0x0001;
    public const uint RDW_ERASE = 0x0004;
    public const uint RDW_NOERASE = 0x0020;
    public const uint RDW_ALLCHILDREN = 0x0080;
    public const uint RDW_UPDATENOW = 0x0100;
    public const uint RDW_FRAME = 0x0400;

    [DllImport("user32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    public static extern IntPtr FindWindow(string lpClassName, string? lpWindowName);

    [DllImport("user32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    public static extern IntPtr FindWindowEx(IntPtr hwndParent, IntPtr hwndChildAfter, string lpszClass, string? lpszWindow);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern IntPtr SendMessageTimeout(IntPtr hWnd, uint Msg, IntPtr wParam, IntPtr lParam, uint fuFlags, uint uTimeout, out IntPtr lpdwResult);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern IntPtr SendMessage(IntPtr hWnd, uint Msg, IntPtr wParam, IntPtr lParam);

    [DllImport("user32.dll", SetLastError = true)]
    public static extern IntPtr SetParent(IntPtr hWndChild, IntPtr hWndNewParent);

    [DllImport("user32.dll", SetLastError = true)]
    public static extern bool RedrawWindow(IntPtr hWnd, IntPtr updateRect, IntPtr updateRegion, uint flags);

    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool RedrawWindow(IntPtr hWnd, ref RECT updateRect, IntPtr updateRegion, uint flags);

    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool ScreenToClient(IntPtr hWnd, ref Point point);

    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool GetCursorPos(out Point point);

    public static (int X, int Y)? GetCursorScreenPosition() =>
        GetCursorPos(out var point) ? (point.X, point.Y) : null;

    public static (int X, int Y) ScreenPointToClient(IntPtr parent, double screenX, double screenY)
    {
        var point = new Point
        {
            X = (int)Math.Round(screenX),
            Y = (int)Math.Round(screenY)
        };
        if (parent != IntPtr.Zero)
            ScreenToClient(parent, ref point);
        return (point.X, point.Y);
    }

    [DllImport("user32.dll")]
    public static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);

    [DllImport("user32.dll")]
    public static extern bool IsWindowVisible(IntPtr hWnd);

    [DllImport("user32.dll")]
    public static extern bool IsWindow(IntPtr hWnd);

    [DllImport("user32.dll")]
    public static extern bool IsIconic(IntPtr hWnd);

    [DllImport("user32.dll")]
    public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);

    public const int SW_RESTORE = 9;
    public const int SW_SHOWNOACTIVATE = 4;

    [DllImport("user32.dll")]
    public static extern IntPtr GetForegroundWindow();

    [DllImport("user32.dll")]
    public static extern bool SetForegroundWindow(IntPtr hWnd);

    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    public static extern int GetClassName(IntPtr hWnd, System.Text.StringBuilder lpClassName, int nMaxCount);

    public static bool IsDesktopSurfaceWindow(IntPtr hWnd)
    {
        if (hWnd == IntPtr.Zero) return false;
        var name = new System.Text.StringBuilder(64);
        return GetClassName(hWnd, name, name.Capacity) > 0
               && name.ToString() is "Progman" or "WorkerW" or "SHELLDLL_DefView";
    }

    [DllImport("user32.dll", SetLastError = true)]
    public static extern int GetWindowLong(IntPtr hWnd, int nIndex);

    [DllImport("user32.dll", SetLastError = true)]
    public static extern IntPtr SetWindowLongPtr(IntPtr hWnd, int nIndex, IntPtr dwNewLong);

    /// <summary>HWND_TOP:把窗口置于非 topmost 序列顶部(不置顶,不挡后续激活的窗口)。</summary>
    [DllImport("user32.dll", SetLastError = true)]
    public static extern bool SetWindowPos(IntPtr hWnd, IntPtr hWndInsertAfter, int X, int Y, int cx, int cy, uint uFlags);

    [DllImport("user32.dll", SetLastError = true)]
    public static extern int SetWindowRgn(IntPtr hWnd, IntPtr hRgn, bool bRedraw);

    [DllImport("user32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    public static extern bool SetWindowText(IntPtr hWnd, string lpString);

    [DllImport("user32.dll", SetLastError = true)]
    public static extern bool SetLayeredWindowAttributes(IntPtr hwnd, uint crKey, byte bAlpha, uint dwFlags);

    [DllImport("user32.dll", SetLastError = true)]
    public static extern IntPtr GetParent(IntPtr hWnd);

    public static readonly IntPtr HWND_TOP = IntPtr.Zero;
    public static readonly IntPtr HWND_NOTOPMOST = new IntPtr(-2);
    public const uint SWP_NOMOVE = 0x0002;
    public const uint SWP_NOSIZE = 0x0001;
    public const uint SWP_NOCOPYBITS = 0x0100;
    public const uint SWP_NOACTIVATE = 0x0010;
    public const uint SWP_FRAMECHANGED = 0x0020;
    public const uint SWP_SHOWWINDOW = 0x0040;
    public const int GWL_STYLE = -16;
    public const int WS_CHILD = 0x40000000;
    public const int WS_POPUP = unchecked((int)0x80000000);
    public const int WS_VISIBLE = 0x10000000;
    public const int WS_CLIPSIBLINGS = 0x04000000;
    public const int WS_CLIPCHILDREN = 0x02000000;

    [DllImport("user32.dll")]
    public static extern bool DestroyIcon(IntPtr hIcon);

    /// <summary>注册一个全局唯一的窗口消息号(用于 shell 变化通知等自定义消息)。</summary>
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern uint RegisterWindowMessage(string lpString);

    public const uint WM_SPAWN_WORKERW = 0x052C;

    public static IntPtr GetProgman()
    {
        var h = FindWindow("Progman", null);
        if (h != IntPtr.Zero) return h;
        // 兜底:部分 Win11 环境 FindWindow("Progman") 返回0但窗口实际存在(实测 10.0.26200),
        // 用 EnumWindows 按类名查找绕过。否则 GetWorkerW 链路第一步就断,导致 reparent 失败。
        IntPtr found = IntPtr.Zero;
        EnumWindows((topHwnd, _) =>
        {
            var sb = new System.Text.StringBuilder(256);
            GetClassName(topHwnd, sb, 256);
            if (sb.ToString() == "Progman") { found = topHwnd; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }

    public static IntPtr GetWorkerW()
    {
        var progman = GetProgman();
        if (progman == IntPtr.Zero) return IntPtr.Zero;
        // 0x052C 让 Progman 创建 WorkerW,但创建有延迟,需重试几次 EnumWindows 才能找到
        for (int attempt = 0; attempt < 5; attempt++)
        {
            SendMessageTimeout(progman, WM_SPAWN_WORKERW, IntPtr.Zero, IntPtr.Zero, SMTO_NORMAL, 1000, out _);
            IntPtr workerW = IntPtr.Zero;
            EnumWindows((topHwnd, _) =>
            {
                var shellDefView = FindWindowEx(topHwnd, IntPtr.Zero, "SHELLDLL_DefView", null);
                if (shellDefView != IntPtr.Zero)
                {
                    workerW = FindWindowEx(IntPtr.Zero, topHwnd, "WorkerW", null);
                    return false;
                }
                return true;
            }, IntPtr.Zero);
            if (workerW != IntPtr.Zero) return workerW;
            System.Threading.Thread.Sleep(60);
        }
        return IntPtr.Zero;
    }

    /// <summary>定位桌面图标视图窗口 SHELLDLL_DefView(用于控制桌面图标显隐)。</summary>
    public static IntPtr FindShellDefView()
    {
        var def = FindWindowEx(GetProgman(), IntPtr.Zero, "SHELLDLL_DefView", null);
        if (def != IntPtr.Zero) return def;

        IntPtr found = IntPtr.Zero;
        EnumWindows((topHwnd, _) =>
        {
            var d = FindWindowEx(topHwnd, IntPtr.Zero, "SHELLDLL_DefView", null);
            if (d != IntPtr.Zero) { found = d; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }

    /// <summary>
    /// 获取承载盒子的稳定桌面容器。盒子不能直接成为 SHELLDLL_DefView 的子窗口，
    /// 因为 Explorer 在切换桌面图标时会隐藏或重建该视图，连带隐藏所有子窗口。
    /// 使用它的顶层父容器（Progman/WorkerW）可让盒子与图标显隐互不影响。
    /// </summary>
    public static IntPtr GetDesktopBoxHost()
    {
        var defView = FindShellDefView();
        if (defView != IntPtr.Zero)
        {
            var container = GetParent(defView);
            if (container != IntPtr.Zero && IsWindow(container))
                return container;
        }

        var progman = GetProgman();
        return progman != IntPtr.Zero ? progman : GetWorkerW();
    }

    /// <summary>定位桌面图标 ListView。实际图标可见性以它为准,注册表可能滞后或被外部工具改坏。</summary>
    public static IntPtr FindDesktopListView()
    {
        var def = FindShellDefView();
        if (def == IntPtr.Zero)
            return IntPtr.Zero;

        var view = FindWindowEx(def, IntPtr.Zero, "SysListView32", "FolderView");
        return view != IntPtr.Zero ? view : FindWindowEx(def, IntPtr.Zero, "SysListView32", null);
    }

    /// <summary>强制桌面宿主及其盒子子窗口提交新帧，清除 OLE 拖放结束后的旧画面。</summary>
    public static void RedrawDesktopTree()
    {
        var host = GetDesktopBoxHost();
        if (host == IntPtr.Zero)
            return;

        RedrawWindow(host, IntPtr.Zero, IntPtr.Zero,
            RDW_INVALIDATE | RDW_NOERASE | RDW_ALLCHILDREN | RDW_UPDATENOW);
    }

    /// <summary>
    /// 盒子移动后只刷新其旧位置，立即让被遮挡的兄弟盒子补画，避免拖动轨迹残留。
    /// 坐标为桌面宿主的客户区坐标。
    /// </summary>
    public static void RedrawDesktopRegion(IntPtr host, int x, int y, int width, int height, bool immediate = true)
    {
        if (host == IntPtr.Zero || width <= 0 || height <= 0)
            return;

        var rect = new RECT
        {
            Left = x - 2,
            Top = y - 2,
            Right = x + width + 2,
            Bottom = y + height + 2
        };
        var flags = RDW_INVALIDATE | RDW_NOERASE | RDW_ALLCHILDREN;
        if (immediate)
            flags |= RDW_UPDATENOW;
        RedrawWindow(host, ref rect, IntPtr.Zero, flags);
    }

}
