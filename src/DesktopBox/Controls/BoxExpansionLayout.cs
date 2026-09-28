using System.Windows;

namespace DesktopBox.Controls;

public readonly record struct BoxLayoutEntry(Guid Id, Rect Bounds);
public readonly record struct BoxExpansionPlan(double Height, IReadOnlyDictionary<Guid, double> PushTargets);

/// <summary>计算盒子展开时需要向下腾挪的同列盒子，保持固定间距并支持连续堆叠。</summary>
public static class BoxExpansionLayout
{
    public static IReadOnlyDictionary<Guid, double> CalculatePullTargets(
        Rect expandedBox,
        double collapsedHeight,
        IEnumerable<BoxLayoutEntry> otherBoxes)
    {
        var result = new Dictionary<Guid, double>();
        var targetCursorBottom = expandedBox.Top + collapsedHeight;
        var previousOriginalBottom = expandedBox.Bottom;

        foreach (var entry in otherBoxes
                     .Where(entry => entry.Bounds.Top >= expandedBox.Bottom - BoxMagnet.SnapDistance)
                     .Where(entry => HorizontallyOverlaps(expandedBox, entry.Bounds))
                     .OrderBy(entry => entry.Bounds.Top))
        {
            // 只拉动与上一个盒子构成连续堆叠的一组；较大的原有空隙视为另一组布局。
            var originalGap = entry.Bounds.Top - previousOriginalBottom;
            if (originalGap > BoxMagnet.Gap + BoxMagnet.SnapDistance)
                break;

            var targetY = targetCursorBottom + BoxMagnet.Gap;
            if (targetY < entry.Bounds.Top - 0.5)
                result[entry.Id] = targetY;
            targetCursorBottom = targetY + entry.Bounds.Height;
            previousOriginalBottom = entry.Bounds.Bottom;
        }

        return result;
    }

    public static BoxExpansionPlan CalculateConstrainedPlan(
        Rect collapsedBox,
        double desiredExpandedHeight,
        IEnumerable<BoxLayoutEntry> otherBoxes,
        Rect workArea)
    {
        var others = otherBoxes.ToList();
        var maximumByViewport = Math.Max(collapsedBox.Height,
            workArea.Bottom - EdgeMagnet.Margin - collapsedBox.Top);
        var desired = Math.Clamp(desiredExpandedHeight, collapsedBox.Height, maximumByViewport);

        if (Fits(desired))
            return new BoxExpansionPlan(desired, CalculatePushTargets(collapsedBox, desired, others));

        var low = collapsedBox.Height;
        var high = desired;
        for (var i = 0; i < 32; i++)
        {
            var middle = (low + high) / 2;
            if (Fits(middle)) low = middle;
            else high = middle;
        }

        var constrained = Math.Max(collapsedBox.Height, Math.Floor(low));
        return new BoxExpansionPlan(constrained,
            CalculatePushTargets(collapsedBox, constrained, others));

        bool Fits(double height)
        {
            var targets = CalculatePushTargets(collapsedBox, height, others);
            var bottom = collapsedBox.Top + height;
            foreach (var entry in RelevantBoxes(collapsedBox, others))
            {
                var y = targets.TryGetValue(entry.Id, out var targetY) ? targetY : entry.Bounds.Top;
                bottom = Math.Max(bottom, y + entry.Bounds.Height);
            }
            return bottom <= workArea.Bottom - EdgeMagnet.Margin + 0.5;
        }
    }

    public static IReadOnlyDictionary<Guid, double> CalculatePushTargets(
        Rect collapsedBox,
        double expandedHeight,
        IEnumerable<BoxLayoutEntry> otherBoxes)
    {
        var result = new Dictionary<Guid, double>();
        var expandedBottom = collapsedBox.Top + expandedHeight;
        var cursorBottom = expandedBottom;

        foreach (var entry in RelevantBoxes(collapsedBox, otherBoxes))
        {
            var targetY = Math.Max(entry.Bounds.Top, cursorBottom + BoxMagnet.Gap);
            if (targetY > entry.Bounds.Top + 0.5)
                result[entry.Id] = targetY;
            cursorBottom = targetY + entry.Bounds.Height;
        }

        return result;
    }

    private static bool HorizontallyOverlaps(Rect first, Rect second) =>
        first.Right > second.Left && second.Right > first.Left;

    private static IEnumerable<BoxLayoutEntry> RelevantBoxes(
        Rect collapsedBox, IEnumerable<BoxLayoutEntry> otherBoxes) =>
        otherBoxes
            .Where(entry => entry.Bounds.Top >= collapsedBox.Bottom - BoxMagnet.SnapDistance)
            .Where(entry => HorizontallyOverlaps(collapsedBox, entry.Bounds))
            .OrderBy(entry => entry.Bounds.Top);
}
