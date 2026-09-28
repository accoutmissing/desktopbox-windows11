using System.Drawing;
using System.Drawing.Drawing2D;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Effects;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using Microsoft.Win32;

namespace DesktopBox.Services;

/// <summary>
/// 从 Windows 当前壁纸构建整张虚拟桌面，并只在缓存生成时执行一次高斯模糊。
/// 盒子移动/缩放只裁切预模糊缓存，不会截到前台窗口，也不产生实时模糊开销。
/// </summary>
public static class DesktopBackdropCache
{
    private const int SpiGetDesktopWallpaper = 0x0073;
    // 磨砂背景不需要保存原始像素；1/4 分辨率可将多显示器缓存内存降低约 94%。
    private const double CacheScale = 0.25;
    private static readonly object Sync = new();
    private static BitmapSource? _blurredDesktop;
    private static Dispatcher? _dispatcher;
    private static int _originX;
    private static int _originY;
    private static int _refreshScheduled;
    private static bool _initialized;

    public static event EventHandler? Changed;

    public static void Initialize()
    {
        if (_initialized) return;
        _initialized = true;
        _dispatcher = Application.Current?.Dispatcher ?? Dispatcher.CurrentDispatcher;
        CaptureWallpaper();
        ScheduleTransientBufferCollection();
        SystemEvents.DisplaySettingsChanged += OnDesktopEnvironmentChanged;
        SystemEvents.UserPreferenceChanged += OnUserPreferenceChanged;
    }

    public static void Release()
    {
        if (!_initialized) return;
        _initialized = false;
        SystemEvents.DisplaySettingsChanged -= OnDesktopEnvironmentChanged;
        SystemEvents.UserPreferenceChanged -= OnUserPreferenceChanged;
        lock (Sync)
        {
            _blurredDesktop = null;
        }
    }

    private static void OnDesktopEnvironmentChanged(object? sender, EventArgs e) => ScheduleRefresh();

    private static void OnUserPreferenceChanged(object sender, UserPreferenceChangedEventArgs e)
    {
        if (e.Category is UserPreferenceCategory.Desktop or UserPreferenceCategory.General)
            ScheduleRefresh();
    }

    private static void ScheduleRefresh()
    {
        var dispatcher = _dispatcher;
        if (dispatcher is null || dispatcher.HasShutdownStarted || Interlocked.Exchange(ref _refreshScheduled, 1) != 0)
            return;

        dispatcher.BeginInvoke(DispatcherPriority.Background, new Action(() =>
        {
            try
            {
                if (!_initialized) return;
                CaptureWallpaper();
                ScheduleTransientBufferCollection();
                Changed?.Invoke(null, EventArgs.Empty);
            }
            catch (Exception ex)
            {
                App.LogError(ex, "DesktopBackdropCache.Refresh");
            }
            finally
            {
                Interlocked.Exchange(ref _refreshScheduled, 0);
            }
        }));
    }

    /// <summary>
    /// 壁纸合成和预模糊会留下短生命周期的大型 WPF/GDI 包装对象。只安排一次非阻塞后台回收，
    /// 不采用旧版“两次阻塞 + 压缩”的方式，避免启动停顿，同时让临时渲染表面及时归还。
    /// </summary>
    private static void ScheduleTransientBufferCollection()
    {
        var dispatcher = _dispatcher;
        if (dispatcher is null || dispatcher.HasShutdownStarted) return;
        dispatcher.BeginInvoke(DispatcherPriority.ContextIdle, new Action(() =>
        {
            if (_initialized)
                GC.Collect(GC.MaxGeneration, GCCollectionMode.Forced, blocking: false, compacting: false);
        }));
    }

    private static void CaptureWallpaper()
    {
        var bounds = System.Windows.Forms.SystemInformation.VirtualScreen;
        var cacheWidth = Math.Max(1, (int)Math.Ceiling(bounds.Width * CacheScale));
        var cacheHeight = Math.Max(1, (int)Math.Ceiling(bounds.Height * CacheScale));
        using var bitmap = new Bitmap(cacheWidth, cacheHeight, System.Drawing.Imaging.PixelFormat.Format32bppPArgb);
        using (var graphics = Graphics.FromImage(bitmap))
        {
            graphics.CompositingQuality = CompositingQuality.HighQuality;
            graphics.InterpolationMode = InterpolationMode.HighQualityBicubic;
            graphics.PixelOffsetMode = PixelOffsetMode.HighQuality;

            var rendered = TryRenderDesktopWallpaper(graphics, bounds, cacheWidth, cacheHeight);
            if (!rendered)
            {
                graphics.Clear(System.Drawing.Color.FromArgb(32, 32, 32));
                var fallback = GetLegacyWallpaperPath();
                if (!string.IsNullOrWhiteSpace(fallback) && File.Exists(fallback))
                    DrawWallpaper(graphics, fallback, new Rectangle(0, 0, cacheWidth, cacheHeight), WallpaperPosition.Fill, CacheScale);
            }
        }

        var source = ToBitmapSource(bitmap);
        var blurred = PreBlur(source);
        lock (Sync)
        {
            _blurredDesktop = blurred;
            _originX = bounds.Left;
            _originY = bounds.Top;
        }
    }

