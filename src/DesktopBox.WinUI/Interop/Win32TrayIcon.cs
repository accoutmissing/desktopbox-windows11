using System.Runtime.InteropServices;

namespace DesktopBox.WinUI.Interop;

/// <summary>
/// Native Win32 notification-area tray host on a hidden message window.
/// Automatically restores the tray icon on Explorer restarts (TaskbarCreated)
/// and receives global Peek hotkey messages.
/// </summary>
public sealed class Win32TrayIcon : IDisposable
{
    private const uint WM_APP = 0x8000;
    private const uint WM_TRAY = WM_APP + 41;
    private const uint WM_NULL = 0x0000;
    private const uint WM_LBUTTONDBLCLK = 0x0203;
    private const uint WM_RBUTTONUP = 0x0205;
    private const uint WM_CONTEXTMENU = 0x007B;
    private const uint NIN_SELECT = 0x0400;

    private const uint NIM_ADD = 0x00000000;
    private const uint NIM_MODIFY = 0x00000001;
    private const uint NIM_DELETE = 0x00000002;
    private const uint NIM_SETVERSION = 0x00000004;
    private const uint NOTIFYICON_VERSION_4 = 4;

    private const uint NIF_MESSAGE = 0x00000001;
    private const uint NIF_ICON = 0x00000002;
    private const uint NIF_TIP = 0x00000004;
    private const uint NIF_SHOWTIP = 0x00000080;

    private const uint IMAGE_ICON = 1;
    private const uint LR_LOADFROMFILE = 0x00000010;
    private const uint LR_DEFAULTSIZE = 0x00000040;
    private static readonly nint IDI_APPLICATION = 32512;

    private const uint WS_POPUP = 0x80000000;
    private const uint WS_EX_TOOLWINDOW = 0x00000080;
    private const uint WS_EX_NOACTIVATE = 0x08000000;

    private const uint MF_STRING = 0x00000000;
    private const uint MF_SEPARATOR = 0x00000800;
    private const uint TPM_RETURNCMD = 0x0100;
    private const uint TPM_RIGHTBUTTON = 0x0002;

    private const int CMD_SHOW = 1001;
    private const int CMD_HIDE = 1002;
    private const int CMD_TOGGLE_ICONS = 1003;
    private const int CMD_TOGGLE_PEEK = 1004;
    private const int CMD_TIDY = 1005;
    private const int CMD_NEW_BOX = 1006;
    private const int CMD_EXIT = 1099;

