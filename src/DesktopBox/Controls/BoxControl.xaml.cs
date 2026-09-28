using System;
using System.ComponentModel;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using DesktopBox.Models;
using DesktopBox.Services;
using DesktopBox.ViewModels;
using DesktopBox.Views;
using Microsoft.Extensions.DependencyInjection;

namespace DesktopBox.Controls;

public partial class BoxControl : UserControl
{
    private static int s_geometryAnimationCount;
    public static bool IsGeometryAnimationActive => s_geometryAnimationCount > 0;
    public static event EventHandler? GeometryAnimationCompleted;

    public event EventHandler? BackdropRefreshRequested;

    private Point _dragOrigin;
    private Point _boxOrigin;            // 拖动起始时盒子位置:用"起点+累积位移"算意图位置,不受磁吸覆盖
    private bool _isDragging;
    private bool _isResizing;
    private Rect _resizeBoxOrigin;
    private double _resizeDx;
    private double _resizeDy;
    private string _resizeDirection = "SE";
    private IReadOnlyList<BoxResizeFollower> _resizeFollowers = [];
    private bool _collapseAfterResize;
    private readonly HashSet<Guid> _autoCollapsedResizeFollowers = [];
    private readonly BoxEdgeSnapState _snapX = new();
    private readonly BoxEdgeSnapState _snapY = new();
    private MainViewModel? _mainVm;
    private ILocalizerService? _localizer;
    private BoxViewModel? _subscribedVm;
    private FirstLetterKeyboardNavigator? _keyboardNavigator;
    private SettingsViewModel? _settingsVm;
    private IDesktopInteractionService? _desktopInteraction;
    private bool _desktopInteractionAttached;
    private bool _activeBackdropIsA = true;
    private bool _hasBackdrop;
    private bool _collapseAnimationRunning;
    private int _lastSelectedTabIndex = -1;
    private int _tabAnimationVersion;
    private double _chromeScaleX;
    private double _chromeScaleY;
    private readonly RectangleGeometry _cardClip = new();
    private readonly RectangleGeometry _outlineGeometry = new();
    private Point _marqueeOrigin;
    private bool _marqueeCandidate;
    private bool _marqueeActive;
    private bool _marqueeCtrl;
    private HashSet<Guid> _selectionBeforeMarquee = [];
    private long _lastMarqueeSelectionTick;
    private IReadOnlyList<Rect> _interactionScreens = [];

    private MainViewModel MainVm =>
        _mainVm ??= App.Services.GetRequiredService<MainViewModel>();

    private ILocalizerService Localizer =>
        _localizer ??= App.Services.GetRequiredService<ILocalizerService>();

    private FirstLetterKeyboardNavigator KeyboardNavigator =>
        _keyboardNavigator ??= App.Services.GetRequiredService<FirstLetterKeyboardNavigator>();

    private SettingsViewModel SettingsVm =>
        _settingsVm ??= App.Services.GetRequiredService<SettingsViewModel>();

    private IDesktopInteractionService DesktopInteraction =>
        _desktopInteraction ??= App.Services.GetRequiredService<IDesktopInteractionService>();

    public BoxControl()
    {
        InitializeComponent();
        // Border.ClipToBounds 只做矩形裁切，不会采用 CornerRadius。
        // 显式共享圆角几何，确保标题栏、亚克力和内容层不会伸进四个角。
        Card.Clip = _cardClip;
        OutlinePath.Data = _outlineGeometry;
        Loaded += OnBoxControlLoaded;
        DataContextChanged += (_, _) =>
        {
            if (_subscribedVm is not null)
                _subscribedVm.ViewModeChanged -= OnViewModeChanged;

            _subscribedVm = Vm;
            if (_subscribedVm is not null)
            {
                _subscribedVm.ViewModeChanged += OnViewModeChanged;
                _lastSelectedTabIndex = _subscribedVm.SelectedTab is null
                    ? -1
                    : _subscribedVm.Tabs.IndexOf(_subscribedVm.SelectedTab);
            }
        };
    }

    private BoxViewModel? Vm => DataContext as BoxViewModel;

    private void OnBoxMouseEnter(object sender, MouseEventArgs e) => KeyboardNavigator.Activate(this);

    private void OnBoxMouseLeave(object sender, MouseEventArgs e) => KeyboardNavigator.Deactivate(this);

    public bool NavigateByFirstLetter(char key)
    {
        if (Vm is null || Vm.DisplayItems.Count == 0)
            return false;

        var normalized = char.ToUpperInvariant(key);
        var currentIndex = _lastNavigationKey == normalized ? _lastNavigationIndex : -1;
        var nextIndex = FirstLetterNavigator.FindNextIndex(Vm.DisplayItems, normalized, currentIndex);
        if (nextIndex < 0)
            return false;

        _lastNavigationKey = normalized;
        _lastNavigationIndex = nextIndex;

        var item = Vm.DisplayItems[nextIndex];
        MainVm.ClearSelection();
        item.IsSelected = true;
        ScrollItemIntoView(item);
        return true;
    }

    private char? _lastNavigationKey;
    private int _lastNavigationIndex = -1;

    private void ScrollItemIntoView(BoxItem item)
    {
        Dispatcher.BeginInvoke(new Action(() =>
        {
            UpdateLayout();
            var tile = FindVisualChildren<ItemTile>(ItemsViewport)
                .FirstOrDefault(t => ReferenceEquals(t.DataContext, item));
            tile?.BringIntoView();
        }), DispatcherPriority.Loaded);
    }

    /// <summary>视图模式变更:切到详细信息时惰性填充大小/修改时间。</summary>
    private void OnViewModeChanged(BoxViewModel vm)
    {
        if (vm.ViewMode == ViewMode.Detail)
            MainVm.EnsureDetailFields(vm);
    }

    // ---- 拖动盒子 ----
    private void OnHeaderDown(object sender, MouseButtonEventArgs e)
    {
        if (e.ClickCount >= 2 || Vm is null) return;
        _isDragging = true;
        _dragOrigin = GetPhysicalCursorPosition(e);
        _boxOrigin = new Point(Vm.X, Vm.Y);   // 记录起点:拖动期间意图位置=起点+累积位移
        _interactionScreens = SystemParametersHelper.AllScreens;
        ResetSnapState();
        Mouse.Capture((IInputElement)sender);
        e.Handled = true;
    }