    private static bool TryRenderDesktopWallpaper(Graphics graphics, Rectangle virtualBounds, int cacheWidth, int cacheHeight)
    {
        IDesktopWallpaper? desktop = null;
        try
        {
            desktop = (IDesktopWallpaper)new DesktopWallpaperClass();
            desktop.GetBackgroundColor(out var colorRef);
            graphics.Clear(ColorFromColorRef(colorRef));
            desktop.GetPosition(out var position);
            desktop.GetMonitorDevicePathCount(out var count);
            if (count == 0) return false;

            if (position == WallpaperPosition.Span)
            {
                desktop.GetMonitorDevicePathAt(0, out var firstMonitor);
                desktop.GetWallpaper(firstMonitor, out var spanPath);
                if (File.Exists(spanPath))
                    DrawWallpaper(graphics, spanPath, new Rectangle(0, 0, cacheWidth, cacheHeight), position, CacheScale);
                return File.Exists(spanPath);
            }

            var renderedAny = false;
            for (uint i = 0; i < count; i++)
            {
                desktop.GetMonitorDevicePathAt(i, out var monitorId);
                desktop.GetMonitorRECT(monitorId, out var monitorRect);
                desktop.GetWallpaper(monitorId, out var wallpaperPath);
                if (!File.Exists(wallpaperPath)) continue;

                var destination = new Rectangle(
                    (int)Math.Round((monitorRect.Left - virtualBounds.Left) * CacheScale),
                    (int)Math.Round((monitorRect.Top - virtualBounds.Top) * CacheScale),
                    Math.Max(1, (int)Math.Round((monitorRect.Right - monitorRect.Left) * CacheScale)),
                    Math.Max(1, (int)Math.Round((monitorRect.Bottom - monitorRect.Top) * CacheScale)));
                DrawWallpaper(graphics, wallpaperPath, destination, position, CacheScale);
                renderedAny = true;
            }
            return renderedAny;
        }
        catch
        {
            return false;
        }
        finally
        {
            if (desktop is not null && Marshal.IsComObject(desktop))
                Marshal.FinalReleaseComObject(desktop);
        }
    }

    private static void DrawWallpaper(Graphics graphics, string path, Rectangle destination, WallpaperPosition position, double renderScale)
    {
        using var image = System.Drawing.Image.FromFile(path);
        using var previousClip = graphics.Clip.Clone();
        graphics.SetClip(destination);
        try
        {
            if (position == WallpaperPosition.Tile)
            {
                var tileWidth = Math.Max(1, (int)Math.Round(image.Width * renderScale));
                var tileHeight = Math.Max(1, (int)Math.Round(image.Height * renderScale));
                for (var y = destination.Top; y < destination.Bottom; y += tileHeight)
                for (var x = destination.Left; x < destination.Right; x += tileWidth)
                    graphics.DrawImage(image, new Rectangle(x, y, tileWidth, tileHeight));
                return;
            }

            RectangleF target;
            if (position is WallpaperPosition.Stretch or WallpaperPosition.Span)
            {
                target = destination;
            }
            else if (position == WallpaperPosition.Center)
            {
                target = new RectangleF(
                    destination.Left + (destination.Width - image.Width * (float)renderScale) / 2f,
                    destination.Top + (destination.Height - image.Height * (float)renderScale) / 2f,
                    image.Width * (float)renderScale,
                    image.Height * (float)renderScale);
            }
            else
            {
                var scaleX = destination.Width / (float)image.Width;
                var scaleY = destination.Height / (float)image.Height;
                var scale = position == WallpaperPosition.Fit ? Math.Min(scaleX, scaleY) : Math.Max(scaleX, scaleY);
                var width = image.Width * scale;
                var height = image.Height * scale;
                target = new RectangleF(
                    destination.Left + (destination.Width - width) / 2f,
                    destination.Top + (destination.Height - height) / 2f,
                    width,
                    height);
            }
            graphics.DrawImage(image, target);
        }
        finally
        {
            graphics.Clip = previousClip;
        }
    }

    private static BitmapSource PreBlur(BitmapSource source)
    {
        var image = new System.Windows.Controls.Image
        {
            Source = source,
            Width = source.PixelWidth,
            Height = source.PixelHeight,
            Stretch = Stretch.Fill,
            Effect = new BlurEffect
            {
                Radius = 7,
                KernelType = KernelType.Gaussian,
                RenderingBias = RenderingBias.Performance
            }
        };
        image.Measure(new System.Windows.Size(source.PixelWidth, source.PixelHeight));
        image.Arrange(new Rect(0, 0, source.PixelWidth, source.PixelHeight));
        var target = new RenderTargetBitmap(source.PixelWidth, source.PixelHeight, 96, 96, PixelFormats.Pbgra32);
        target.Render(image);
        target.Freeze();
        return target;
    }

