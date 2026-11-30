using System.Runtime.InteropServices;
using System.Text.Json;
using System.Text.Json.Serialization;
using DesktopBox.WinUI.Models;

namespace DesktopBox.WinUI.Interop;

/// <summary>
/// Safe P/Invoke bridge to Rust `desktopbox_core.dll` (native/DesktopBox.CoreFfi).
/// Reuses Rust config schema, wildcard organize rules, directory scanning, and sorting.
/// </summary>
public static class CoreBridge
{
    private const string DllName = "desktopbox_core.dll";

    private static readonly JsonSerializerOptions JsonOptions = new()
    {
        PropertyNameCaseInsensitive = true,
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull
    };

    private sealed class Envelope<T>
    {
        [JsonPropertyName("ok")]
        public bool Ok { get; set; }

        [JsonPropertyName("data")]
        public T? Data { get; set; }

        [JsonPropertyName("error")]
        public string? Error { get; set; }
    }

    public sealed class ReconcileResult
    {
        [JsonPropertyName("changed")]
        public bool Changed { get; set; }

        [JsonPropertyName("config")]
        public BoxConfig Config { get; set; } = new();
    }

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern void dbx_free_string(nint ptr);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint dbx_version();

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint dbx_load_config([MarshalAs(UnmanagedType.LPUTF8Str)] string path);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint dbx_save_config(
        [MarshalAs(UnmanagedType.LPUTF8Str)] string path,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string configJson);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint dbx_new_box([MarshalAs(UnmanagedType.LPUTF8Str)] string name);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint dbx_new_system_icons_box([MarshalAs(UnmanagedType.I1)] bool english);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint dbx_scan_directory([MarshalAs(UnmanagedType.LPUTF8Str)] string dirPath);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint dbx_reconcile_roots_with_rules(
        [MarshalAs(UnmanagedType.LPUTF8Str)] string boxJson,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string rootsJson,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string rulesJson);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint dbx_sort_items(
        [MarshalAs(UnmanagedType.LPUTF8Str)] string itemsJson,
        int field,
        [MarshalAs(UnmanagedType.I1)] bool descending);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl)]
    [return: MarshalAs(UnmanagedType.I1)]
    private static extern bool dbx_wildcard_match(
        [MarshalAs(UnmanagedType.LPUTF8Str)] string pattern,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string text);

    private static T Unwrap<T>(nint ptr)
    {
        if (ptr == nint.Zero)
            throw new InvalidOperationException("desktopbox_core.dll returned null pointer.");
        try
        {
            var json = Marshal.PtrToStringUTF8(ptr) ?? string.Empty;
            var env = JsonSerializer.Deserialize<Envelope<T>>(json, JsonOptions)
                      ?? throw new InvalidOperationException("Invalid JSON envelope from desktopbox_core.dll.");
            if (!env.Ok || env.Data is null)
                throw new InvalidOperationException(env.Error ?? "Unknown core error.");
            return env.Data;
        }
        finally
        {
            dbx_free_string(ptr);
        }
    }

    public static string Version() => Unwrap<string>(dbx_version());
    public static AppConfig LoadConfig(string path) => Unwrap<AppConfig>(dbx_load_config(path));

    public static bool SaveConfig(string path, AppConfig config)
    {
        var json = JsonSerializer.Serialize(config, JsonOptions);
        return Unwrap<bool>(dbx_save_config(path, json));
    }

    public static BoxConfig NewBox(string name) => Unwrap<BoxConfig>(dbx_new_box(name));
    public static BoxConfig NewSystemIconsBox(bool english) => Unwrap<BoxConfig>(dbx_new_system_icons_box(english));
    public static List<BoxItemConfig> ScanDirectory(string dirPath) => Unwrap<List<BoxItemConfig>>(dbx_scan_directory(dirPath));

    public static ReconcileResult ReconcileDesktop(BoxConfig box, IReadOnlyList<string> roots, IReadOnlyList<OrganizeRule> rules)
    {
        var boxJson = JsonSerializer.Serialize(box, JsonOptions);
        var rootsJson = JsonSerializer.Serialize(roots, JsonOptions);
        var rulesJson = JsonSerializer.Serialize(rules, JsonOptions);
        return Unwrap<ReconcileResult>(dbx_reconcile_roots_with_rules(boxJson, rootsJson, rulesJson));
    }

    public static List<BoxItemConfig> SortItems(IReadOnlyList<BoxItemConfig> items, int field, bool descending = false)
    {
        var json = JsonSerializer.Serialize(items, JsonOptions);
        return Unwrap<List<BoxItemConfig>>(dbx_sort_items(json, field, descending));
    }

    public static bool WildcardMatch(string pattern, string text) => dbx_wildcard_match(pattern, text);
}