    private void OnHeaderMove(object sender, MouseEventArgs e)
    {
        if (!_isDragging || Vm is null) return;
        var pos = GetPhysicalCursorPosition(e);
        // 意图位置 = 起点位置 + 累积位移(不被磁吸覆盖,慢拖也能持续累积以脱离磁吸)
        double x = _boxOrigin.X + (pos.X - _dragOrigin.X);
        double y = _boxOrigin.Y + (pos.Y - _dragOrigin.Y);
        ApplyEdgeMagnet(Vm, ref x, ref y);
        // 越界约束:保证标题栏区域留在某屏内,防止拖到屏外找不到
        var screens = _interactionScreens;
        var (cx, cy) = screens.Count > 0
            ? SystemParametersHelper.ClampIntoScreens(x, y, 120, 40, screens)
            : SystemParametersHelper.ClampIntoScreens(x, y);
        Vm.X = cx;
        Vm.Y = cy;
    }

    /// <summary>边缘磁吸(带迟滞):盒子靠近显示器工作区边缘时自动贴合。</summary>
    private void ApplyEdgeMagnet(BoxViewModel vm, ref double x, ref double y)
    {
        if (SettingsVm.EnableBoxSnap)
        {
            var otherBoxes = MainVm.Boxes
                .Where(other => other.Id != vm.Id)
                .Select(other => new Rect(other.X, other.Y, other.Width, other.Height));
            var boxSnapped = BoxMagnet.Apply(new Rect(x, y, vm.Width, vm.Height), otherBoxes);
            x = boxSnapped.X;
            y = boxSnapped.Y;
        }

        // 屏幕边缘仍具有最终优先级，避免盒子磁吸把标题栏带到工作区外。
        var screens = _interactionScreens.Count > 0
            ? _interactionScreens
            : SystemParametersHelper.AllScreens;
        x = EdgeMagnet.ApplyHorizontal(_snapX, x, vm.Width, screens);
        y = EdgeMagnet.ApplyVertical(_snapY, y, vm.Height, screens);
    }

    private void ResetSnapState()
    {
        _snapX.Snapped = false;
        _snapX.Edge = null;
        _snapY.Snapped = false;
        _snapY.Edge = null;
    }

    private void OnHeaderUp(object sender, MouseButtonEventArgs e)
    {
        if (!_isDragging) return;
        _isDragging = false;
        _interactionScreens = [];
        Mouse.Capture(null);
        MainVm.ScheduleSave();
        BackdropRefreshRequested?.Invoke(this, EventArgs.Empty);
    }

    private void OnLostMouseCapture(object sender, MouseEventArgs e)
    {
        if (!_isDragging) return;
        _isDragging = false;
        _interactionScreens = [];
        MainVm.ScheduleSave();
        BackdropRefreshRequested?.Invoke(this, EventArgs.Empty);
    }

    // ---- 缩放 ----
    private void OnResizeStarted(object sender, DragStartedEventArgs e)
    {
        if (Vm is null) return;
        _isResizing = true;
        _interactionScreens = SystemParametersHelper.AllScreens;
        _resizeBoxOrigin = new Rect(Vm.X, Vm.Y, Vm.Width, Vm.Height);
        _resizeDirection = (sender as FrameworkElement)?.Tag as string ?? "SE";
        _resizeFollowers = SettingsVm.EnableBoxSnap && SettingsVm.EnableResizeFollow
            ? BoxResizeFollowers.Capture(
                _resizeBoxOrigin,
                _resizeDirection,
                MainVm.Boxes
                    .Where(box => box.Id != Vm.Id)
                    .Select(box => (box.Id, new Rect(box.X, box.Y, box.Width, box.Height))))
            : [];
        _resizeDx = 0;
        _resizeDy = 0;
        _collapseAfterResize = false;
        _autoCollapsedResizeFollowers.Clear();
    }

    private void OnResize(object sender, DragDeltaEventArgs e)
    {
        if (!_isResizing || Vm is null) return;
        var scale = GetDpiScale();
        _resizeDx += e.HorizontalChange * scale.X;
        _resizeDy += e.VerticalChange * scale.Y;

        _collapseAfterResize = BoxResize.ShouldAutoCollapse(
            _resizeBoxOrigin, _resizeDirection, _resizeDy);

        var resized = BoxResize.Apply(_resizeBoxOrigin, _resizeDirection, _resizeDx, _resizeDy);
        var screens = _interactionScreens;
        var activeWorkArea = SystemParametersHelper.WorkingAreaFor(
            _resizeBoxOrigin.Left + _resizeBoxOrigin.Width / 2,
            _resizeBoxOrigin.Top + _resizeBoxOrigin.Height / 2,
            screens);
        var collapsedFollowerHeight = MeasureCollapsedHeightInPhysicalPixels(
            HeaderBar.ActualHeight > 0 ? HeaderBar.ActualHeight : 48, scale.Y);
        var followerViewports = _resizeFollowers.Select(follower =>
        {
            var box = MainVm.Boxes.FirstOrDefault(candidate => candidate.Id == follower.Id);
            return new ResizeFollowerViewport(
                follower,
                SystemParametersHelper.WorkingAreaFor(
                    follower.Origin.Left + follower.Origin.Width / 2,
                    follower.Origin.Top + follower.Origin.Height / 2,
                    screens),
                box?.IsCollapsed == true || _autoCollapsedResizeFollowers.Contains(follower.Id));
        });
        resized = BoxResizeViewportLayout.ConstrainActive(
            _resizeBoxOrigin, resized, _resizeDirection, activeWorkArea,
            followerViewports, collapsedFollowerHeight);
        Vm.X = resized.X;
        Vm.Y = resized.Y;
        Vm.Width = resized.Width;
        Vm.Height = resized.Height;
        foreach (var follower in _resizeFollowers)
        {
            var box = MainVm.Boxes.FirstOrDefault(candidate => candidate.Id == follower.Id);
            if (box is null) continue;
            var workArea = SystemParametersHelper.WorkingAreaFor(
                follower.Origin.Left + follower.Origin.Width / 2,
                follower.Origin.Top + follower.Origin.Height / 2,
                screens);
            var alreadyCollapsed = box.IsCollapsed || _autoCollapsedResizeFollowers.Contains(box.Id);
            var followerLayout = BoxResizeViewportLayout.LayoutFollower(
                follower, _resizeBoxOrigin, resized, workArea,
                collapsedFollowerHeight, alreadyCollapsed);
            if (followerLayout.ShouldCollapse)
            {
                _autoCollapsedResizeFollowers.Add(box.Id);
                box.ExpandedHeight = follower.Origin.Height;
                box.IsCollapsed = true;
            }
            var layout = followerLayout.Bounds;
            box.X = layout.X;
            box.Y = layout.Y;
            box.Width = layout.Width;
            box.Height = layout.Height;
            if (!box.IsCollapsed) box.ExpandedHeight = layout.Height;
        }
    }

