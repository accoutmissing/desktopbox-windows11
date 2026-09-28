using System.Windows;
using DesktopBox.Controls;
using FluentAssertions;

namespace DesktopBox.Tests;

public class BoxExpansionLayoutTests
{
    [Fact]
    public void Expand_PushesOverlappingBoxesDownAsAStack()
    {
        var firstId = Guid.NewGuid();
        var secondId = Guid.NewGuid();
        var collapsed = new Rect(100, 100, 300, 52);
        var others = new[]
        {
            new BoxLayoutEntry(firstId, new Rect(100, 164, 300, 120)),
            new BoxLayoutEntry(secondId, new Rect(100, 296, 300, 100))
        };

        var result = BoxExpansionLayout.CalculatePushTargets(collapsed, 240, others);

        result[firstId].Should().Be(100 + 240 + BoxMagnet.Gap);
        result[secondId].Should().Be(result[firstId] + 120 + BoxMagnet.Gap);
    }

    [Fact]
    public void Expand_DoesNotMoveBoxesInAnotherColumnOrAlreadyFarEnoughAway()
    {
        var sideId = Guid.NewGuid();
        var farId = Guid.NewGuid();
        var collapsed = new Rect(100, 100, 300, 52);
        var others = new[]
        {
            new BoxLayoutEntry(sideId, new Rect(450, 160, 200, 100)),
            new BoxLayoutEntry(farId, new Rect(100, 500, 300, 100))
        };

        BoxExpansionLayout.CalculatePushTargets(collapsed, 240, others).Should().BeEmpty();
    }

    [Fact]
    public void Expand_ConstrainsHeightSoPushedStackStaysInsideViewport()
    {
        var lowerId = Guid.NewGuid();
        var collapsed = new Rect(100, 100, 300, 52);
        var workArea = new Rect(0, 0, 1920, 500);
        var lower = new BoxLayoutEntry(lowerId, new Rect(100, 164, 300, 150));

        var plan = BoxExpansionLayout.CalculateConstrainedPlan(
            collapsed, 400, [lower], workArea);

        var lowerY = plan.PushTargets[lowerId];
        (lowerY + lower.Bounds.Height).Should().BeLessThanOrEqualTo(workArea.Bottom - EdgeMagnet.Margin + 0.5);
        plan.Height.Should().BeLessThan(400);
    }

    [Fact]
    public void Expand_UsesAvailableViewportWhenThereAreNoLowerBoxes()
    {
        var collapsed = new Rect(100, 100, 300, 52);
        var workArea = new Rect(0, 0, 1920, 500);

        var plan = BoxExpansionLayout.CalculateConstrainedPlan(collapsed, 600, [], workArea);

        plan.Height.Should().Be(workArea.Bottom - EdgeMagnet.Margin - collapsed.Top);
        plan.PushTargets.Should().BeEmpty();
    }

    [Fact]
    public void Collapse_PullsConnectedStackUpAndPreservesGap()
    {
        var firstId = Guid.NewGuid();
        var secondId = Guid.NewGuid();
        var expanded = new Rect(100, 100, 300, 240);
        var others = new[]
        {
            new BoxLayoutEntry(firstId, new Rect(100, 352, 300, 120)),
            new BoxLayoutEntry(secondId, new Rect(100, 484, 300, 100))
        };

        var result = BoxExpansionLayout.CalculatePullTargets(expanded, 52, others);

        result[firstId].Should().Be(100 + 52 + BoxMagnet.Gap);
        result[secondId].Should().Be(result[firstId] + 120 + BoxMagnet.Gap);
    }

    [Fact]
    public void Collapse_DoesNotPullASeparateGroupAcrossLargeGap()
    {
        var expanded = new Rect(100, 100, 300, 240);
        var farId = Guid.NewGuid();

        BoxExpansionLayout.CalculatePullTargets(
            expanded, 52, [new BoxLayoutEntry(farId, new Rect(100, 450, 300, 100))])
            .Should().BeEmpty();
    }
}
