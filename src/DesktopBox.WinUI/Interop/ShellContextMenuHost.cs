using System.Diagnostics;
using System.Runtime.InteropServices;
using Microsoft.UI.Dispatching;

namespace DesktopBox.WinUI.Interop;

public enum FileContextActionKind
{
    None,
    RemoveFromBox,
    OpenLocation,
    CopyPath
}

/// <summary>
/// Hosts native Windows Shell IContextMenu/2/3 on a dedicated STA thread,
/// forwarding menu messages to avoid owner-draw crashes and appending
/// DesktopBox reference actions (Open Location, Copy Path, Remove From Box).
/// </summary>
public static class ShellContextMenuHost
{
    private const uint TPM_LEFTALIGN = 0x0000;
    private const uint TPM_RETURNCMD = 0x0100;
    private const uint TPM_RIGHTBUTTON = 0x0002;
    private const uint MF_SEPARATOR = 0x0800;
    private const uint MF_STRING = 0x0000;
    private const uint CMIC_MASK_UNICODE = 0x00004000;
    private const int SW_SHOWNORMAL = 1;
    private const uint CMF_NORMAL = 0x00000000;
    private const uint WS_POPUP = 0x80000000;
    private const uint WS_EX_TOOLWINDOW = 0x00000080;

    private const uint CMD_FIRST = 1;
    private const uint CMD_LAST = 0x6FFF;
    private const uint ID_CMD_REMOVE = 0x7000;
    private const uint ID_CMD_OPEN_LOC = 0x7001;
    private const uint ID_CMD_COPY_PATH = 0x7002;
    private const uint ID_CMD_OPEN_FALLBACK = 0x7003;

    private static int s_active;
    private static readonly WndProcDelegate s_hookProc = StaticHookWndProc;
    private static int s_hookClassRegistered;
    [ThreadStatic] private static IContextMenu2? t_cm2;
    [ThreadStatic] private static IContextMenu3? t_cm3;

    private static nint StaticHookWndProc(nint hwnd, uint msg, nint wp, nint lp)
    {
        if (t_cm3 is not null && t_cm3.HandleMenuMsg2(msg, wp, lp, out var res) >= 0)
            return res;
        if (t_cm2 is not null && t_cm2.HandleMenuMsg(msg, wp, lp) >= 0)
            return nint.Zero;
        return DefWindowProcW(hwnd, msg, wp, lp);
    }

