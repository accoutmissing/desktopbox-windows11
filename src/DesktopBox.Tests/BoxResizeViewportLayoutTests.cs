using System.Windows;
using DesktopBox.Controls;
using FluentAssertions;

namespace DesktopBox.Tests;

public class BoxResizeViewportLayoutTests
{
    private static readonly Rect WorkArea = new(0, 0, 1000, 700);

    [Fact]
    public void GrowingUpperBox_ShrinksLowerFollowerBeforeItCanLeaveViewport()
    {
        var active = new Rect(100, 100, 300, 200);
        var lower = new Rect(100, active.Bottom + BoxMagnet.Gap, 300, 300);
        var follower = BoxResizeFollowers.Capture(active, "S", [(Guid.NewGuid(), lower)]).Single();
        var desired = new Rect(active.X, active.Y, active.Width, 330);
        var constrained = BoxResizeViewportLayout.ConstrainActive(
            active, desired, "S", WorkArea, [new ResizeFollowerViewport(follower, WorkArea)], 48);

        var result = BoxResizeViewportLayout.LayoutFollower(follower, active, constrained, WorkArea, 48).Bounds;

        result.Top.Should().Be(constrained.Bottom + BoxMagnet.Gap);
        result.Bottom.Should().BeLessThanOrEqualTo(WorkArea.Bottom - BoxResizeViewportLayout.ViewportInset);
        result.Height.Should().BeLessThan(lower.Height);
    }

    [Fact]
    public void GrowthStopsWhenFollowerWouldBecomeSmallerThanMinimum()
    {
        var active = new Rect(100, 100, 300, 200);
        var lower = new Rect(100, active.Bottom + BoxMagnet.Gap, 300, 140);
        var follower = BoxResizeFollowers.Capture(active, "S", [(Guid.NewGuid(), lower)]).Single();
        var desired = new Rect(active.X, active.Y, active.Width, 600);

        var constrained = BoxResizeViewportLayout.ConstrainActive(
            active, desired, "S", WorkArea, [new ResizeFollowerViewport(follower, WorkArea)], 48);
        var result = BoxResizeViewportLayout.LayoutFollower(follower, active, constrained, WorkArea, 48);

        result.ShouldCollapse.Should().BeTrue();
        result.Bounds.Height.Should().Be(48);
        result.Bounds.Bottom.Should().BeLessThanOrEqualTo(WorkArea.Bottom - BoxResizeViewportLayout.ViewportInset);
    }

    [Fact]
    public void ActiveBoxResize_IsConstrainedOnEveryViewportEdge()
    {
        var origin = new Rect(100, 100, 300, 200);

        var southEast = BoxResizeViewportLayout.ConstrainActive(
            origin, new Rect(100, 100, 1200, 900), "SE", WorkArea, [], 48);

        southEast.Left.Should().BeGreaterThanOrEqualTo(WorkArea.Left + BoxResizeViewportLayout.ViewportInset);
        southEast.Top.Should().BeGreaterThanOrEqualTo(WorkArea.Top + BoxResizeViewportLayout.ViewportInset);
        southEast.Right.Should().BeLessThanOrEqualTo(WorkArea.Right - BoxResizeViewportLayout.ViewportInset);
        southEast.Bottom.Should().BeLessThanOrEqualTo(WorkArea.Bottom - BoxResizeViewportLayout.ViewportInset);
    }

    [Fact]
    public void NorthWestResize_StopsAtInsetBoundary()
    {
        var origin = new Rect(100, 100, 300, 200);
        var desired = new Rect(-80, -60, 480, 360);

        var result = BoxResizeViewportLayout.ConstrainActive(
            origin, desired, "NW", WorkArea, [], 48);

        result.Left.Should().Be(BoxResizeViewportLayout.ViewportInset);
        result.Top.Should().Be(BoxResizeViewportLayout.ViewportInset);
    }

    [Fact]
    public void AlreadyCollapsedFollower_RemainsCollapsedDuringFurtherResizeFrames()
    {
        var active = new Rect(100, 100, 300, 200);
        var lower = new Rect(100, active.Bottom + BoxMagnet.Gap, 300, 48);
        var follower = BoxResizeFollowers.Capture(active, "S", [(Guid.NewGuid(), lower)]).Single();
        var resized = new Rect(active.X, active.Y, active.Width, 400);

        var result = BoxResizeViewportLayout.LayoutFollower(
            follower, active, resized, WorkArea, 48, isCollapsed: true);

        result.ShouldCollapse.Should().BeFalse();
        result.Bounds.Height.Should().Be(48);
    }
}
