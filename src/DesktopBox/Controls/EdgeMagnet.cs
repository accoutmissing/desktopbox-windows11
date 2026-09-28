using System.Windows;

namespace DesktopBox.Controls;

public static class EdgeMagnet
{
    public const double SnapDistance = 12;
    public const double Margin = 4;

    public static double ApplyHorizontal(BoxEdgeSnapState state, double x, double width, IEnumerable<Rect> screens)
    {
        var screenList = screens.ToList();
        state.Snapped = false;
        foreach (var screen in screenList)
        {
            var left = screen.Left + Margin;
            var right = screen.Right - width - Margin;

            if (IsExposedLeft(screen, screenList) && ShouldSnap(x, state, left, isMinEdge: true))
            {
                state.Snapped = true;
                state.Edge = left;
                state.IsMinEdge = true;
                return left;
            }

            if (IsExposedRight(screen, screenList) && ShouldSnap(x, state, right, isMinEdge: false))
            {
                state.Snapped = true;
                state.Edge = right;
                state.IsMinEdge = false;
                return right;
            }
        }

        state.Edge = null;
        return x;
    }

    public static double ApplyVertical(BoxEdgeSnapState state, double y, double height, IEnumerable<Rect> screens)
    {
        var screenList = screens.ToList();
        state.Snapped = false;
        foreach (var screen in screenList)
        {
            var top = screen.Top + Margin;
            var bottom = screen.Bottom - height - Margin;

            if (IsExposedTop(screen, screenList) && ShouldSnap(y, state, top, isMinEdge: true))
            {
                state.Snapped = true;
                state.Edge = top;
                state.IsMinEdge = true;
                return top;
            }

            if (IsExposedBottom(screen, screenList) && ShouldSnap(y, state, bottom, isMinEdge: false))
            {
                state.Snapped = true;
                state.Edge = bottom;
                state.IsMinEdge = false;
                return bottom;
            }
        }

        state.Edge = null;
        return y;
    }

    private static bool ShouldSnap(double value, BoxEdgeSnapState state, double edge, bool isMinEdge)
    {
        var distance = value - edge;
        if (!state.Snapped)
            return Math.Abs(distance) <= SnapDistance;

        if (state.Edge is null || Math.Abs(state.Edge.Value - edge) > 0.01 || state.IsMinEdge != isMinEdge)
            return Math.Abs(distance) <= SnapDistance;

        return isMinEdge ? distance <= SnapDistance : distance >= -SnapDistance;
    }

    private static bool IsExposedLeft(Rect screen, IReadOnlyList<Rect> screens) =>
        !screens.Any(other => other != screen && NearlyEqual(other.Right, screen.Left)
            && RangesOverlap(other.Top, other.Bottom, screen.Top, screen.Bottom));

    private static bool IsExposedRight(Rect screen, IReadOnlyList<Rect> screens) =>
        !screens.Any(other => other != screen && NearlyEqual(other.Left, screen.Right)
            && RangesOverlap(other.Top, other.Bottom, screen.Top, screen.Bottom));

    private static bool IsExposedTop(Rect screen, IReadOnlyList<Rect> screens) =>
        !screens.Any(other => other != screen && NearlyEqual(other.Bottom, screen.Top)
            && RangesOverlap(other.Left, other.Right, screen.Left, screen.Right));

    private static bool IsExposedBottom(Rect screen, IReadOnlyList<Rect> screens) =>
        !screens.Any(other => other != screen && NearlyEqual(other.Top, screen.Bottom)
            && RangesOverlap(other.Left, other.Right, screen.Left, screen.Right));

    private static bool NearlyEqual(double first, double second) => Math.Abs(first - second) <= 1;

    private static bool RangesOverlap(double firstStart, double firstEnd, double secondStart, double secondEnd) =>
        firstEnd > secondStart && secondEnd > firstStart;
}

public sealed class BoxEdgeSnapState
{
    public bool Snapped { get; set; }
    public double? Edge { get; set; }
    public bool IsMinEdge { get; set; }
}
