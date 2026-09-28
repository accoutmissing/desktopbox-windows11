using System.IO;
using System.Windows;
using DesktopBox.Models;

namespace DesktopBox.Controls;

public static class ItemDragDrop
{
    public static bool CanDragAsFile(BoxItem item) =>
        item.Type is not ItemType.Url and not ItemType.SystemIcon
        && !item.TargetPath.StartsWith("::", StringComparison.Ordinal)
        && (File.Exists(item.TargetPath) || Directory.Exists(item.TargetPath));

    /// <summary>
    /// 盒子之间只传递内部条目 ID。不要附带 FileDrop/Text：一旦携带 Shell 文件格式，
    /// Windows 会为桌面子窗口创建原生拖动图层，部分 WorkerW 环境在首次拖动后会留下旧帧。
    /// </summary>
    public static DataObject CreateInternalDragData(BoxItem item, IEnumerable<Guid>? selectedItemIds = null)
    {
        var data = new DataObject();
        data.SetData(DragSourceItemFormat, item.Id);
        var ids = selectedItemIds?.Distinct().ToArray() ?? [item.Id];
        if (ids.Length > 1)
            data.SetData(DragSourceItemsFormat, ids);
        return data;
    }

    public const string DragSourceItemFormat = "DesktopBox.ItemId";
    public const string DragSourceItemsFormat = "DesktopBox.ItemIds";
}