    private void OnResizeCompleted(object sender, DragCompletedEventArgs e)
    {
        if (!_isResizing) return;
        _isResizing = false;
        _interactionScreens = [];
        _resizeFollowers = [];
        _autoCollapsedResizeFollowers.Clear();
        var collapse = _collapseAfterResize;
        _collapseAfterResize = false;
        if (!collapse && Vm is { IsCollapsed: false } vm)
            vm.ExpandedHeight = vm.Height;
        MainVm.ScheduleSave();
        BackdropRefreshRequested?.Invoke(this, EventArgs.Empty);
        if (collapse && Vm is { IsCollapsed: false })
        {
            Dispatcher.BeginInvoke(DispatcherPriority.Input, new Action(() =>
                ToggleCollapseBtn.RaiseEvent(new RoutedEventArgs(Button.ClickEvent))));
        }
    }

    private void OnBoxControlLoaded(object sender, RoutedEventArgs e)
    {
        Loaded -= OnBoxControlLoaded;
        AttachDesktopInteraction();
        // 在用户第一次点击前完成内容位图与缓动函数的冷启动。
        Dispatcher.BeginInvoke(DispatcherPriority.ApplicationIdle, new Action(() =>
        {
            UpdateLayout();
            ItemsScroll.CacheMode ??= new BitmapCache();
            _ = new CubicEase { EasingMode = EasingMode.EaseOut }.Ease(0.5);
            ItemsScroll.InvalidateVisual();
        }));
    }

    private void AttachDesktopInteraction()
    {
        if (_desktopInteractionAttached) return;
        _desktopInteractionAttached = true;
        DesktopInteraction.DesktopMarqueeChanged += OnDesktopMarqueeChanged;
        PropertyChangedEventManager.AddHandler(
            SettingsVm, OnInteractionSettingChanged, nameof(SettingsViewModel.UseAcrylicStyle));
        PropertyChangedEventManager.AddHandler(
            SettingsVm, OnInteractionSettingChanged, nameof(SettingsViewModel.EnableLiveAcrylicInteraction));
        DesktopInteraction.Attach(IsLiveAcrylicInteractionEnabled());
        Unloaded += OnBoxControlUnloaded;
    }

    private void OnBoxControlUnloaded(object sender, RoutedEventArgs e)
    {
        Unloaded -= OnBoxControlUnloaded;
        if (!_desktopInteractionAttached) return;
        _desktopInteractionAttached = false;
        DesktopInteraction.DesktopMarqueeChanged -= OnDesktopMarqueeChanged;
        PropertyChangedEventManager.RemoveHandler(
            SettingsVm, OnInteractionSettingChanged, nameof(SettingsViewModel.UseAcrylicStyle));
        PropertyChangedEventManager.RemoveHandler(
            SettingsVm, OnInteractionSettingChanged, nameof(SettingsViewModel.EnableLiveAcrylicInteraction));
        DesktopInteraction.Detach();
        HideDesktopMarquee();
    }

    private bool IsLiveAcrylicInteractionEnabled() =>
        SettingsVm.UseAcrylicStyle && SettingsVm.EnableLiveAcrylicInteraction;

    private void OnInteractionSettingChanged(object? sender, PropertyChangedEventArgs e)
    {
        var enabled = IsLiveAcrylicInteractionEnabled();
        DesktopInteraction.SetEnabled(enabled);
        if (!enabled) HideDesktopMarquee();
    }

    private void OnDesktopMarqueeChanged(object? sender, DesktopMarqueeChangedEventArgs e)
    {
        if (!e.IsActive || !IsLoaded || !IsLiveAcrylicInteractionEnabled())
        {
            HideDesktopMarquee();
            return;
        }

        try
        {
            // 低级鼠标钩子提供物理屏幕像素，PointFromScreen 会按当前显示器 DPI
            // 转换为该盒子的 WPF 逻辑坐标，副屏缩放不一致时仍能准确对齐。
            var first = PointFromScreen(new Point(e.ScreenBounds.Left, e.ScreenBounds.Top));
            var second = PointFromScreen(new Point(e.ScreenBounds.Right, e.ScreenBounds.Bottom));
            var localBounds = NormalizeRect(first, second);
            var cardBounds = new Rect(0, 0, ActualWidth, ActualHeight);
            if (!localBounds.IntersectsWith(cardBounds))
            {
                HideDesktopMarquee();
                return;
            }

            // 不把矩形截成卡片大小：Canvas 自身负责裁切，只有真实选框边线进入盒子时
            // 才显示描边；选框包住整个盒子时只显示半透明选区，不伪造四周边线。
            Canvas.SetLeft(DesktopMarquee, localBounds.Left);
            Canvas.SetTop(DesktopMarquee, localBounds.Top);
            DesktopMarquee.Width = localBounds.Width;
            DesktopMarquee.Height = localBounds.Height;
            DesktopMarquee.Visibility = Visibility.Visible;
        }
        catch (InvalidOperationException)
        {
            HideDesktopMarquee();
        }
    }

    private void HideDesktopMarquee() => DesktopMarquee.Visibility = Visibility.Collapsed;

    private void OnTabSelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (Vm is null || TabList.SelectedIndex < 0)
            return;