    [ComImport, Guid("000214E6-0000-0000-C000-000000000046"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IShellFolder
    {
        [PreserveSig] int ParseDisplayName(nint hwnd, nint pbc, [MarshalAs(UnmanagedType.LPWStr)] string pszDisplayName, out uint pchEaten, out nint ppidl, ref uint pdwAttributes);
        [PreserveSig] int EnumObjects(nint hwnd, uint grfFlags, out nint ppenumIDList);
        [PreserveSig] int BindToObject(nint pidl, nint pbc, ref Guid riid, out nint ppv);
        [PreserveSig] int BindToStorage(nint pidl, nint pbc, ref Guid riid, out nint ppv);
        [PreserveSig] int CompareIDs(nint lParam, nint pidl1, nint pidl2);
        [PreserveSig] int CreateViewObject(nint hwndOwner, ref Guid riid, out nint ppv);
        [PreserveSig] int GetAttributesOf(uint cidl, [MarshalAs(UnmanagedType.LPArray)] nint[] apidl, ref uint rgfInOut);
        [PreserveSig] int GetUIObjectOf(nint hwndOwner, uint cidl, [MarshalAs(UnmanagedType.LPArray)] nint[] apidl, ref Guid riid, nint rgfReserved, [MarshalAs(UnmanagedType.IUnknown)] out object ppv);
        [PreserveSig] int GetDisplayNameOf(nint pidl, uint uFlags, nint pName);
        [PreserveSig] int SetNameOf(nint hwnd, nint pidl, [MarshalAs(UnmanagedType.LPWStr)] string pszName, uint uFlags, out nint ppidlOut);
    }

    [ComImport, Guid("000214E4-0000-0000-C000-000000000046"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IContextMenu
    {
        [PreserveSig] int QueryContextMenu(nint hmenu, uint indexMenu, uint idCmdFirst, uint idCmdLast, uint uFlags);
        [PreserveSig] int InvokeCommand(ref CMINVOKECOMMANDINFOEX pici);
        [PreserveSig] int GetCommandString(nuint idCmd, uint uType, nint pReserved, nint pszName, uint cchMax);
    }

    [ComImport, Guid("000214F4-0000-0000-C000-000000000046"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IContextMenu2
    {
        [PreserveSig] int QueryContextMenu(nint hmenu, uint indexMenu, uint idCmdFirst, uint idCmdLast, uint uFlags);
        [PreserveSig] int InvokeCommand(ref CMINVOKECOMMANDINFOEX pici);
        [PreserveSig] int GetCommandString(nuint idCmd, uint uType, nint pReserved, nint pszName, uint cchMax);
        [PreserveSig] int HandleMenuMsg(uint uMsg, nint wParam, nint lParam);
    }

    [ComImport, Guid("BCFCE0A0-EC17-11D0-8D10-00A0C90F2719"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IContextMenu3
    {
        [PreserveSig] int QueryContextMenu(nint hmenu, uint indexMenu, uint idCmdFirst, uint idCmdLast, uint uFlags);
        [PreserveSig] int InvokeCommand(ref CMINVOKECOMMANDINFOEX pici);
        [PreserveSig] int GetCommandString(nuint idCmd, uint uType, nint pReserved, nint pszName, uint cchMax);
        [PreserveSig] int HandleMenuMsg(uint uMsg, nint wParam, nint lParam);
        [PreserveSig] int HandleMenuMsg2(uint uMsg, nint wParam, nint lParam, out nint plResult);
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct CMINVOKECOMMANDINFOEX
    {
        public int cbSize;
        public uint fMask;
        public nint hwnd;
        public nint lpVerb;
        public string? lpParameters;
        public string? lpDirectory;
        public int nShow;
        public uint dwHotKey;
        public nint hIcon;
        public string? lpTitle;
        public nint lpVerbW;
        public string? lpParametersW;
        public string? lpDirectoryW;
        public string? lpTitleW;
        public POINT ptInvoke;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct POINT
    {
        public int X;
        public int Y;
    }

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

    [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
    private static extern int SHParseDisplayName(string pszName, nint pbc, out nint ppidl, uint sfgaoIn, out uint psfgaoOut);

    [DllImport("shell32.dll")]
    private static extern int SHBindToParent(nint pidl, ref Guid riid, [MarshalAs(UnmanagedType.IUnknown)] out object ppv, out nint ppidlLast);

    [DllImport("ole32.dll")]
    private static extern void CoTaskMemFree(nint pv);

    [DllImport("user32.dll")]
    private static extern nint CreatePopupMenu();

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern bool AppendMenuW(nint hMenu, uint uFlags, nuint uIDNewItem, string? lpNewItem);

    [DllImport("user32.dll")]
    private static extern bool DestroyMenu(nint hMenu);

    [DllImport("user32.dll")]
    private static extern uint TrackPopupMenuEx(nint hmenu, uint fuFlags, int x, int y, nint hwnd, nint lptpm);

    [DllImport("user32.dll")]
    private static extern bool SetForegroundWindow(nint hWnd);

    [DllImport("user32.dll")]
    public static extern bool GetCursorPos(out POINT lpPoint);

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

    public static void ShowAsync(string targetPath, int selectedCount, DispatcherQueue dispatcher, Action<FileContextActionKind> onAction)
    {
        if (Interlocked.CompareExchange(ref s_active, 1, 0) != 0)
            return;

        GetCursorPos(out var pt);
        var thread = new Thread(() =>
        {
            var action = FileContextActionKind.None;
            try
            {
                action = ShowCore(targetPath, selectedCount, pt);
            }
            catch
            {
                // Keep UI resilient if Shell extension throws.
            }
            finally
            {
                Interlocked.Exchange(ref s_active, 0);
                dispatcher.TryEnqueue(() => onAction(action));
            }
        });
        thread.IsBackground = true;
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
    }

    private static FileContextActionKind ShowCore(string targetPath, int selectedCount, POINT pt)
    {
        var trimmed = targetPath.Trim();
        object? parentObj = null;
        object? cmObj = null;
        nint pidl = nint.Zero;
        nint hookHwnd = nint.Zero;
        t_cm2 = null;
        t_cm3 = null;

        try
        {
            var hInst = GetModuleHandleW(null);
            if (Interlocked.CompareExchange(ref s_hookClassRegistered, 1, 0) == 0)
            {
                var wc = new WNDCLASSEXW
                {
                    cbSize = (uint)Marshal.SizeOf<WNDCLASSEXW>(),
                    lpfnWndProc = s_hookProc,
                    hInstance = hInst,
                    lpszClassName = "DesktopBox.WinUI.ShellMenuHook"
                };
                _ = RegisterClassExW(ref wc);
            }
            hookHwnd = CreateWindowExW(WS_EX_TOOLWINDOW, "DesktopBox.WinUI.ShellMenuHook", string.Empty, WS_POPUP, -32000, -32000, 0, 0, nint.Zero, nint.Zero, hInst, nint.Zero);

            var hMenu = CreatePopupMenu();
            if (hMenu == nint.Zero) return FileContextActionKind.None;

            try
            {
                IContextMenu? cm = null;
                if (!string.IsNullOrEmpty(trimmed) &&
                    !trimmed.StartsWith("http://", StringComparison.OrdinalIgnoreCase) &&
                    !trimmed.StartsWith("https://", StringComparison.OrdinalIgnoreCase))
                {
                    if (SHParseDisplayName(trimmed, nint.Zero, out pidl, 0, out _) == 0 && pidl != nint.Zero)
                    {
                        var sfIid = typeof(IShellFolder).GUID;
                        if (SHBindToParent(pidl, ref sfIid, out parentObj, out var childPidl) == 0 &&
                            parentObj is IShellFolder parent && childPidl != nint.Zero)
                        {
                            var cmIid = typeof(IContextMenu).GUID;
                            parent.GetUIObjectOf(nint.Zero, 1, new[] { childPidl }, ref cmIid, nint.Zero, out cmObj);
                            if (cmObj is IContextMenu ctx)
                            {
                                if (ctx.QueryContextMenu(hMenu, 0, CMD_FIRST, CMD_LAST, CMF_NORMAL) >= 0)
                                {
                                    cm = ctx;
                                    t_cm2 = cmObj as IContextMenu2;
                                    t_cm3 = cmObj as IContextMenu3;
                                }
                            }
                        }
                    }
                }

                if (cm is not null)
                    AppendMenuW(hMenu, MF_SEPARATOR, 0, null);
                else if (!string.IsNullOrEmpty(trimmed))
                    AppendMenuW(hMenu, MF_STRING, ID_CMD_OPEN_FALLBACK, "打开");

                if (!string.IsNullOrEmpty(trimmed) && !trimmed.StartsWith("::", StringComparison.Ordinal) &&
                    (File.Exists(trimmed) || Directory.Exists(trimmed)))
                {
                    AppendMenuW(hMenu, MF_STRING, ID_CMD_OPEN_LOC, "打开所在位置");
                }
                if (!string.IsNullOrEmpty(trimmed))
                    AppendMenuW(hMenu, MF_STRING, ID_CMD_COPY_PATH, "复制路径");

                string removeLabel = selectedCount > 1
                    ? $"从盒子移除所选 {selectedCount} 项引用"
                    : "从盒子移除引用";
                AppendMenuW(hMenu, MF_STRING, ID_CMD_REMOVE, removeLabel);

                if (hookHwnd != nint.Zero)
                    SetForegroundWindow(hookHwnd);

                uint cmd = TrackPopupMenuEx(hMenu, TPM_RETURNCMD | TPM_LEFTALIGN | TPM_RIGHTBUTTON, pt.X, pt.Y, hookHwnd, nint.Zero);
                if (cmd == 0) return FileContextActionKind.None;
                if (cmd == ID_CMD_REMOVE) return FileContextActionKind.RemoveFromBox;
                if (cmd == ID_CMD_OPEN_LOC) return FileContextActionKind.OpenLocation;
                if (cmd == ID_CMD_COPY_PATH) return FileContextActionKind.CopyPath;
                if (cmd == ID_CMD_OPEN_FALLBACK)
                {
                    Win32DesktopHost.OpenTarget(trimmed);
                    return FileContextActionKind.None;
                }

                if (cm is not null && cmd >= CMD_FIRST && cmd <= CMD_LAST)
                {
                    var verb = (nint)(cmd - CMD_FIRST);
                    var info = new CMINVOKECOMMANDINFOEX
                    {
                        cbSize = Marshal.SizeOf<CMINVOKECOMMANDINFOEX>(),
                        fMask = CMIC_MASK_UNICODE,
                        hwnd = hookHwnd,
                        lpVerb = verb,
                        lpVerbW = verb,
                        nShow = SW_SHOWNORMAL
                    };
                    _ = cm.InvokeCommand(ref info);
                }
                return FileContextActionKind.None;
            }
            finally
            {
                DestroyMenu(hMenu);
            }
        }
        finally
        {
            t_cm2 = null;
            t_cm3 = null;
            if (hookHwnd != nint.Zero) DestroyWindow(hookHwnd);
            // Never CoTaskMemFree childPidl separately; it points inside pidl.
            if (cmObj is not null) Marshal.ReleaseComObject(cmObj);
            if (parentObj is not null) Marshal.ReleaseComObject(parentObj);
            if (pidl != nint.Zero) CoTaskMemFree(pidl);
        }
    }

    public static void OpenInExplorer(string path)
    {
        if (string.IsNullOrWhiteSpace(path)) return;
        Process.Start(new ProcessStartInfo
        {
            FileName = "explorer.exe",
            Arguments = $"/select,\"{path.Replace("\"", "")}\"",
            UseShellExecute = true
        });
    }
}