    public static BitmapSource? GetRegion(int screenX, int screenY, int width, int height)
    {
        lock (Sync)
        {
            if (_blurredDesktop is null || width <= 0 || height <= 0)
                return null;

            var requestedX = (int)Math.Floor((screenX - _originX) * CacheScale);
            var requestedY = (int)Math.Floor((screenY - _originY) * CacheScale);
            var requestedWidth = Math.Max(1, (int)Math.Ceiling(width * CacheScale));
            var requestedHeight = Math.Max(1, (int)Math.Ceiling(height * CacheScale));

            // 绝大多数盒子都完全位于虚拟桌面内；直接返回冻结的 CroppedBitmap，
            // 不创建 DrawingVisual/RenderTargetBitmap，也不复制像素。
            if (requestedX >= 0 && requestedY >= 0 &&
                requestedX + requestedWidth <= _blurredDesktop.PixelWidth &&
                requestedY + requestedHeight <= _blurredDesktop.PixelHeight)
            {
                var directCrop = new CroppedBitmap(
                    _blurredDesktop,
                    new Int32Rect(requestedX, requestedY, requestedWidth, requestedHeight));
                directCrop.Freeze();
                return directCrop;
            }

            var sourceX = Math.Max(0, requestedX);
            var sourceY = Math.Max(0, requestedY);
            var sourceWidth = Math.Max(0, Math.Min(requestedWidth, _blurredDesktop.PixelWidth - sourceX));
            var sourceHeight = Math.Max(0, Math.Min(requestedHeight, _blurredDesktop.PixelHeight - sourceY));
            if (sourceWidth <= 0 || sourceHeight <= 0)
                return null;

            var crop = new CroppedBitmap(_blurredDesktop, new Int32Rect(sourceX, sourceY, sourceWidth, sourceHeight));
            var visual = new DrawingVisual();
            using (var context = visual.RenderOpen())
            {
                var offsetX = Math.Max(0, -requestedX);
                var offsetY = Math.Max(0, -requestedY);
                context.DrawImage(crop, new Rect(offsetX, offsetY, sourceWidth, sourceHeight));
            }
            var padded = new RenderTargetBitmap(requestedWidth, requestedHeight, 96, 96, PixelFormats.Pbgra32);
            padded.Render(visual);
            padded.Freeze();
            return padded;
        }
    }

    private static BitmapSource ToBitmapSource(Bitmap bitmap)
    {
        var hBitmap = bitmap.GetHbitmap();
        try
        {
            var source = Imaging.CreateBitmapSourceFromHBitmap(
                hBitmap, IntPtr.Zero, Int32Rect.Empty, BitmapSizeOptions.FromEmptyOptions());
            source.Freeze();
            return source;
        }
        finally
        {
            Native.Gdi32.DeleteObject(hBitmap);
        }
    }

    private static string? GetLegacyWallpaperPath()
    {
        var buffer = new StringBuilder(1024);
        return SystemParametersInfo(SpiGetDesktopWallpaper, buffer.Capacity, buffer, 0) ? buffer.ToString() : null;
    }

    private static System.Drawing.Color ColorFromColorRef(uint value) =>
        System.Drawing.Color.FromArgb((int)(value & 0xFF), (int)((value >> 8) & 0xFF), (int)((value >> 16) & 0xFF));

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern bool SystemParametersInfo(int action, int parameter, StringBuilder value, int flags);

    private enum WallpaperPosition { Center, Tile, Stretch, Fit, Fill, Span }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeRect
    {
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    [ComImport]
    [Guid("C2CF3110-460E-4FC1-B9D0-8A1C0C9CC4BD")]
    private class DesktopWallpaperClass { }

    [ComImport]
    [Guid("B92B56A9-8B55-4E14-9A89-0199BBB6F93B")]
    [InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IDesktopWallpaper
    {
        void SetWallpaper([MarshalAs(UnmanagedType.LPWStr)] string monitorId, [MarshalAs(UnmanagedType.LPWStr)] string wallpaper);
        void GetWallpaper([MarshalAs(UnmanagedType.LPWStr)] string monitorId, [MarshalAs(UnmanagedType.LPWStr)] out string wallpaper);
        void GetMonitorDevicePathAt(uint monitorIndex, [MarshalAs(UnmanagedType.LPWStr)] out string monitorId);
        void GetMonitorDevicePathCount(out uint count);
        void GetMonitorRECT([MarshalAs(UnmanagedType.LPWStr)] string monitorId, out NativeRect displayRect);
        void SetBackgroundColor(uint color);
        void GetBackgroundColor(out uint color);
        void SetPosition(WallpaperPosition position);
        void GetPosition(out WallpaperPosition position);
    }
}
