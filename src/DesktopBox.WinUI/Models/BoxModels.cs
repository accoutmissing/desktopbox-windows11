using System.ComponentModel;
using System.Runtime.CompilerServices;
using System.Text.Json.Serialization;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;

namespace DesktopBox.WinUI.Models;

public sealed class AppConfig
{
    [JsonPropertyName("boxes")]
    public List<BoxConfig> Boxes { get; set; } = new();

    [JsonPropertyName("settings")]
    public AppSettings Settings { get; set; } = new();
}

public sealed class BoxConfig
{
    [JsonPropertyName("id")]
    public string Id { get; set; } = Guid.NewGuid().ToString("N");

    [JsonPropertyName("name")]
    public string Name { get; set; } = "桌面整理";

    [JsonPropertyName("customName")]
    public string? CustomName { get; set; }

    [JsonPropertyName("key")]
    public string? Key { get; set; }

    [JsonPropertyName("x")]
    public double X { get; set; } = 100;

    [JsonPropertyName("y")]
    public double Y { get; set; } = 100;

    [JsonPropertyName("width")]
    public double Width { get; set; } = 380;

    [JsonPropertyName("height")]
    public double Height { get; set; } = 320;

    [JsonPropertyName("expandedHeight")]
    public double ExpandedHeight { get; set; } = 320;

    [JsonPropertyName("isCollapsed")]
    public bool IsCollapsed { get; set; }

    [JsonPropertyName("viewMode")]
    public int ViewMode { get; set; }

    [JsonPropertyName("items")]
    public List<BoxItemConfig> Items { get; set; } = new();

    [JsonPropertyName("tabs")]
    public List<BoxTabConfig> Tabs { get; set; } = new();

    [JsonIgnore]
    public string DisplayName => string.IsNullOrWhiteSpace(CustomName) ? Name : CustomName;

    [JsonIgnore]
    public string? PortalRoot => Key is not null && Key.StartsWith("portal:", StringComparison.Ordinal)
        ? Key["portal:".Length..]
        : null;
}

public sealed class BoxTabConfig
{
    [JsonPropertyName("id")]
    public string Id { get; set; } = Guid.NewGuid().ToString("N");

    [JsonPropertyName("name")]
    public string Name { get; set; } = "标签";

    [JsonPropertyName("customName")]
    public string? CustomName { get; set; }

    [JsonPropertyName("key")]
    public string? Key { get; set; }

    [JsonPropertyName("header")]
    public string? Header { get; set; }

    [JsonPropertyName("items")]
    public List<BoxItemConfig> Items { get; set; } = new();

    [JsonIgnore]
    public string DisplayName =>
        !string.IsNullOrWhiteSpace(CustomName) ? CustomName :
        !string.IsNullOrWhiteSpace(Header) ? Header : Name;
}

public sealed class BoxItemConfig : INotifyPropertyChanged
{
    public event PropertyChangedEventHandler? PropertyChanged;

