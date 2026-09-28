using System.Windows;

namespace DesktopBox.Controls;

public readonly record struct ResizeFollowerViewport(
    BoxResizeFollower Follower, Rect WorkArea, bool IsCollapsed = false);
public readonly record struct FollowerViewportLayout(Rect Bounds, bool ShouldCollapse);

/// <summary>约束活动盒子和缩放联动盒子始终位于各自显示器工作区内。</summary>
public static class BoxResizeViewportLayout
{
    public const double ViewportInset = 12;

    public static Rect ConstrainActive(
        Rect origin,
        Rect desired,
        string direction,
        Rect workArea,
        IEnumerable<ResizeFollowerViewport> followerViewports,
        double collapsedHeight)
    {
        var inner = Inner(workArea);
        var result = desired;

        if (direction.Contains('E') && result.Right > inner.Right)
            result.Width = Math.Max(BoxResize.MinWidth, inner.Right - result.Left);
        if (direction.Contains('W') && result.Left < inner.Left)
        {
            var right = result.Right;
            result.X = inner.Left;
            result.Width = Math.Max(BoxResize.MinWidth, right - result.X);
        }
        if (direction.Contains('S') && result.Bottom > inner.Bottom)
            result.Height = Math.Max(BoxResize.MinHeight, inner.Bottom - result.Top);
        if (direction.Contains('N') && result.Top < inner.Top)
        {
            var bottom = result.Bottom;
            result.Y = inner.Top;
            result.Height = Math.Max(BoxResize.MinHeight, bottom - result.Y);
        }

        foreach (var entry in followerViewports)
        {
            var follower = entry.Follower;
            var followerInner = Inner(entry.WorkArea);
            if (follower.Edges.HasFlag(ResizeFollowerEdges.Bottom))
            {
                var minimumHeight = entry.IsCollapsed || follower.Origin.Height < BoxResize.MinHeight
                    ? Math.Min(follower.Origin.Height, collapsedHeight)
                    : collapsedHeight;
                var maximumDelta = followerInner.Bottom - minimumHeight - follower.Origin.Top;
                var delta = result.Bottom - origin.Bottom;
                if (delta > maximumDelta)
                    result.Height -= delta - maximumDelta;
            }
            if (follower.Edges.HasFlag(ResizeFollowerEdges.Top))
            {
                var minimumDelta = followerInner.Top - follower.Origin.Top;
                var delta = result.Top - origin.Top;
                if (delta < minimumDelta)
                {
                    var bottom = result.Bottom;
                    result.Y += minimumDelta - delta;
                    result.Height = bottom - result.Y;
                }
            }
            if (follower.Edges.HasFlag(ResizeFollowerEdges.Right))
            {
                var maximumDelta = followerInner.Right - BoxResize.MinWidth - follower.Origin.Left;
                var delta = result.Right - origin.Right;
                if (delta > maximumDelta)
                    result.Width -= delta - maximumDelta;
            }
            if (follower.Edges.HasFlag(ResizeFollowerEdges.Left))
            {
                var minimumDelta = followerInner.Left - follower.Origin.Left;
                var delta = result.Left - origin.Left;
                if (delta < minimumDelta)
                {
                    var right = result.Right;
                    result.X += minimumDelta - delta;
                    result.Width = right - result.X;
                }
            }
        }

        result.Width = Math.Clamp(result.Width, BoxResize.MinWidth, inner.Width);
        result.Height = Math.Clamp(result.Height, BoxResize.MinHeight, inner.Height);
        return result;
    }

    public static FollowerViewportLayout LayoutFollower(
        BoxResizeFollower follower,
        Rect activeOrigin,
        Rect activeResized,
        Rect workArea,
        double collapsedHeight,
        bool isCollapsed = false)
    {
        var inner = Inner(workArea);
        var position = BoxResizeFollowers.PositionFor(follower, activeOrigin, activeResized);
        var width = Math.Min(follower.Origin.Width, inner.Width);
        var originalHeight = isCollapsed
            ? Math.Min(collapsedHeight, follower.Origin.Height)
            : follower.Origin.Height;
        var height = Math.Min(originalHeight, inner.Height);
        var x = Math.Max(inner.Left, position.X);
        var y = Math.Max(inner.Top, position.Y);
        width = Math.Clamp(Math.Min(width, inner.Right - x), BoxResize.MinWidth, inner.Width);
        var availableHeight = inner.Bottom - y;
        var shouldCollapse = !isCollapsed
                             && follower.Origin.Height >= BoxResize.MinHeight
                             && availableHeight < BoxResize.MinHeight;
        var minimumHeight = isCollapsed || shouldCollapse
            ? Math.Min(collapsedHeight, inner.Height)
            : Math.Min(BoxResize.MinHeight, follower.Origin.Height);
        height = Math.Clamp(Math.Min(height, availableHeight), minimumHeight, inner.Height);
        x = Math.Min(x, inner.Right - width);
        y = Math.Min(y, inner.Bottom - height);
        return new FollowerViewportLayout(new Rect(x, y, width, height), shouldCollapse);
    }

    private static Rect Inner(Rect workArea) => new(
        workArea.Left + ViewportInset,
        workArea.Top + ViewportInset,
        Math.Max(BoxResize.MinWidth, workArea.Width - ViewportInset * 2),
        Math.Max(BoxResize.MinHeight, workArea.Height - ViewportInset * 2));
}
