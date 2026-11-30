using System.Runtime.InteropServices;
using System.Runtime.InteropServices.WindowsRuntime;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Graphics.Imaging;

namespace DesktopBox.WinUI.Interop;

/// <summary>
/// Extracts Windows Shell icons (48x48 ExtraLarge with Large fallback, including :: virtual items)
/// into WinUI 3 SoftwareBitmapSource / BitmapImage with a 256-entry FIFO cache.
/// </summary>
public static class ShellIconExtractor
{
    private const uint SHGFI_ICON = 0x000000100;
    private const uint SHGFI_LARGEICON = 0x000000000;
    private const uint SHGFI_PIDL = 0x000000008;
    private const uint SHGFI_SYSICONINDEX = 0x000004000;
    private const int SHIL_EXTRALARGE = 2;
    private const uint ILD_TRANSPARENT = 0x00000001;
    private const uint BI_RGB = 0;
    private const uint DIB_RGB_COLORS = 0;
    private const int MaxCacheEntries = 256;

    private static readonly Dictionary<string, ImageSource?> s_cache = new(StringComparer.OrdinalIgnoreCase);
    private static readonly Queue<string> s_cacheOrder = new();

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct SHFILEINFOW
    {
        public nint hIcon;
        public int iIcon;
        public uint dwAttributes;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)]
        public string szDisplayName;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 80)]
        public string szTypeName;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct ICONINFO
    {
        public bool fIcon;
        public int xHotspot;
        public int yHotspot;
        public nint hbmMask;
        public nint hbmColor;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct BITMAP
    {
        public int bmType;
        public int bmWidth;
        public int bmHeight;
        public int bmWidthBytes;
        public ushort bmPlanes;
        public ushort bmBitsPixel;
        public nint bmBits;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct BITMAPINFOHEADER
    {
        public uint biSize;
        public int biWidth;
        public int biHeight;
        public ushort biPlanes;
        public ushort biBitCount;
        public uint biCompression;
        public uint biSizeImage;
        public int biXPelsPerMeter;
        public int biYPelsPerMeter;
        public uint biClrUsed;
        public uint biClrImportant;
    }

    [ComImport, Guid("46EB5926-582E-4017-9FDF-E8998DAA0950"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IImageList
    {
        [PreserveSig] int Add(nint hbmImage, nint hbmMask, out int pi);
        [PreserveSig] int ReplaceIcon(int i, nint hicon, out int pi);
        [PreserveSig] int SetOverlayImage(int iImage, int iOverlay);
        [PreserveSig] int Replace(int i, nint hbmImage, nint hbmMask);
        [PreserveSig] int AddMasked(nint hbmImage, uint crMask, out int pi);
        [PreserveSig] int Draw(nint pimldp);
        [PreserveSig] int Remove(int i);
        [PreserveSig] int GetIcon(int i, uint flags, out nint picon);
    }

    [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
    private static extern int SHParseDisplayName(string pszName, nint pbc, out nint ppidl, uint sfgaoIn, out uint psfgaoOut);

    [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
    private static extern nint SHGetFileInfoW(string pszPath, uint dwFileAttributes, ref SHFILEINFOW psfi, uint cbFileInfo, uint uFlags);

    [DllImport("shell32.dll", CharSet = CharSet.Unicode, EntryPoint = "SHGetFileInfoW")]
    private static extern nint SHGetFileInfoPidl(nint pidl, uint dwFileAttributes, ref SHFILEINFOW psfi, uint cbFileInfo, uint uFlags);

    [DllImport("shell32.dll", EntryPoint = "#727")]
    private static extern int SHGetImageList(int iImageList, ref Guid riid, [MarshalAs(UnmanagedType.Interface)] out IImageList ppv);

    [DllImport("ole32.dll")]
    private static extern void CoTaskMemFree(nint pv);

    [DllImport("user32.dll")]
    private static extern bool DestroyIcon(nint hIcon);

    [DllImport("user32.dll")]
    private static extern bool GetIconInfo(nint hIcon, out ICONINFO piconinfo);

    [DllImport("user32.dll")]
    private static extern nint GetDC(nint hWnd);

    [DllImport("user32.dll")]
    private static extern int ReleaseDC(nint hWnd, nint hDC);

    [DllImport("gdi32.dll")]
    private static extern int GetObjectW(nint hgdiobj, int cbBuffer, out BITMAP lpvObject);

    [DllImport("gdi32.dll")]
    private static extern int GetDIBits(nint hdc, nint hbm, uint start, uint cLines, [Out] byte[] lpvBits, ref BITMAPINFOHEADER lpbmi, uint usage);

    [DllImport("gdi32.dll")]
    private static extern bool DeleteObject(nint ho);

    public static async void PopulateIconAsync(string targetPath, string? cachePath, DispatcherQueue dispatcher, Action<ImageSource?> apply)
    {
        var key = $"{targetPath}|{cachePath ?? string.Empty}";
        if (s_cache.TryGetValue(key, out var cached))
        {
            apply(cached);
            return;
        }

        if (!string.IsNullOrWhiteSpace(cachePath) && File.Exists(cachePath))
        {
            try
            {
                var bmp = new BitmapImage(new Uri(cachePath));
                CacheSet(key, bmp);
                apply(bmp);
                return;
            }
            catch
            {
                // Fall back to live Shell extraction.
            }
        }

        var raw = await Task.Run(() => ExtractRawBgraPremul(targetPath));
        if (raw is null)
        {
            CacheSet(key, null);
            return;
        }

        var (width, height, bgra) = raw.Value;
        dispatcher.TryEnqueue(() =>
        {
            try
            {
                var wb = new WriteableBitmap(width, height);
                using (var stream = wb.PixelBuffer.AsStream())
                {
                    stream.Write(bgra, 0, bgra.Length);
                }
                wb.Invalidate();
                CacheSet(key, wb);
                apply(wb);
            }
            catch (Exception ex)
            {
                App.LogError("ShellIconExtractor.WriteableBitmap", ex);
            }
        });
    }

    private static void CacheSet(string key, ImageSource? value)
    {
        if (s_cache.ContainsKey(key))
        {
            s_cache[key] = value;
            return;
        }
        if (s_cache.Count >= MaxCacheEntries)
        {
            while (s_cacheOrder.Count > 0 && s_cache.Count >= MaxCacheEntries)
            {
                var old = s_cacheOrder.Dequeue();
                s_cache.Remove(old);
            }
        }
        s_cache[key] = value;
        s_cacheOrder.Enqueue(key);
    }

    private static (int width, int height, byte[] bgra)? ExtractRawBgraPremul(string targetPath)
    {
        if (string.IsNullOrWhiteSpace(targetPath)) return null;
        var trimmed = targetPath.Trim();
        if (trimmed.StartsWith("http://", StringComparison.OrdinalIgnoreCase) ||
            trimmed.StartsWith("https://", StringComparison.OrdinalIgnoreCase))
        {
            return null;
        }

        nint hIcon = nint.Zero;
        try
        {
            if (trimmed.StartsWith("::", StringComparison.Ordinal))
            {
                hIcon = ExtractVirtualHIcon(trimmed);
            }
            else if (File.Exists(trimmed) || Directory.Exists(trimmed))
            {
                hIcon = ExtractPathHIcon(trimmed);
            }

            if (hIcon == nint.Zero) return null;
            return HIconToBgraPremul(hIcon);
        }
        finally
        {
            if (hIcon != nint.Zero) DestroyIcon(hIcon);
        }
    }

    private static nint ExtractVirtualHIcon(string parsingName)
    {
        nint pidl = nint.Zero;
        try
        {
            if (SHParseDisplayName(parsingName, nint.Zero, out pidl, 0, out _) != 0 || pidl == nint.Zero)
                return nint.Zero;

            var sfi = new SHFILEINFOW();
            if (SHGetFileInfoPidl(pidl, 0, ref sfi, (uint)Marshal.SizeOf<SHFILEINFOW>(), SHGFI_PIDL | SHGFI_SYSICONINDEX) != nint.Zero)
            {
                var fromList = GetImageListIcon(sfi.iIcon);
                if (fromList != nint.Zero) return fromList;
            }

            sfi = new SHFILEINFOW();
            if (SHGetFileInfoPidl(pidl, 0, ref sfi, (uint)Marshal.SizeOf<SHFILEINFOW>(), SHGFI_PIDL | SHGFI_ICON | SHGFI_LARGEICON) != nint.Zero)
                return sfi.hIcon;

            return nint.Zero;
        }
        finally
        {
            if (pidl != nint.Zero) CoTaskMemFree(pidl);
        }
    }

    private static nint ExtractPathHIcon(string path)
    {
        var sfi = new SHFILEINFOW();
        if (SHGetFileInfoW(path, 0, ref sfi, (uint)Marshal.SizeOf<SHFILEINFOW>(), SHGFI_SYSICONINDEX) != nint.Zero)
        {
            var fromList = GetImageListIcon(sfi.iIcon);
            if (fromList != nint.Zero) return fromList;
        }

        sfi = new SHFILEINFOW();
        if (SHGetFileInfoW(path, 0, ref sfi, (uint)Marshal.SizeOf<SHFILEINFOW>(), SHGFI_ICON | SHGFI_LARGEICON) != nint.Zero)
            return sfi.hIcon;

        return nint.Zero;
    }

    private static nint GetImageListIcon(int index)
    {
        IImageList? list = null;
        try
        {
            Guid iid = typeof(IImageList).GUID;
            if (SHGetImageList(SHIL_EXTRALARGE, ref iid, out list) >= 0 && list is not null)
            {
                if (list.GetIcon(index, ILD_TRANSPARENT, out var hIcon) >= 0)
                    return hIcon;
            }
            return nint.Zero;
        }
        finally
        {
            if (list is not null) Marshal.ReleaseComObject(list);
        }
    }

    private static (int width, int height, byte[] bgra)? HIconToBgraPremul(nint hIcon)
    {
        if (!GetIconInfo(hIcon, out var info)) return null;
        nint hdc = nint.Zero;
        try
        {
            hdc = GetDC(nint.Zero);
            if (hdc == nint.Zero) return null;

            if (info.hbmColor != nint.Zero)
            {
                if (GetObjectW(info.hbmColor, Marshal.SizeOf<BITMAP>(), out var bm) <= 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0)
                    return null;

                int w = bm.bmWidth;
                int h = bm.bmHeight;
                var pixels = ReadDibBgra(hdc, info.hbmColor, w, h);
                if (pixels is null) return null;

                bool allZeroAlpha = true;
                for (int i = 3; i < pixels.Length; i += 4)
                {
                    if (pixels[i] != 0) { allZeroAlpha = false; break; }
                }

                if (allZeroAlpha && info.hbmMask != nint.Zero &&
                    GetObjectW(info.hbmMask, Marshal.SizeOf<BITMAP>(), out var mbm) > 0 &&
                    mbm.bmWidth == w && mbm.bmHeight >= h)
                {
                    var mask = ReadDibBgra(hdc, info.hbmMask, w, h);
                    if (mask is not null)
                    {
                        for (int i = 0; i < pixels.Length; i += 4)
                            pixels[i + 3] = mask[i] == 0 ? (byte)255 : (byte)0;
                    }
                }

                PremultiplyBgra(pixels);
                return (w, h, pixels);
            }

            if (info.hbmMask != nint.Zero &&
                GetObjectW(info.hbmMask, Marshal.SizeOf<BITMAP>(), out var mono) > 0 &&
                mono.bmWidth > 0 && mono.bmHeight >= 2)
            {
                int w = mono.bmWidth;
                int h = mono.bmHeight / 2;
                var mask = ReadDibBgra(hdc, info.hbmMask, w, mono.bmHeight);
                if (mask is null) return null;

                int halfBytes = w * h * 4;
                var bgra = new byte[halfBytes];
                for (int i = 0; i < halfBytes; i += 4)
                {
                    if (mask[i] == 0)
                    {
                        bgra[i] = mask[halfBytes + i];
                        bgra[i + 1] = mask[halfBytes + i + 1];
                        bgra[i + 2] = mask[halfBytes + i + 2];
                        bgra[i + 3] = 255;
                    }
                }
                return (w, h, bgra);
            }

            return null;
        }
        finally
        {
            if (hdc != nint.Zero) _ = ReleaseDC(nint.Zero, hdc);
            if (info.hbmColor != nint.Zero) _ = DeleteObject(info.hbmColor);
            if (info.hbmMask != nint.Zero) _ = DeleteObject(info.hbmMask);
        }
    }

    private static byte[]? ReadDibBgra(nint hdc, nint hbm, int width, int height)
    {
        var bmi = new BITMAPINFOHEADER
        {
            biSize = (uint)Marshal.SizeOf<BITMAPINFOHEADER>(),
            biWidth = width,
            biHeight = -height,
            biPlanes = 1,
            biBitCount = 32,
            biCompression = BI_RGB
        };
        var buffer = new byte[width * height * 4];
        int lines = GetDIBits(hdc, hbm, 0, (uint)height, buffer, ref bmi, DIB_RGB_COLORS);
        return lines > 0 ? buffer : null;
    }

    private static void PremultiplyBgra(byte[] bgra)
    {
        for (int i = 0; i < bgra.Length; i += 4)
        {
            byte a = bgra[i + 3];
            if (a == 255) continue;
            if (a == 0)
            {
                bgra[i] = 0;
                bgra[i + 1] = 0;
                bgra[i + 2] = 0;
            }
            else
            {
                bgra[i] = (byte)((bgra[i] * a + 127) / 255);
                bgra[i + 1] = (byte)((bgra[i + 1] * a + 127) / 255);
                bgra[i + 2] = (byte)((bgra[i + 2] * a + 127) / 255);
            }
        }
    }
}