    private delegate nint WndProcDelegate(nint hWnd, uint msg, nint wParam, nint lParam);

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct WNDCLASSEXW
    {
        public uint cbSize;
        public uint style;
        public WndProcDelegate lpfnWndProc;
        public int cbClsExtra;
        public int cbWndExtra;
        public nint hInstance;
        public nint hIcon;
        public nint hCursor;
        public nint hbrBackground;
        public string? lpszMenuName;
        public string lpszClassName;
        public nint hIconSm;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct NOTIFYICONDATAW
    {
        public uint cbSize;
        public nint hWnd;
        public uint uID;
        public uint uFlags;
        public uint uCallbackMessage;
        public nint hIcon;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)]
        public string szTip;
        public uint dwState;
        public uint dwStateMask;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)]
        public string szInfo;
        public uint uVersion;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)]
        public string szInfoTitle;
        public uint dwInfoFlags;
        public Guid guidItem;
        public nint hBalloonIcon;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct POINT
    {
        public int X;
        public int Y;
    }

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    private static extern nint GetModuleHandleW(string? lpModuleName);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern ushort RegisterClassExW(ref WNDCLASSEXW lpwcx);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern nint CreateWindowExW(uint exStyle, string className, string? windowName, uint style, int x, int y, int w, int h, nint parent, nint menu, nint instance, nint param);

    [DllImport("user32.dll")]
    private static extern bool DestroyWindow(nint hWnd);

    [DllImport("user32.dll")]
    private static extern nint DefWindowProcW(nint hWnd, uint msg, nint wParam, nint lParam);

    [DllImport("user32.dll")]
    private static extern bool PostMessageW(nint hWnd, uint msg, nint wParam, nint lParam);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern uint RegisterWindowMessageW(string lpString);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern nint LoadImageW(nint hInst, string name, uint type, int cx, int cy, uint fuLoad);

    [DllImport("user32.dll")]
    private static extern nint LoadIconW(nint hInstance, nint lpIconName);

    [DllImport("user32.dll")]
    private static extern bool DestroyIcon(nint hIcon);

    [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
    private static extern bool Shell_NotifyIconW(uint dwMessage, ref NOTIFYICONDATAW lpData);

    [DllImport("user32.dll")]
    private static extern nint CreatePopupMenu();

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern bool AppendMenuW(nint hMenu, uint uFlags, nuint uIDNewItem, string? lpNewItem);

    [DllImport("user32.dll")]
    private static extern bool DestroyMenu(nint hMenu);

    [DllImport("user32.dll")]
    private static extern bool GetCursorPos(out POINT lpPoint);

    [DllImport("user32.dll")]
    private static extern bool SetForegroundWindow(nint hWnd);

    [DllImport("user32.dll")]
    private static extern int TrackPopupMenuEx(nint hMenu, uint uFlags, int x, int y, nint hwnd, nint lptpm);

    private readonly WndProcDelegate _wndProc;
    private readonly uint _taskbarCreatedMsg;
    private readonly Action _onShowAll;
    private readonly Action _onHideAll;
    private readonly Action _onToggleIcons;
    private readonly Action _onTogglePeek;
    private readonly Action _onTidyDesktop;
    private readonly Action _onNewBox;
    private readonly Action _onExit;

    private nint _hwnd;
    private nint _icon;
    private bool _ownsIcon;
    private bool _disposed;

    public nint Hwnd => _hwnd;

    public Win32TrayIcon(
        Action onShowAll,
        Action onHideAll,
        Action onToggleIcons,
        Action onTogglePeek,
        Action onTidyDesktop,
        Action onNewBox,
        Action onExit)
    {
        _onShowAll = onShowAll;
        _onHideAll = onHideAll;
        _onToggleIcons = onToggleIcons;
        _onTogglePeek = onTogglePeek;
        _onTidyDesktop = onTidyDesktop;
        _onNewBox = onNewBox;
        _onExit = onExit;

        _wndProc = WndProc;
        _taskbarCreatedMsg = RegisterWindowMessageW("TaskbarCreated");

        var hInst = GetModuleHandleW(null);
        var cls = new WNDCLASSEXW
        {
            cbSize = (uint)Marshal.SizeOf<WNDCLASSEXW>(),
            lpfnWndProc = _wndProc,
            hInstance = hInst,
            lpszClassName = "DesktopBox.WinUI.TrayHost"
        };
        _ = RegisterClassExW(ref cls);

        _hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            "DesktopBox.WinUI.TrayHost",
            string.Empty,
            WS_POPUP,
            0, 0, 0, 0,
            nint.Zero, nint.Zero, hInst, nint.Zero);

        _icon = LoadAppIcon();
        RegisterIcon();
        if (_hwnd != nint.Zero)
            Win32DesktopHost.RegisterPeekHotkey(_hwnd);
    }

    private nint LoadAppIcon()
    {
        var icoPath = Path.Combine(AppContext.BaseDirectory, "desktopbox.ico");
        if (File.Exists(icoPath))
        {
            var h = LoadImageW(nint.Zero, icoPath, IMAGE_ICON, 0, 0, LR_LOADFROMFILE | LR_DEFAULTSIZE);
            if (h != nint.Zero)
            {
                _ownsIcon = true;
                return h;
            }
        }
        return LoadIconW(nint.Zero, IDI_APPLICATION);
    }

    private void RegisterIcon()
    {
        if (_hwnd == nint.Zero) return;
        var data = BuildIconData();
        if (Shell_NotifyIconW(NIM_ADD, ref data) || Shell_NotifyIconW(NIM_MODIFY, ref data))
        {
            data.uVersion = NOTIFYICON_VERSION_4;
            _ = Shell_NotifyIconW(NIM_SETVERSION, ref data);
        }
    }

    private NOTIFYICONDATAW BuildIconData() => new()
    {
        cbSize = (uint)Marshal.SizeOf<NOTIFYICONDATAW>(),
        hWnd = _hwnd,
        uID = 1,
        uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
        uCallbackMessage = WM_TRAY,
        hIcon = _icon,
        szTip = "DesktopBox WinUI — 双击显示，右键管理",
        szInfo = string.Empty,
        szInfoTitle = string.Empty
    };

    private nint WndProc(nint hWnd, uint msg, nint wParam, nint lParam)
    {
        if (_taskbarCreatedMsg != 0 && msg == _taskbarCreatedMsg)
        {
            RegisterIcon();
            return nint.Zero;
        }
        if (msg == Win32DesktopHost.WM_HOTKEY && wParam == Win32DesktopHost.PEEK_HOTKEY_ID)
        {
            _onTogglePeek();
            return nint.Zero;
        }
        if (msg == WM_TRAY)
        {
            uint action = (uint)lParam.ToInt64() & 0xFFFF;
            if (action == NIN_SELECT || action == WM_LBUTTONDBLCLK)
            {
                _onShowAll();
            }
            else if (action == WM_CONTEXTMENU || action == WM_RBUTTONUP)
            {
                ShowContextMenu();
            }
            return nint.Zero;
        }
        return DefWindowProcW(hWnd, msg, wParam, lParam);
    }

    private void ShowContextMenu()
    {
        var menu = CreatePopupMenu();
        if (menu == nint.Zero) return;
        try
        {
            AppendMenuW(menu, MF_STRING, CMD_SHOW, "显示全部盒子");
            AppendMenuW(menu, MF_STRING, CMD_HIDE, "隐藏全部盒子");
            AppendMenuW(menu, MF_SEPARATOR, 0, null);
            AppendMenuW(menu, MF_STRING, CMD_TOGGLE_ICONS, "隐藏 / 显示桌面图标");
            AppendMenuW(menu, MF_STRING, CMD_TOGGLE_PEEK, "临时置顶 (Ctrl+Alt+D)");
            AppendMenuW(menu, MF_SEPARATOR, 0, null);
            AppendMenuW(menu, MF_STRING, CMD_TIDY, "一键整理桌面");
            AppendMenuW(menu, MF_STRING, CMD_NEW_BOX, "新建盒子");
            AppendMenuW(menu, MF_SEPARATOR, 0, null);
            AppendMenuW(menu, MF_STRING, CMD_EXIT, "保存并退出");

            GetCursorPos(out var pt);
            SetForegroundWindow(_hwnd);
            int cmd = TrackPopupMenuEx(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.X, pt.Y, _hwnd, nint.Zero);
            PostMessageW(_hwnd, WM_NULL, nint.Zero, nint.Zero);

            switch (cmd)
            {
                case CMD_SHOW: _onShowAll(); break;
                case CMD_HIDE: _onHideAll(); break;
                case CMD_TOGGLE_ICONS: _onToggleIcons(); break;
                case CMD_TOGGLE_PEEK: _onTogglePeek(); break;
                case CMD_TIDY: _onTidyDesktop(); break;
                case CMD_NEW_BOX: _onNewBox(); break;
                case CMD_EXIT: _onExit(); break;
            }
        }
        finally
        {
            DestroyMenu(menu);
        }
    }

    public void Dispose()
    {
        if (_disposed) return;
        _disposed = true;
        if (_hwnd != nint.Zero)
        {
            Win32DesktopHost.UnregisterPeekHotkey(_hwnd);
            var data = BuildIconData();
            _ = Shell_NotifyIconW(NIM_DELETE, ref data);
            DestroyWindow(_hwnd);
            _hwnd = nint.Zero;
        }
        if (_ownsIcon && _icon != nint.Zero)
        {
            DestroyIcon(_icon);
            _icon = nint.Zero;
        }
    }
}
