using Microsoft.UI.Composition;
using Microsoft.UI.Composition.SystemBackdrops;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;
using Windows.UI;

namespace DesktopBox.WinUI.Interop;

/// <summary>
/// Single-window WinUI 3 SystemBackdrop powered by Windows App SDK's native
/// DesktopAcrylicController, mapped smoothly to DesktopBox's 0..96 blur/density slider
/// (Acrylic / Liquid Glass / Solid) without dual-HWND flicker or cross-compositor crashes.
/// </summary>
public sealed class CustomAcrylicBackdrop : SystemBackdrop
{
    private DesktopAcrylicController? _controller;
    private SystemBackdropConfiguration? _configuration;
    private ICompositionSupportsSystemBackdrop? _target;

    private string _material = "acrylic";
    private float _blurRadius = 48f;
    private bool _isLightTheme;

    public void UpdateAppearance(string material, float blurRadius, bool isLightTheme)
    {
        _material = material;
        _blurRadius = Math.Clamp(blurRadius, 0f, 96f);
        _isLightTheme = isLightTheme;
        ApplyControllerProperties();
    }

    protected override void OnTargetConnected(ICompositionSupportsSystemBackdrop connectedTarget, XamlRoot xamlRoot)
    {
        base.OnTargetConnected(connectedTarget, xamlRoot);
        _target = connectedTarget;
        try
        {
            if (!DesktopAcrylicController.IsSupported())
                return;

            _configuration = GetDefaultSystemBackdropConfiguration(connectedTarget, xamlRoot);
            _configuration.IsInputActive = true;

            _controller = new DesktopAcrylicController();
            ApplyControllerProperties();
            _controller.AddSystemBackdropTarget(connectedTarget);
            _controller.SetSystemBackdropConfiguration(_configuration);
        }
        catch (Exception ex)
        {
            App.LogError("CustomAcrylicBackdrop.OnTargetConnected", ex);
        }
    }

    protected override void OnTargetDisconnected(ICompositionSupportsSystemBackdrop disconnectedTarget)
    {
        base.OnTargetDisconnected(disconnectedTarget);
        try
        {
            _controller?.RemoveSystemBackdropTarget(disconnectedTarget);
            _controller?.Dispose();
        }
        catch (Exception ex)
        {
            App.LogError("CustomAcrylicBackdrop.OnTargetDisconnected", ex);
        }
        finally
        {
            _controller = null;
            _configuration = null;
            _target = null;
        }
    }

    protected override void OnDefaultSystemBackdropConfigurationChanged(ICompositionSupportsSystemBackdrop target, XamlRoot xamlRoot)
    {
        if (_configuration is null) return;
        try
        {
            base.OnDefaultSystemBackdropConfigurationChanged(target, xamlRoot);
            _configuration.IsInputActive = true;
            _configuration.Theme = _isLightTheme ? SystemBackdropTheme.Light : SystemBackdropTheme.Dark;
            _controller?.SetSystemBackdropConfiguration(_configuration);
        }
        catch (Exception ex)
        {
            App.LogError("CustomAcrylicBackdrop.ConfigChanged", ex);
        }
    }

    private void ApplyControllerProperties()
    {
        if (_controller is null) return;

        try
        {
            bool glass = _material.Equals("liquidGlass", StringComparison.OrdinalIgnoreCase)
                         || _material.Equals("glass", StringComparison.OrdinalIgnoreCase);
            bool solid = _material.Equals("solid", StringComparison.OrdinalIgnoreCase);

            // Smooth perceptual 0..1 curve across the 0..96 slider with no sudden drop-off at 0.
            float t = MathF.Pow(_blurRadius / 96f, 1.35f);

            var tintColor = _isLightTheme
                ? Color.FromArgb(255, 244, 245, 248)
                : Color.FromArgb(255, 28, 28, 32);

            _controller.Kind = glass ? DesktopAcrylicKind.Thin : DesktopAcrylicKind.Base;
            _controller.TintColor = tintColor;
            _controller.FallbackColor = tintColor;

            if (solid)
            {
                _controller.TintOpacity = 1.0f;
                _controller.LuminosityOpacity = 1.0f;
            }
            else if (glass)
            {
                _controller.TintOpacity = 0.04f + t * 0.36f;
                _controller.LuminosityOpacity = 0.08f + t * 0.52f;
            }
            else
            {
                _controller.TintOpacity = 0.06f + t * 0.62f;
                _controller.LuminosityOpacity = 0.12f + t * 0.78f;
            }

            if (_configuration is not null)
            {
                _configuration.Theme = _isLightTheme ? SystemBackdropTheme.Light : SystemBackdropTheme.Dark;
                _configuration.IsInputActive = true;
            }
        }
        catch (Exception ex)
        {
            App.LogError("CustomAcrylicBackdrop.ApplyControllerProperties", ex);
        }
    }
}
