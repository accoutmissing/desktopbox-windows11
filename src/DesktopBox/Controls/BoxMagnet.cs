using System.Windows;

namespace DesktopBox.Controls;

/// <summary>盒子之间的邻接磁吸：固定间距，并沿垂直方向自动左/右/居中对齐，沿水平方向自动上/下/居中对齐。</summary>
public static class BoxMagnet
{
    public const double Gap = 12;
    public const double SnapDistance = 16;
    public const double AlignDistance = 16;

    public static Point Apply(Rect moving, IEnumerable<Rect> others)
    {
        SnapCandidate? best = null;

        foreach (var other in others)
        {
            // 上下邻接：两个盒子在水平方向至少接近相交，才考虑吸到顶部/底部。
            if (RangesNear(moving.Left, moving.Right, other.Left, other.Right, AlignDistance))
            {
                Consider(ref best, moving.Top, other.Top - Gap - moving.Height,
                    SnapAxis.Vertical, other);
                Consider(ref best, moving.Top, other.Bottom + Gap,
                    SnapAxis.Vertical, other);
            }

            // 左右邻接：两个盒子在垂直方向至少接近相交，才考虑吸到左侧/右侧。
            if (RangesNear(moving.Top, moving.Bottom, other.Top, other.Bottom, AlignDistance))
            {
                Consider(ref best, moving.Left, other.Left - Gap - moving.Width,
                    SnapAxis.Horizontal, other);
                Consider(ref best, moving.Left, other.Right + Gap,
                    SnapAxis.Horizontal, other);
            }
        }

        if (best is null)
            return moving.TopLeft;

        var x = moving.Left;
        var y = moving.Top;
        if (best.Value.Axis == SnapAxis.Vertical)
        {
            y = best.Value.Position;
            x = ClosestAlignment(x,
                best.Value.Other.Left,
                best.Value.Other.Right - moving.Width,
                best.Value.Other.Left + (best.Value.Other.Width - moving.Width) / 2);
        }
        else
        {
            x = best.Value.Position;
            y = ClosestAlignment(y,
                best.Value.Other.Top,
                best.Value.Other.Bottom - moving.Height,
                best.Value.Other.Top + (best.Value.Other.Height - moving.Height) / 2);
        }

        return new Point(x, y);
    }

    private static void Consider(ref SnapCandidate? best, double value, double position,
                                 SnapAxis axis, Rect other)
    {
        var distance = Math.Abs(value - position);
        if (distance > SnapDistance || (best is not null && distance >= best.Value.Distance))
            return;

        best = new SnapCandidate(axis, position, distance, other);
    }

    private static double ClosestAlignment(double value, params double[] candidates)
    {
        var best = value;
        var bestDistance = AlignDistance + double.Epsilon;
        foreach (var candidate in candidates)
        {
            var distance = Math.Abs(value - candidate);
            if (distance < bestDistance)
            {
                best = candidate;
                bestDistance = distance;
            }
        }
        return best;
    }

    private static bool RangesNear(double firstStart, double firstEnd,
                                   double secondStart, double secondEnd,
                                   double tolerance) =>
        firstEnd >= secondStart - tolerance && secondEnd >= firstStart - tolerance;

    private enum SnapAxis { Horizontal, Vertical }

    private readonly record struct SnapCandidate(SnapAxis Axis, double Position,
                                                  double Distance, Rect Other);
}
