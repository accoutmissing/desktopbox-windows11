using System.Windows;

namespace DesktopBox.Controls;

[Flags]
public enum ResizeFollowerEdges
{
    None = 0,
    Top = 1,
    Bottom = 2,
    Left = 4,
    Right = 8
}

public readonly record struct BoxResizeFollower(Guid Id, Rect Origin, ResizeFollowerEdges Edges);

/// <summary>记录缩放开始时与活动盒子相邻的盒子，并计算保持固定间距所需的平移。</summary>
public static class BoxResizeFollowers
{
    private const double AttachmentTolerance = 1.5;

    public static IReadOnlyList<BoxResizeFollower> Capture(
        Rect active,
        string direction,
        IEnumerable<(Guid Id, Rect Bounds)> others)
    {
        var followers = new List<BoxResizeFollower>();
        foreach (var (id, bounds) in others)
        {
            var edges = ResizeFollowerEdges.None;
            if (direction.Contains('S') && HorizontallyOverlaps(active, bounds)
                && Near(bounds.Top, active.Bottom + BoxMagnet.Gap))
                edges |= ResizeFollowerEdges.Bottom;
            if (direction.Contains('N') && HorizontallyOverlaps(active, bounds)
                && Near(bounds.Bottom + BoxMagnet.Gap, active.Top))
                edges |= ResizeFollowerEdges.Top;
            if (direction.Contains('E') && VerticallyOverlaps(active, bounds)
                && Near(bounds.Left, active.Right + BoxMagnet.Gap))
                edges |= ResizeFollowerEdges.Right;
            if (direction.Contains('W') && VerticallyOverlaps(active, bounds)
                && Near(bounds.Right + BoxMagnet.Gap, active.Left))
                edges |= ResizeFollowerEdges.Left;

            // 两盒左右吸附并已顶对齐：拖动任一盒子的顶部缩放边时，
            // 另一盒同步纵向平移，持续保持同一条顶边。
            var horizontallyAttached = Near(bounds.Left, active.Right + BoxMagnet.Gap)
                                       || Near(bounds.Right + BoxMagnet.Gap, active.Left);
            if (direction.Contains('N') && horizontallyAttached && Near(bounds.Top, active.Top))
                edges |= ResizeFollowerEdges.Top;

            if (edges != ResizeFollowerEdges.None)
                followers.Add(new BoxResizeFollower(id, bounds, edges));
        }
        return followers;
    }

    public static Point PositionFor(BoxResizeFollower follower, Rect activeOrigin, Rect activeResized)
    {
        var x = follower.Origin.X;
        var y = follower.Origin.Y;
        if (follower.Edges.HasFlag(ResizeFollowerEdges.Left))
            x += activeResized.Left - activeOrigin.Left;
        if (follower.Edges.HasFlag(ResizeFollowerEdges.Right))
            x += activeResized.Right - activeOrigin.Right;
        if (follower.Edges.HasFlag(ResizeFollowerEdges.Top))
            y += activeResized.Top - activeOrigin.Top;
        if (follower.Edges.HasFlag(ResizeFollowerEdges.Bottom))
            y += activeResized.Bottom - activeOrigin.Bottom;
        return new Point(x, y);
    }

    private static bool Near(double first, double second) =>
        Math.Abs(first - second) <= AttachmentTolerance;

    private static bool HorizontallyOverlaps(Rect first, Rect second) =>
        first.Right > second.Left && second.Right > first.Left;

    private static bool VerticallyOverlaps(Rect first, Rect second) =>
        first.Bottom > second.Top && second.Bottom > first.Top;
}
