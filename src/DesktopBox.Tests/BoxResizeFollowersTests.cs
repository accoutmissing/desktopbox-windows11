using System.Windows;
using DesktopBox.Controls;
using FluentAssertions;

namespace DesktopBox.Tests;

public class BoxResizeFollowersTests
{
    [Fact]
    public void GrowingTopBoxDownward_MovesAttachedLowerBoxBySameDelta()
    {
        var active = new Rect(100, 100, 300, 200);
        var lowerId = Guid.NewGuid();
        var lower = new Rect(100, active.Bottom + BoxMagnet.Gap, 180, 140);

        var follower = BoxResizeFollowers.Capture(active, "S", [(lowerId, lower)]).Single();
        var position = BoxResizeFollowers.PositionFor(
            follower, active, new Rect(active.X, active.Y, active.Width, active.Height + 70));

        position.Should().Be(new Point(lower.X, lower.Y + 70));
    }

    [Fact]
    public void WidthOnlyResize_DoesNotMoveVerticallyAttachedBox()
    {
        var active = new Rect(100, 100, 300, 200);
        var lower = new Rect(100, active.Bottom + BoxMagnet.Gap, 180, 140);

        BoxResizeFollowers.Capture(active, "E", [(Guid.NewGuid(), lower)]).Should().BeEmpty();
    }

    [Fact]
    public void MovingLeftEdge_MovesAttachedLeftBoxAndKeepsGap()
    {
        var active = new Rect(300, 100, 240, 180);
        var left = new Rect(80, 100, 208, 120);
        var follower = BoxResizeFollowers.Capture(active, "W", [(Guid.NewGuid(), left)]).Single();
        var resized = new Rect(250, 100, 290, 180);

        var position = BoxResizeFollowers.PositionFor(follower, active, resized);

        position.X.Should().Be(30);
        (resized.Left - (position.X + left.Width)).Should().Be(BoxMagnet.Gap);
    }

    [Fact]
    public void ResizingTopOfSideAttachedBox_MovesNeighborToKeepTopAligned()
    {
        var active = new Rect(300, 200, 240, 180);
        var right = new Rect(active.Right + BoxMagnet.Gap, active.Top, 200, 140);
        var follower = BoxResizeFollowers.Capture(active, "N", [(Guid.NewGuid(), right)]).Single();
        var resized = new Rect(active.X, 145, active.Width, active.Height + 55);

        var position = BoxResizeFollowers.PositionFor(follower, active, resized);

        position.X.Should().Be(right.X);
        position.Y.Should().Be(resized.Top);
    }

    [Fact]
    public void ResizingTop_DoesNotMoveSideNeighborWhenTopsWereNotAligned()
    {
        var active = new Rect(300, 200, 240, 180);
        var right = new Rect(active.Right + BoxMagnet.Gap, active.Top + 20, 200, 140);

        BoxResizeFollowers.Capture(active, "N", [(Guid.NewGuid(), right)]).Should().BeEmpty();
    }

    [Fact]
    public void DisabledOrUnrelatedSpacing_IsNotCapturedAsAttachment()
    {
        var active = new Rect(100, 100, 300, 200);
        var tooFar = new Rect(100, active.Bottom + BoxMagnet.Gap + 3, 180, 140);

        BoxResizeFollowers.Capture(active, "S", [(Guid.NewGuid(), tooFar)]).Should().BeEmpty();
    }
}