    private void OnPropertyChanged([CallerMemberName] string? name = null)
        => PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(name));

    [JsonPropertyName("id")]
    public string Id { get; set; } = Guid.NewGuid().ToString("N");

    [JsonPropertyName("type")]
    public int ItemType { get; set; }

    [JsonPropertyName("targetPath")]
    public string TargetPath { get; set; } = string.Empty;

    [JsonPropertyName("displayName")]
    public string DisplayName { get; set; } = string.Empty;

    [JsonPropertyName("iconCachePath")]
    public string? IconCachePath { get; set; }

    [JsonPropertyName("order")]
    public int Order { get; set; }

    [JsonPropertyName("modifiedText")]
    public string? ModifiedText { get; set; }

    [JsonPropertyName("sizeText")]
    public string? SizeText { get; set; }

    private ImageSource? _iconSource;

    [JsonIgnore]
    public ImageSource? IconSource
    {
        get => _iconSource;
        set
        {
            if (ReferenceEquals(_iconSource, value)) return;
            _iconSource = value;
            OnPropertyChanged();
            OnPropertyChanged(nameof(IconVisibility));
            OnPropertyChanged(nameof(FallbackVisibility));
        }
    }

    [JsonIgnore]
    public Visibility IconVisibility => _iconSource is not null ? Visibility.Visible : Visibility.Collapsed;

    [JsonIgnore]
    public Visibility FallbackVisibility => _iconSource is null ? Visibility.Visible : Visibility.Collapsed;

    [JsonIgnore]
    public string ModifiedDisplay => string.IsNullOrWhiteSpace(ModifiedText) ? "-" : ModifiedText;

    [JsonIgnore]
    public string SizeDisplay => string.IsNullOrWhiteSpace(SizeText) ? (ItemType == 1 ? "文件夹" : "-") : SizeText;

    [JsonIgnore]
    public string TileSubtitle
    {
        get
        {
            if (ItemType == 1)
                return string.IsNullOrWhiteSpace(ModifiedText) ? "文件夹" : $"文件夹 · {ModifiedText}";
            if (!string.IsNullOrWhiteSpace(SizeText) && !string.IsNullOrWhiteSpace(ModifiedText))
                return $"{SizeText} · {ModifiedText}";
            return !string.IsNullOrWhiteSpace(SizeText) ? SizeText :
                   !string.IsNullOrWhiteSpace(ModifiedText) ? ModifiedText : "文件";
        }
    }

    public void EnsureMetadataLoaded()
    {
        if (!string.IsNullOrWhiteSpace(ModifiedText) && (ItemType == 1 || !string.IsNullOrWhiteSpace(SizeText)))
            return;
        if (string.IsNullOrWhiteSpace(TargetPath) || TargetPath.StartsWith("::", StringComparison.Ordinal))
            return;
        try
        {
            if (Directory.Exists(TargetPath))
            {
                var di = new DirectoryInfo(TargetPath);
                ModifiedText = di.LastWriteTime.ToString("yyyy/MM/dd HH:mm");
                SizeText = "文件夹";
            }
            else if (File.Exists(TargetPath))
            {
                var fi = new FileInfo(TargetPath);
                ModifiedText = fi.LastWriteTime.ToString("yyyy/MM/dd HH:mm");
                SizeText = FormatFileSize(fi.Length);
            }
            OnPropertyChanged(nameof(ModifiedDisplay));
            OnPropertyChanged(nameof(SizeDisplay));
            OnPropertyChanged(nameof(TileSubtitle));
        }
        catch
        {
            // Ignore inaccessible files.
        }
    }

    private static string FormatFileSize(long bytes)
    {
        if (bytes < 1024) return $"{bytes} B";
        if (bytes < 1024 * 1024) return $"{bytes / 1024.0:0.#} KB";
        if (bytes < 1024L * 1024 * 1024) return $"{bytes / (1024.0 * 1024.0):0.#} MB";
        return $"{bytes / (1024.0 * 1024.0 * 1024.0):0.##} GB";
    }
}

public sealed class OrganizeRule
{
    [JsonPropertyName("pattern")]
    public string Pattern { get; set; } = string.Empty;

    [JsonPropertyName("tabName")]
    public string TabName { get; set; } = string.Empty;
}

public sealed class AppSettings
{
    [JsonPropertyName("materialStyle")]
    public string? MaterialStyle { get; set; } = "acrylic";

    [JsonPropertyName("useAcrylicStyle")]
    public bool UseAcrylicStyle { get; set; } = true;

    [JsonPropertyName("enableBoxSnap")]
    public bool EnableBoxSnap { get; set; } = true;

    [JsonPropertyName("enableResizeFollow")]
    public bool EnableResizeFollow { get; set; } = true;

    [JsonPropertyName("acrylicBlurRadius")]
    public float AcrylicBlurRadius { get; set; } = 48f;

    [JsonPropertyName("themeMode")]
    public string ThemeMode { get; set; } = "dark";

    [JsonPropertyName("language")]
    public string Language { get; set; } = "zh-CN";

    [JsonPropertyName("edgeClickToReveal")]
    public bool EdgeClickToReveal { get; set; }

    [JsonPropertyName("idleFadeEnabled")]
    public bool IdleFadeEnabled { get; set; }

    [JsonPropertyName("organizeRules")]
    public List<OrganizeRule> OrganizeRules { get; set; } = new();

    [JsonPropertyName("lockedBoxIds")]
    public List<string> LockedBoxIds { get; set; } = new();
}