        var newIndex = TabList.SelectedIndex;
        var oldIndex = _lastSelectedTabIndex;
        _lastSelectedTabIndex = newIndex;
        if (oldIndex < 0 || oldIndex == newIndex || _collapseAnimationRunning)
            return;

        // 选左侧标签：新内容从右侧进入并向左归位；选右侧标签则反向。
        var startOffset = newIndex < oldIndex ? 34d : -34d;
        var version = ++_tabAnimationVersion;
        Dispatcher.BeginInvoke(DispatcherPriority.Render, new Action(() =>
            AnimateTabContent(startOffset, version)));
    }

    private void AnimateTabContent(double startOffset, int version)
    {
        if (version != _tabAnimationVersion || _collapseAnimationRunning)
            return;

        ItemsViewport.BeginAnimation(OpacityProperty, null);
        var transform = ItemsViewport.RenderTransform as TranslateTransform;
        if (transform is null)
        {
            transform = new TranslateTransform();
            ItemsViewport.RenderTransform = transform;
        }
        transform.BeginAnimation(TranslateTransform.XProperty, null);
        transform.X = startOffset;
        ItemsViewport.Opacity = 0.62;

        var duration = new Duration(TimeSpan.FromMilliseconds(190));
        var easing = new CubicEase { EasingMode = EasingMode.EaseOut };
        var slide = new DoubleAnimation(startOffset, 0, duration) { EasingFunction = easing };
        var fade = new DoubleAnimation(0.62, 1, duration) { EasingFunction = easing };
        slide.Completed += (_, _) =>
        {
            if (version != _tabAnimationVersion)
                return;
            transform.BeginAnimation(TranslateTransform.XProperty, null);
            transform.X = 0;
            ItemsViewport.BeginAnimation(OpacityProperty, null);
            ItemsViewport.Opacity = 1;
        };

        transform.BeginAnimation(TranslateTransform.XProperty, slide, HandoffBehavior.SnapshotAndReplace);
        ItemsViewport.BeginAnimation(OpacityProperty, fade, HandoffBehavior.SnapshotAndReplace);
    }

    private void OnCardSizeChanged(object sender, SizeChangedEventArgs e)
    {
        var width = Math.Max(0, e.NewSize.Width);
        var height = Math.Max(0, e.NewSize.Height);
        _cardClip.Rect = new Rect(0, 0, width, height);
        _cardClip.RadiusX = Card.CornerRadius.TopLeft;
        _cardClip.RadiusY = Card.CornerRadius.TopLeft;
        UpdateOutlineGeometry(width, height);
    }

    private Point GetPhysicalCursorPosition(MouseEventArgs e)
    {
        var cursor = Native.User32.GetCursorScreenPosition();
        return cursor is { } physical
            ? new Point(physical.X, physical.Y)
            : PointToScreen(e.GetPosition(this));
    }

    public void SetAcrylicBackdrop(BitmapSource source, bool animate = true)
    {
        var active = _activeBackdropIsA ? AcrylicBackdropA : AcrylicBackdropB;
        var incoming = _activeBackdropIsA ? AcrylicBackdropB : AcrylicBackdropA;

        // 首次加载不播放动画，避免启动时先出现一帧纯色背景。
        if (!_hasBackdrop)
        {
            active.Source = source;
            active.Opacity = 1;
            incoming.Opacity = 0;
            _hasBackdrop = true;
            return;
        }

        if (!animate)
        {
            active.BeginAnimation(OpacityProperty, null);
            incoming.BeginAnimation(OpacityProperty, null);
            active.Source = source;
            active.Opacity = 1;
            incoming.Opacity = 0;
            incoming.Source = null;
            return;
        }

        incoming.BeginAnimation(OpacityProperty, null);
        active.BeginAnimation(OpacityProperty, null);
        incoming.Source = source;
        incoming.Opacity = 0;

        var easing = new CubicEase { EasingMode = EasingMode.EaseOut };
        var duration = new Duration(TimeSpan.FromMilliseconds(260));
        var fadeIn = new DoubleAnimation(0, 1, duration) { EasingFunction = easing };
        var fadeOut = new DoubleAnimation(1, 0, duration) { EasingFunction = easing };

        fadeIn.Completed += (_, _) =>
        {
            incoming.BeginAnimation(OpacityProperty, null);
            active.BeginAnimation(OpacityProperty, null);
            incoming.Opacity = 1;
            active.Opacity = 0;
            active.Source = null;
        };

        incoming.BeginAnimation(OpacityProperty, fadeIn, HandoffBehavior.SnapshotAndReplace);
        active.BeginAnimation(OpacityProperty, fadeOut, HandoffBehavior.SnapshotAndReplace);
        _activeBackdropIsA = !_activeBackdropIsA;
    }

    public void SetAcrylicEnabled(bool enabled)
    {
        AcrylicBackdropA.Visibility = enabled ? Visibility.Visible : Visibility.Collapsed;
        AcrylicBackdropB.Visibility = enabled ? Visibility.Visible : Visibility.Collapsed;
        if (!enabled)
        {
            AcrylicBackdropA.BeginAnimation(OpacityProperty, null);
            AcrylicBackdropB.BeginAnimation(OpacityProperty, null);
            AcrylicBackdropA.Source = null;
            AcrylicBackdropB.Source = null;
            _hasBackdrop = false;
            _activeBackdropIsA = true;
        }
        BackdropTint.Background = new SolidColorBrush((Color)ColorConverter.ConvertFromString(
            enabled ? "#9927313D" : "#FF27313D"));
    }

    /// <summary>让卡片留白和描边始终恰好占一个物理像素，避免 125%/150% DPI 下半像素发虚。</summary>
    public void UpdateChromeForDpi(double scaleX, double scaleY)
    {
        scaleX = scaleX <= 0 ? 1 : scaleX;
        scaleY = scaleY <= 0 ? 1 : scaleY;
        if (Math.Abs(scaleX - _chromeScaleX) < 0.001 && Math.Abs(scaleY - _chromeScaleY) < 0.001)
            return;

        _chromeScaleX = scaleX;
        _chromeScaleY = scaleY;
        Card.Margin = new Thickness(0);
        // 一条矢量 Path 统一绘制四边。线宽不超过一个物理像素，避免非整数 DPI 发虚。
        OutlinePath.StrokeThickness = 1 / Math.Max(scaleX, scaleY);
        UpdateOutlineGeometry(Card.ActualWidth, Card.ActualHeight);
    }

    private void UpdateOutlineGeometry(double width, double height)
    {
        if (width <= 0 || height <= 0)
            return;

        var scaleX = _chromeScaleX <= 0 ? 1 : _chromeScaleX;
        var scaleY = _chromeScaleY <= 0 ? 1 : _chromeScaleY;
        var insetX = 2.5 / scaleX;
        var insetY = 2.5 / scaleY;
        var rect = new Rect(
            insetX,
            insetY,
            Math.Max(0, width - insetX * 2),
            Math.Max(0, height - insetY * 2));
        var radius = Math.Max(0, Card.CornerRadius.TopLeft - Math.Max(insetX, insetY));
        _outlineGeometry.Rect = rect;
        _outlineGeometry.RadiusX = radius;
        _outlineGeometry.RadiusY = radius;
    }

    private (double X, double Y) GetDpiScale()
    {
        var source = PresentationSource.FromVisual(this);
        var transform = source?.CompositionTarget?.TransformToDevice ?? System.Windows.Media.Matrix.Identity;
        var x = transform.M11 == 0 ? 1 : transform.M11;
        var y = transform.M22 == 0 ? 1 : transform.M22;
        return (x, y);
    }

    // ---- 拖放导入(归当前标签 / Items)----
    private void OnDragOver(object sender, DragEventArgs e)
    {
        if (e.Data.GetDataPresent(ItemDragDrop.DragSourceItemFormat))
        {
            e.Effects = TryGetDraggedItemIds(e.Data, out var itemIds)
                        && Vm is not null
                        && MainVm.CanMoveItemsToBox(itemIds, Vm)
                ? DragDropEffects.Move
                : DragDropEffects.None;
            e.Handled = true;
            return;
        }

        e.Effects = e.Data.GetDataPresent(DataFormats.FileDrop) || e.Data.GetDataPresent(DataFormats.Text)
            ? DragDropEffects.Copy
            : DragDropEffects.None;
        e.Handled = true;
    }

    private void OnDrop(object sender, DragEventArgs e)
    {
        if (Vm is null || MainVm is null) return;
        if (e.Data.GetDataPresent(ItemDragDrop.DragSourceItemFormat))
        {
            e.Effects = TryGetDraggedItemIds(e.Data, out var itemIds)
                        && MainVm.MoveItemsToBox(itemIds, Vm)
                ? DragDropEffects.Move
                : DragDropEffects.None;
            e.Handled = true;
            return;
        }

        if (e.Data.GetDataPresent(DataFormats.FileDrop))
        {
            var paths = (string[])e.Data.GetData(DataFormats.FileDrop);
            foreach (var p in paths) MainVm.AddItemToBox(Vm, p);
        }
        else if (e.Data.GetDataPresent(DataFormats.Text))
        {
            var txt = (string)e.Data.GetData(DataFormats.Text);
            if (!string.IsNullOrWhiteSpace(txt)) MainVm.AddItemToBox(Vm, txt.Trim());
        }
        e.Handled = true;
    }

    private static bool TryGetDraggedItemIds(IDataObject data, out IReadOnlyList<Guid> itemIds)
    {
        if (data.GetDataPresent(ItemDragDrop.DragSourceItemsFormat)
            && data.GetData(ItemDragDrop.DragSourceItemsFormat) is Guid[] ids
            && ids.Length > 0)
        {
            itemIds = ids;
            return true;
        }

        var value = data.GetData(ItemDragDrop.DragSourceItemFormat);
        if (value is Guid id)
        {
            itemIds = [id];
            return true;
        }

        if (Guid.TryParse(value?.ToString(), out id))
        {
            itemIds = [id];
            return true;
        }

        itemIds = [];
        return false;
    }

    private void OnContextMenuOpening(object sender, ContextMenuEventArgs e) { /* 预留 */ }

    /// <summary>点击条目列表的空白区域(非磁贴)→ 清除所有选中(资源管理器行为)。
    /// Preview 隧道事件:点磁贴时也会触发,需排除命中 ItemTile 的情况,否则 Ctrl 多选会被先清空。</summary>
    private void OnItemsAreaMouseDown(object sender, MouseButtonEventArgs e)
    {
        // 命中测试:若点中的是 ItemTile(或其子元素),不处理,交给磁贴自己的选中逻辑
        if (e.OriginalSource is DependencyObject d && FindAncestor<ItemTile>(d) is not null) return;
        if (e.ChangedButton != MouseButton.Left) return;

        _marqueeOrigin = e.GetPosition(ItemsViewport);
        _marqueeCandidate = true;
        _marqueeActive = false;
        _marqueeCtrl = Keyboard.Modifiers.HasFlag(ModifierKeys.Control);
        _selectionBeforeMarquee = MainVm.GetSelectedItems().Select(item => item.Id).ToHashSet();
        if (!_marqueeCtrl) MainVm.ClearSelection();
        ItemsScroll.CaptureMouse();
        e.Handled = true;
    }

    private void OnItemsAreaMouseMove(object sender, MouseEventArgs e)
    {
        if (!_marqueeCandidate || e.LeftButton != MouseButtonState.Pressed) return;
        var current = e.GetPosition(ItemsViewport);
        if (!_marqueeActive
            && Math.Abs(current.X - _marqueeOrigin.X) < SystemParameters.MinimumHorizontalDragDistance
            && Math.Abs(current.Y - _marqueeOrigin.Y) < SystemParameters.MinimumVerticalDragDistance)
            return;

        _marqueeActive = true;
        var bounds = NormalizeRect(_marqueeOrigin, current);
        Canvas.SetLeft(MarqueeSelection, bounds.Left);
        Canvas.SetTop(MarqueeSelection, bounds.Top);
        MarqueeSelection.Width = bounds.Width;
        MarqueeSelection.Height = bounds.Height;
        MarqueeSelection.Visibility = Visibility.Visible;
        var now = Environment.TickCount64;
        if (now - _lastMarqueeSelectionTick >= 16)
        {
            _lastMarqueeSelectionTick = now;
            UpdateMarqueeSelection(bounds);
        }
        e.Handled = true;
    }

    private void OnItemsAreaMouseUp(object sender, MouseButtonEventArgs e)
    {
        if (!_marqueeCandidate || e.ChangedButton != MouseButton.Left) return;
        if (_marqueeActive)
            UpdateMarqueeSelection(NormalizeRect(_marqueeOrigin, e.GetPosition(ItemsViewport)));
        FinishMarqueeSelection();
        e.Handled = true;
    }

    private void OnItemsAreaLostMouseCapture(object sender, MouseEventArgs e)
    {
        if (_marqueeCandidate) FinishMarqueeSelection(releaseCapture: false);
    }

    private void FinishMarqueeSelection(bool releaseCapture = true)
    {
        _marqueeCandidate = false;
        _marqueeActive = false;
        MarqueeSelection.Visibility = Visibility.Collapsed;
        if (releaseCapture && Mouse.Captured == ItemsScroll)
            Mouse.Capture(null);
    }

    private void UpdateMarqueeSelection(Rect selectionBounds)
    {
        foreach (var tile in FindVisualChildren<ItemTile>(ItemsViewport))
        {
            if (!tile.IsVisible || tile.DataContext is not BoxItem item) continue;
            try
            {
                var origin = tile.TransformToAncestor(ItemsViewport).Transform(new Point());
                var tileBounds = new Rect(origin, tile.RenderSize);
                var intersects = selectionBounds.IntersectsWith(tileBounds);
                item.IsSelected = _marqueeCtrl
                    ? _selectionBeforeMarquee.Contains(item.Id) ^ intersects
                    : intersects;
            }
            catch (InvalidOperationException)
            {
                // 布局正在切换视图时忽略本帧；下一次 MouseMove 会重新计算。
            }
        }
    }

    internal static Rect NormalizeRect(Point first, Point second) => new(
        Math.Min(first.X, second.X),
        Math.Min(first.Y, second.Y),
        Math.Abs(second.X - first.X),
        Math.Abs(second.Y - first.Y));

    private static T? FindAncestor<T>(DependencyObject d) where T : DependencyObject
    {
        while (d is not null)
        {
            if (d is T t) return t;
            d = System.Windows.Media.VisualTreeHelper.GetParent(d);
        }
        return null;
    }

    private static IEnumerable<T> FindVisualChildren<T>(DependencyObject root) where T : DependencyObject
    {
        for (int i = 0; i < System.Windows.Media.VisualTreeHelper.GetChildrenCount(root); i++)
        {
            var child = System.Windows.Media.VisualTreeHelper.GetChild(root, i);
            if (child is T typed)
                yield return typed;
            foreach (var nested in FindVisualChildren<T>(child))
                yield return nested;
        }
    }

    private async void OnRename(object sender, RoutedEventArgs e)
    {
        if (Vm is null) return;
        await CloseContextMenuBeforeDialogAsync();
        var newName = InputDialog.Prompt(Localizer["dialog.renameBox.title"], Localizer["dialog.renameBox.prompt"], Vm.Header);
        if (!string.IsNullOrWhiteSpace(newName))
        {
            var trimmed = newName.Trim();
            Vm.Name = trimmed;       // 可读后备值，兼容旧配置格式
            Vm.CustomName = trimmed; // 显示覆盖值，保留 Key 的整理逻辑
        }
        MainVm.ScheduleSave();
    }

    private async Task CloseContextMenuBeforeDialogAsync()
    {
        // MenuItem.Click 发生时 Popup 仍可能持有键盘焦点。主动关闭并让当前事件先返回，
        // 下一次 Dispatcher 空闲时再显示模态窗口，避免输入被 ContextMenu 截获。
        if (ContextMenu is { } menu)
            menu.IsOpen = false;
        Mouse.Capture(null);
        await Dispatcher.InvokeAsync(() => { }, DispatcherPriority.ContextIdle);
    }

    private void OnClear(object sender, RoutedEventArgs e)
    {
        if (Vm is null || Vm.TotalItemCount == 0) return;
        if (InputDialog.Confirm(Localizer["dialog.clearBox.confirm"]))
        {
            Vm.ClearAll();
            MainVm.ScheduleSave();
        }
    }

    /// <summary>批量删除当前所有选中的磁贴(跨盒子)。由右键选中项冒泡到此 ContextMenu 触发。</summary>
    private void OnRemoveSelected(object sender, RoutedEventArgs e)
    {
        var selected = MainVm.GetSelectedItems();
        if (selected.Count == 0) return;
        if (!InputDialog.Confirm(string.Format(Localizer["dialog.removeSelected.confirm"], selected.Count))) return;
        MainVm.RemoveSelected();
    }

    private void OnRefreshItems(object sender, RoutedEventArgs e)
    {
        var removed = MainVm.PruneMissingItems();
        InputDialog.Inform(string.Format(Localizer["dialog.refreshItems.done"], removed));
    }

    private void OnDelete(object sender, RoutedEventArgs e)
    {
        if (Vm is null) return;

        // 非空盒子(含任意标签里的条目)不允许直接删除,避免用户误以为文件丢失
        if (Vm.TotalItemCount > 0)
        {
            InputDialog.Inform(string.Format(Localizer["dialog.deleteBox.nonEmpty"], Vm.Header, Vm.TotalItemCount));
            return;
        }

        if (InputDialog.Confirm(string.Format(Localizer["dialog.deleteBox.empty"], Vm.Header)))
            MainVm.RemoveBoxCommand.Execute(Vm);
    }

    // ---- 标签操作 ----
    private void OnAddTab(object sender, RoutedEventArgs e)
    {
        if (Vm is null) return;
        Vm.AddTab("");   // 空=用当前语言的默认标签名(BoxViewModel.AddTab 内部本地化)
        MainVm.ScheduleSave();
    }

    private async void OnRenameTab(object sender, RoutedEventArgs e)
    {
        if (Vm is null || Vm.SelectedTab is null) return;
        await CloseContextMenuBeforeDialogAsync();
        var name = InputDialog.Prompt(Localizer["box.menu.renameTab"], Localizer["dialog.renameBox.prompt"], Vm.SelectedTab.Header);
        if (!string.IsNullOrWhiteSpace(name))
        {
            var trimmed = name.Trim();
            Vm.SelectedTab.Name = trimmed;
            Vm.SelectedTab.CustomName = trimmed;
        }
        MainVm.ScheduleSave();
    }

    private void OnDeleteTab(object sender, RoutedEventArgs e)
    {
        if (Vm is null || Vm.SelectedTab is null) return;
        var tab = Vm.SelectedTab;
        if (tab.Items.Count > 0)
        {
            InputDialog.Inform(string.Format(Localizer["dialog.deleteTab.nonEmpty"], tab.Header, tab.Items.Count));
            return;
        }
        if (Vm.Tabs.Count <= 1)
        {
            InputDialog.Inform(Localizer["dialog.deleteTab.last"]);
            return;
        }
        Vm.Tabs.Remove(tab);   // BoxViewModel.OnTabsChanged 会自动重选
        MainVm.ScheduleSave();
    }

    private void OnConvertToTabbed(object sender, RoutedEventArgs e)
        => MainVm.ConvertToTabbedCommand.Execute(Vm);

    private void OnMergeIn(object sender, RoutedEventArgs e)
    {
        if (Vm is null) return;
        var candidates = MainVm.Boxes.Where(b => b.Id != Vm.Id).ToList();
        if (candidates.Count == 0)
        {
            InputDialog.Inform(Localizer["dialog.merge.none"]);
            return;
        }
        var names = candidates
            .Select(b => $"{b.Header}{(b.IsTabbed ? "  (标签盒)" : "")}  ·  {b.TotalItemCount} 项")
            .ToList();
        int idx = InputDialog.SelectIndex(Localizer["dialog.merge.title"], Localizer["dialog.merge.prompt"], names);
        if (idx < 0 || idx >= candidates.Count) return;
        MainVm.MergeIn(Vm, candidates[idx]);
    }

    private void OnSplit(object sender, RoutedEventArgs e)
        => MainVm.SplitBoxCommand.Execute(Vm);

    // ---- 显示/隐藏桌面图标(标题栏快捷按钮,复用全局命令)----
    private void OnToggleDesktopIcons(object sender, RoutedEventArgs e)
        => MainVm.ToggleDesktopIconsCommand.Execute(null);

    private async void OnToggleCollapse(object sender, RoutedEventArgs e)
    {
        if (Vm is null || _collapseAnimationRunning) return;
        _collapseAnimationRunning = true;
        ToggleCollapseBtn.IsEnabled = false;

        var vm = Vm;
        var startHeight = vm.Height;
        var expanding = vm.IsCollapsed;
        var scale = GetDpiScale();
        var headerHeight = HeaderBar.ActualHeight > 0 ? HeaderBar.ActualHeight : 48;
        var collapsedHeight = MeasureCollapsedHeightInPhysicalPixels(headerHeight, scale.Y);
        var targetHeight = expanding
            ? Math.Max(vm.ExpandedHeight, 120)
            : collapsedHeight;

        if (!expanding)
            vm.ExpandedHeight = Math.Max(vm.ExpandedHeight, Math.Max(vm.Height, 120));

        var otherLayouts = MainVm.Boxes
            .Where(other => other.Id != vm.Id)
            .Select(other => new BoxLayoutEntry(
                other.Id, new Rect(other.X, other.Y, other.Width, other.Height)))
            .ToList();
        IReadOnlyDictionary<Guid, double> pushTargets;
        if (expanding)
        {
            var workArea = SystemParametersHelper.WorkingAreaFor(
                vm.X + vm.Width / 2, vm.Y + startHeight / 2);
            var plan = BoxExpansionLayout.CalculateConstrainedPlan(
                new Rect(vm.X, vm.Y, vm.Width, startHeight),
                targetHeight, otherLayouts, workArea);
            targetHeight = plan.Height;
            pushTargets = plan.PushTargets;
        }
        else
        {
            pushTargets = BoxExpansionLayout.CalculatePullTargets(
                new Rect(vm.X, vm.Y, vm.Width, startHeight), targetHeight, otherLayouts);
        }
        var pushed = MainVm.Boxes
            .Where(box => pushTargets.ContainsKey(box.Id))
            .Select(box => (Box: box, StartY: box.Y, TargetY: pushTargets[box.Id]))
            .ToList();

        try
        {
            BeginGeometryAnimation();
            if (expanding)
            {
                PrepareContentAnimation(opacity: 0, offsetY: -10);
                vm.IsCollapsed = false;
            }
            else
            {
                PrepareContentAnimation(opacity: 1, offsetY: 0);
            }

            const double durationMs = 240;
            var watch = System.Diagnostics.Stopwatch.StartNew();
            while (watch.Elapsed.TotalMilliseconds < durationMs)
            {
                var progress = Math.Clamp(watch.Elapsed.TotalMilliseconds / durationMs, 0, 1);
                var eased = 1 - Math.Pow(1 - progress, 3);
                vm.Height = Lerp(startHeight, targetHeight, eased);
                foreach (var entry in pushed)
                    entry.Box.Y = Lerp(entry.StartY, entry.TargetY, eased);
                UpdateContentAnimation(expanding, eased);
                // 约 40fps 足以保持顺滑，同时显著减少 Explorer 子 HWND 重绘压力。
                await Task.Delay(24);
            }

            vm.Height = targetHeight;
            foreach (var entry in pushed)
                entry.Box.Y = entry.TargetY;
            vm.IsCollapsed = !expanding;
            ResetContentAnimation();
        }
        catch (Exception ex)
        {
            App.LogError(ex, "BoxControl.ToggleCollapse");
            vm.IsCollapsed = !expanding;
            vm.Height = targetHeight;
            foreach (var entry in pushed)
                entry.Box.Y = entry.TargetY;
            ResetContentAnimation();
        }
        finally
        {
            EndGeometryAnimation();
            _collapseAnimationRunning = false;
            ToggleCollapseBtn.IsEnabled = true;
            MainVm.ScheduleSave();
            BackdropRefreshRequested?.Invoke(this, EventArgs.Empty);
        }
    }

    private double MeasureCollapsedHeightInPhysicalPixels(double fallbackHeaderHeight, double scaleY)
    {
        // PointToScreen 使用最终设备坐标，能避开 HwndSource 在跨屏时逻辑 DPI 状态滞后的问题。
        try
        {
            UpdateLayout();
            var controlTop = PointToScreen(new Point(0, 0)).Y;
            var headerBottom = HeaderBar.PointToScreen(new Point(0, HeaderBar.ActualHeight)).Y;
            var measured = headerBottom - controlTop;
            if (double.IsFinite(measured) && measured > 1)
                return Math.Ceiling(measured);
        }
        catch
        {
            // 视觉树正在重建时使用同等语义的后备计算。
        }

        return Math.Max(1, Math.Ceiling(fallbackHeaderHeight * Math.Max(1, scaleY)));
    }

    private static void BeginGeometryAnimation() =>
        System.Threading.Interlocked.Increment(ref s_geometryAnimationCount);

    private static void EndGeometryAnimation()
    {
        if (System.Threading.Interlocked.Decrement(ref s_geometryAnimationCount) <= 0)
        {
            System.Threading.Interlocked.Exchange(ref s_geometryAnimationCount, 0);
            GeometryAnimationCompleted?.Invoke(null, EventArgs.Empty);
        }
    }

    private void PrepareContentAnimation(double opacity, double offsetY)
    {
        ItemsScroll.BeginAnimation(OpacityProperty, null);
        ItemsScroll.Opacity = opacity;
        ItemsScroll.RenderTransform = new TranslateTransform(0, offsetY);
        if (TabStrip is not null)
        {
            TabStrip.BeginAnimation(OpacityProperty, null);
            TabStrip.Opacity = opacity;
            TabStrip.RenderTransform = new TranslateTransform(0, offsetY);
        }
    }

    private void UpdateContentAnimation(bool expanding, double progress)
    {
        var opacity = expanding ? progress : 1 - progress;
        var offset = expanding ? -10 * (1 - progress) : -8 * progress;
        ItemsScroll.Opacity = opacity;
        ((TranslateTransform)ItemsScroll.RenderTransform).Y = offset;
        if (TabStrip is not null)
        {
            TabStrip.Opacity = opacity;
            ((TranslateTransform)TabStrip.RenderTransform).Y = offset;
        }
    }

    private void ResetContentAnimation()
    {
        ItemsScroll.BeginAnimation(OpacityProperty, null);
        ItemsScroll.Opacity = 1;
        ItemsScroll.RenderTransform = Transform.Identity;
        if (TabStrip is not null)
        {
            TabStrip.BeginAnimation(OpacityProperty, null);
            TabStrip.Opacity = 1;
            TabStrip.RenderTransform = Transform.Identity;
        }
    }

    private static double Lerp(double from, double to, double progress) =>
        from + (to - from) * progress;

    // ---- 视图模式切换(全局:所有盒子/标签共享)----
    private void OnViewLarge(object sender, RoutedEventArgs e) => SetView(ViewMode.Large);
    private void OnViewMedium(object sender, RoutedEventArgs e) => SetView(ViewMode.Medium);
    private void OnViewSmall(object sender, RoutedEventArgs e) => SetView(ViewMode.Small);
    private void OnViewList(object sender, RoutedEventArgs e) => SetView(ViewMode.List);
    private void OnViewDetail(object sender, RoutedEventArgs e) => SetView(ViewMode.Detail);
    private void OnViewTile(object sender, RoutedEventArgs e) => SetView(ViewMode.Tile);

    private void SetView(ViewMode mode) => MainVm.SetGlobalViewMode(mode);

    // ---- 标签拖拽排序(单击=切换,按住左键拖动=换位)----
    private Point _tabDragOrigin;
    private object? _tabDragData;

    private void OnTabListMouseDown(object sender, MouseButtonEventArgs e)
    {
        _tabDragOrigin = e.GetPosition(null);
        _tabDragData = Ancestor<ListBoxItem>(e.OriginalSource as DependencyObject)?.DataContext;
    }

    private void OnTabListMouseMove(object sender, MouseEventArgs e)
    {
        if (e.LeftButton != MouseButtonState.Pressed || _tabDragData is null) return;
        var pos = e.GetPosition(null);
        if (Math.Abs(pos.X - _tabDragOrigin.X) < SystemParameters.MinimumHorizontalDragDistance &&
            Math.Abs(pos.Y - _tabDragOrigin.Y) < SystemParameters.MinimumVerticalDragDistance) return;

        var data = _tabDragData;
        _tabDragData = null;
        if (data is BoxTab) DragDrop.DoDragDrop(TabList, data, DragDropEffects.Move);
    }

    private void OnTabListDragOver(object sender, DragEventArgs e)
    {
        e.Effects = e.Data.GetDataPresent(typeof(BoxTab)) ? DragDropEffects.Move : DragDropEffects.None;
        e.Handled = true;
    }

    private void OnTabListDrop(object sender, DragEventArgs e)
    {
        if (Vm is null || !e.Data.GetDataPresent(typeof(BoxTab))) return;
        var dragged = e.Data.GetData(typeof(BoxTab)) as BoxTab;
        var target = Ancestor<ListBoxItem>(e.OriginalSource as DependencyObject)?.DataContext as BoxTab;
        if (dragged is null || target is null || ReferenceEquals(dragged, target)) return;
        int oldIdx = Vm.Tabs.IndexOf(dragged);
        int newIdx = Vm.Tabs.IndexOf(target);
        if (oldIdx >= 0 && newIdx >= 0) Vm.Tabs.Move(oldIdx, newIdx);
        MainVm.ScheduleSave();
    }

    /// <summary>沿可视树向上找指定类型的祖先。</summary>
    private static T? Ancestor<T>(DependencyObject? d) where T : DependencyObject
    {
        while (d is not null && d is not T)
            d = System.Windows.Media.VisualTreeHelper.GetParent(d);
        return d as T;
    }
}
