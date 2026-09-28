using System.Windows;
using DesktopBox.Controls;
using FluentAssertions;

namespace DesktopBox.Tests;

public class BoxMagnetTests
{
    private static readonly Rect Large = new(100, 100, 400, 300);

    [Fact]
    public void BelowLargeBox_SnapsWithGapAndLeftAligns()
    {
        var moving = new Rect(106, 405, 180, 120);

        var result = BoxMagnet.Apply(moving, [Large]);

        result.X.Should().Be(Large.Left);
        result.Y.Should().Be(Large.Bottom + BoxMagnet.Gap);
    }

    [Fact]
    public void AboveLargeBox_SnapsWithGapAndRightAligns()
    {
        var moving = new Rect(316, -25, 180, 120);

        var result = BoxMagnet.Apply(moving, [Large]);

        result.X.Should().Be(Large.Right - moving.Width);
        result.Y.Should().Be(Large.Top - BoxMagnet.Gap - moving.Height);
    }

    [Fact]
    public void RightOfLargeBox_SnapsWithGapAndTopAligns()
    {
        var moving = new Rect(506, 108, 180, 120);

        var result = BoxMagnet.Apply(moving, [Large]);

        result.X.Should().Be(Large.Right + BoxMagnet.Gap);
        result.Y.Should().Be(Large.Top);
    }

    [Fact]
    public void LeftOfLargeBox_SnapsWithGapAndBottomAligns()
    {
        var moving = new Rect(-88, 276, 180, 120);

        var result = BoxMagnet.Apply(moving, [Large]);

        result.X.Should().Be(Large.Left - BoxMagnet.Gap - moving.Width);
        result.Y.Should().Be(Large.Bottom - moving.Height);
    }

    [Fact]
    public void FarAwayBox_DoesNotSnap()
    {
        var moving = new Rect(800, 700, 180, 120);

        BoxMagnet.Apply(moving, [Large]).Should().Be(moving.TopLeft);
    }
}
