using System.Collections.ObjectModel;
using System.Diagnostics;
using DesktopBox.WinUI.Interop;
using DesktopBox.WinUI.Models;
using Microsoft.UI;
using Microsoft.UI.Input;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Animation;
using Windows.ApplicationModel.DataTransfer;
using Windows.Graphics;
using Windows.Storage.Pickers;
using Windows.System;
using WinRT.Interop;

namespace DesktopBox.WinUI.Views;

public sealed partial class BoxWindow : Window
{
    private enum DockEdge { None, Top, Left, Right }

    public BoxConfig Box { get; private set; }
    public bool IsEdgeHidden => _isEdgeHidden;

    private readonly CustomAcrylicBackdrop _backdrop = new();
    private readonly ObservableCollection<BoxItemConfig> _visibleItems = new();
    private int _activeTab;
    private int _settingsTabIndex;
    private string? _portalCurrent;
    private bool _hovered;
    private bool _syncingControls;
    private DockEdge _dockEdge = DockEdge.None;
    private bool _isEdgeHidden;
    private bool _isAnimatingEdge;
    private bool _isUserDragging;
    private int _restoredX;
    private int _restoredY;
    private FileSystemWatcher? _portalWatcher;
    private CancellationTokenSource? _portalDebounce;
    private CancellationTokenSource? _edgeHideDebounce;
    private CancellationTokenSource? _idleFadeDebounce;
    private Storyboard? _idleFadeStoryboard;
    private Storyboard? _tabSwitchStoryboard;
    private Storyboard? _tabPillStoryboard;
    private readonly List<Button> _tabButtons = new();
    private double _idleTargetOpacity = 1.0;
    private EventHandler<object>? _edgeAnimHandler;
    private Microsoft.UI.Dispatching.DispatcherQueueTimer? _edgeHoverTimer;
    private long _outsideSinceTick;

    public BoxWindow(BoxConfig box)
    {
        Box = box;
        _portalCurrent = box.PortalRoot;
        _restoredX = (int)Math.Round(box.X);
        _restoredY = (int)Math.Round(box.Y);
        InitializeComponent();

        SystemBackdrop = _backdrop;
        ConfigureWindowChrome();

        ItemsGridView.ItemsSource = _visibleItems;
        ApplyViewMode();
        RefreshTabs();
        RefreshItems();
        RefreshAppearance();
        UpdatePortalWatcher();
        Closed += (_, _) =>
        {
            _edgeHoverTimer?.Stop();
            StopEdgeAnimation();
            _idleFadeStoryboard?.Stop();
            _tabSwitchStoryboard?.Stop();
            _tabPillStoryboard?.Stop();
            _idleFadeDebounce?.Cancel();
            _edgeHideDebounce?.Cancel();
            _portalDebounce?.Cancel();
            _portalWatcher?.Dispose();
        };
    }

    private void ConfigureWindowChrome()
    {
        var hwnd = WindowNative.GetWindowHandle(this);
        var windowId = Win32Interop.GetWindowIdFromWindow(hwnd);
        var appWindow = AppWindow.GetFromWindowId(windowId);

        if (appWindow.Presenter is OverlappedPresenter presenter)
        {
            presenter.SetBorderAndTitleBar(true, true);
            presenter.IsResizable = !IsLocked();
            presenter.IsMinimizable = false;
            presenter.IsMaximizable = false;
        }

        ExtendsContentIntoTitleBar = true;
        appWindow.TitleBar.PreferredHeightOption = TitleBarHeightOption.Collapsed;
        SetTitleBar(HeaderBar);

        Win32DesktopHost.InstallHotkeySubclass(
            hwnd,
            () => App.CurrentApp.TogglePeek(),
            () => DispatcherQueue.TryEnqueue(OnExitSizeMove),
            (x, y, w, h) => IsLocked() ? (x, y) : App.CurrentApp.ComputeSnappedPosition(this, x, y, w, h),
            () => DispatcherQueue.TryEnqueue(OnEnterSizeMove),
            HandleEdgeStripClick,
            (edge, l, t, r, b) => IsLocked() ? (l, t, r, b) : App.CurrentApp.HandleResizeFollow(this, edge, l, t, r, b));

        RootGrid.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler(RootGrid_PointerPressed), handledEventsToo: true);

        _syncingControls = true;
        double scale = Win32DesktopHost.GetDpiScale(hwnd);
        int initW = Math.Max(220, (int)Math.Round(Box.Width));
        int initH = Box.IsCollapsed
            ? Math.Max(44, (int)Math.Round(44.0 * scale))
            : Math.Max(140, (int)Math.Round(Box.Height));
        appWindow.MoveAndResize(new RectInt32(
            (int)Math.Round(Box.X),
            (int)Math.Round(Box.Y),
            initW,
            initH));
        if (Box.IsCollapsed)
            Win32DesktopHost.SetClientHeightPx(hwnd, (int)Math.Round(44.0 * scale));
        _syncingControls = false;

        HeaderBar.SizeChanged += (_, _) => UpdateDragRegions();
        RootGrid.Loaded += (_, _) => UpdateDragRegions();

        appWindow.Changed += (_, args) =>
        {
            if (_syncingControls || _isAnimatingEdge || _isEdgeHidden) return;
            if (args.DidPositionChange || args.DidSizeChange)
            {
                Box.X = appWindow.Position.X;
                Box.Y = appWindow.Position.Y;
                _restoredX = appWindow.Position.X;
                _restoredY = appWindow.Position.Y;
                Box.Width = appWindow.Size.Width;
                Box.Height = appWindow.Size.Height;
                if (!Box.IsCollapsed)
                    Box.ExpandedHeight = appWindow.Size.Height;
                App.CurrentApp.ScheduleSave();
            }
        };

        Win32DesktopHost.ConfigureDesktopBoxWindow(hwnd);
    }

    public void ReplaceBoxConfig(BoxConfig updated)
    {
        Box = updated;
        _portalCurrent = updated.PortalRoot;
        _activeTab = Math.Clamp(_activeTab, 0, Math.Max(0, Box.Tabs.Count - 1));
        RefreshTabs();
        RefreshItems();
        RefreshAppearance();
    }

    private bool IsLocked()
        => App.CurrentApp.Config.Settings.LockedBoxIds.Contains(Box.Id);

    private List<BoxItemConfig> CurrentItemList()
        => Box.Tabs.Count > 0 ? Box.Tabs[Math.Clamp(_activeTab, 0, Box.Tabs.Count - 1)].Items : Box.Items;

    public void RefreshAppearance()
    {
        var settings = App.CurrentApp.Config.Settings;
        bool isLight = settings.ThemeMode.Equals("light", StringComparison.OrdinalIgnoreCase)
                       || (settings.ThemeMode.Equals("system", StringComparison.OrdinalIgnoreCase) && Win32DesktopHost.IsSystemLightTheme());
        RootGrid.RequestedTheme = settings.ThemeMode switch
        {
            "light" => ElementTheme.Light,
            "dark" => ElementTheme.Dark,
            _ => ElementTheme.Default
        };

        var material = settings.MaterialStyle ?? (settings.UseAcrylicStyle ? "acrylic" : "solid");
        _backdrop.UpdateAppearance(
            material,
            settings.AcrylicBlurRadius,
            isLight);
        var hwnd = WindowNative.GetWindowHandle(this);
        Win32DesktopHost.ApplyDwmTheme(
            hwnd,
            isLight,
            material.Equals("solid", StringComparison.OrdinalIgnoreCase));

        bool locked = IsLocked();
        if (AppWindow.GetFromWindowId(Win32Interop.GetWindowIdFromWindow(hwnd)).Presenter is OverlappedPresenter presenter)
            presenter.IsResizable = !locked;
        TitleText.Text = (locked ? "🔒 " : string.Empty) + Box.DisplayName;
        PortalBackButton.Visibility = CanPortalUp() ? Visibility.Visible : Visibility.Collapsed;
        CollapseButton.Content = Box.IsCollapsed ? "\uE70D" : "\uE70E";
        ItemsGridView.Visibility = Box.IsCollapsed ? Visibility.Collapsed : Visibility.Visible;
        DetailsHeaderBar.Visibility = !Box.IsCollapsed && Box.ViewMode == 4 ? Visibility.Visible : Visibility.Collapsed;
        if (Box.IsCollapsed && SearchBar.Visibility == Visibility.Visible)
            SearchBar.Visibility = Visibility.Collapsed;
        UpdateDragRegions();

        UpdateIdleFadeState(immediate: false);

        _syncingControls = true;
        LockSwitch.IsOn = locked;
        ViewModeCombo.SelectedIndex = Math.Clamp(Box.ViewMode, 0, 5);
        UpdateMaterialAndThemePills(settings);
        BlurSlider.Value = settings.AcrylicBlurRadius;
        BlurValueText.Text = $"{Math.Round(settings.AcrylicBlurRadius):0}";
        BoxSnapSwitch.IsOn = settings.EnableBoxSnap;
        ResizeFollowSwitch.IsOn = settings.EnableResizeFollow;
        IdleFadeSwitch.IsOn = settings.IdleFadeEnabled;
        EdgeClickSwitch.IsOn = settings.EdgeClickToReveal;
        AutoStartSwitch.IsOn = Win32DesktopHost.IsAutoStartEnabled();
        DeleteBoxButton.IsEnabled = App.CurrentApp.Config.Boxes.Count > 1;
        _syncingControls = false;
    }

    private void RefreshTabs()
    {
        TabButtonsPanel.Children.Clear();
        _tabButtons.Clear();
        if (Box.Tabs.Count == 0 || Box.IsCollapsed)
        {
            TabStripHost.Visibility = Visibility.Collapsed;
            TabActivePill.Opacity = 0;
            return;
        }
        TabStripHost.Visibility = Visibility.Visible;
        for (int i = 0; i < Box.Tabs.Count; i++)
        {
            int idx = i;
            var btn = new Button
            {
                Content = Box.Tabs[i].DisplayName,
                FontSize = 11.5,
                Padding = new Thickness(11, 4, 11, 4),
                CornerRadius = new CornerRadius(8),
                Background = new Microsoft.UI.Xaml.Media.SolidColorBrush(Colors.Transparent),
                BorderThickness = new Thickness(0)
            };
            btn.Click += (_, _) => SelectCategoryTab(idx);
            _tabButtons.Add(btn);
            TabButtonsPanel.Children.Add(btn);
        }

        // Wait for layout pass so button widths/positions are measured before placing the sliding pill.
        DispatcherQueue.TryEnqueue(() => UpdateTabPill(animate: false));
    }

    private void SelectCategoryTab(int nextIndex)
    {
        if (nextIndex < 0 || nextIndex >= Box.Tabs.Count || nextIndex == _activeTab)
            return;

        int prev = _activeTab;
        _activeTab = nextIndex;
        int direction = nextIndex > prev ? 1 : -1;

        UpdateTabPill(animate: true);
        RefreshItems();
        PlayDirectionalTabAnimation(direction);
    }

    private void UpdateTabPill(bool animate)
    {
        if (_tabButtons.Count == 0 || _activeTab < 0 || _activeTab >= _tabButtons.Count)
        {
            TabActivePill.Opacity = 0;
            return;
        }

        for (int i = 0; i < _tabButtons.Count; i++)
        {
            bool active = i == _activeTab;
            _tabButtons[i].Opacity = active ? 1.0 : 0.64;
            _tabButtons[i].FontWeight = active ? Microsoft.UI.Text.FontWeights.SemiBold : Microsoft.UI.Text.FontWeights.Normal;
        }

        var targetBtn = _tabButtons[_activeTab];
        TabButtonsPanel.UpdateLayout();
        if (targetBtn.ActualWidth <= 0) return;

        var pt = targetBtn.TransformToVisual(TabStripCanvas).TransformPoint(new Windows.Foundation.Point(0, 0));
        double targetX = pt.X;
        double targetW = targetBtn.ActualWidth;

        _tabPillStoryboard?.Stop();
        _tabPillStoryboard = null;

        if (!animate || TabActivePill.Opacity < 0.1)
        {
            TabActivePillTransform.X = targetX;
            TabActivePill.Width = targetW;
            TabActivePill.Opacity = 1.0;
            return;
        }

        var ease = new ExponentialEase { Exponent = 5.0, EasingMode = EasingMode.EaseOut };
        var dur = TimeSpan.FromMilliseconds(260);
        var sb = new Storyboard();

        var moveX = new DoubleAnimation { To = targetX, Duration = dur, EasingFunction = ease };
        Storyboard.SetTarget(moveX, TabActivePillTransform);
        Storyboard.SetTargetProperty(moveX, "X");

        var resizeW = new DoubleAnimation
        {
            To = targetW,
            Duration = dur,
            EasingFunction = ease,
            EnableDependentAnimation = true
        };
        Storyboard.SetTarget(resizeW, TabActivePill);
        Storyboard.SetTargetProperty(resizeW, "Width");

        sb.Children.Add(moveX);
        sb.Children.Add(resizeW);
        _tabPillStoryboard = sb;
        sb.Begin();
    }

    private void PlayDirectionalTabAnimation(int direction)
    {
        _tabSwitchStoryboard?.Stop();
        _tabSwitchStoryboard = null;

        // Exponential deceleration gives a flagship crisp burst + silky settle.
        var slideEase = new ExponentialEase { Exponent = 5.5, EasingMode = EasingMode.EaseOut };
        var softEase = new CubicEase { EasingMode = EasingMode.EaseOut };

        var sb = new Storyboard();

        var slideX = new DoubleAnimation
        {
            From = direction * 42.0,
            To = 0.0,
            Duration = TimeSpan.FromMilliseconds(270),
            EasingFunction = slideEase
        };
        Storyboard.SetTarget(slideX, ItemsGridTransform);
        Storyboard.SetTargetProperty(slideX, "TranslateX");

        var scaleX = new DoubleAnimation
        {
            From = 0.982,
            To = 1.0,
            Duration = TimeSpan.FromMilliseconds(240),
            EasingFunction = softEase
        };
        Storyboard.SetTarget(scaleX, ItemsGridTransform);
        Storyboard.SetTargetProperty(scaleX, "ScaleX");

        var scaleY = new DoubleAnimation
        {
            From = 0.982,
            To = 1.0,
            Duration = TimeSpan.FromMilliseconds(240),
            EasingFunction = softEase
        };
        Storyboard.SetTarget(scaleY, ItemsGridTransform);
        Storyboard.SetTargetProperty(scaleY, "ScaleY");

        var fade = new DoubleAnimation
        {
            From = 0.0,
            To = 1.0,
            Duration = TimeSpan.FromMilliseconds(190),
            EasingFunction = softEase
        };
        Storyboard.SetTarget(fade, ItemsGridView);
        Storyboard.SetTargetProperty(fade, "Opacity");

        sb.Children.Add(slideX);
        sb.Children.Add(scaleX);
        sb.Children.Add(scaleY);
        sb.Children.Add(fade);
        _tabSwitchStoryboard = sb;
        sb.Begin();
    }

    private void RefreshItems()
    {
        _visibleItems.Clear();
        if (Box.IsCollapsed) return;

        var query = SearchBar.Visibility == Visibility.Visible ? SearchTextBox.Text.Trim() : string.Empty;
        bool needMeta = Box.ViewMode is 4 or 5;
        foreach (var item in CurrentItemList())
        {
            if (string.IsNullOrEmpty(query) || item.DisplayName.Contains(query, StringComparison.OrdinalIgnoreCase))
            {
                if (needMeta)
                    item.EnsureMetadataLoaded();
                _visibleItems.Add(item);
                if (item.IconSource is null)
                {
                    var captured = item;
                    ShellIconExtractor.PopulateIconAsync(
                        captured.TargetPath,
                        captured.IconCachePath,
                        DispatcherQueue,
                        src => captured.IconSource = src);
                }
            }
        }
    }

    private void UpdatePortalWatcher()
    {
        _portalWatcher?.Dispose();
        _portalWatcher = null;
        if (string.IsNullOrWhiteSpace(_portalCurrent) || !Directory.Exists(_portalCurrent))
            return;

        _portalWatcher = new FileSystemWatcher(_portalCurrent)
        {
            IncludeSubdirectories = false,
            NotifyFilter = NotifyFilters.FileName | NotifyFilters.DirectoryName | NotifyFilters.LastWrite,
            EnableRaisingEvents = true
        };
        FileSystemEventHandler onFs = (_, _) => SchedulePortalRefresh();
        RenamedEventHandler onRenamed = (_, _) => SchedulePortalRefresh();
        _portalWatcher.Created += onFs;
        _portalWatcher.Deleted += onFs;
        _portalWatcher.Renamed += onRenamed;
    }

    private void SchedulePortalRefresh()
    {
        _portalDebounce?.Cancel();
        var cts = new CancellationTokenSource();
        _portalDebounce = cts;
        Task.Delay(350, cts.Token).ContinueWith(t =>
        {
            if (t.IsCanceled || string.IsNullOrWhiteSpace(_portalCurrent) || !Directory.Exists(_portalCurrent))
                return;
            DispatcherQueue.TryEnqueue(() =>
            {
                if (_portalCurrent is null) return;
                Box.Items = CoreBridge.ScanDirectory(_portalCurrent);
                RefreshItems();
            });
        }, TaskScheduler.Default);
    }

    private bool CanPortalUp()
    {
        if (string.IsNullOrWhiteSpace(Box.PortalRoot) || string.IsNullOrWhiteSpace(_portalCurrent))
            return false;
        var root = Path.GetFullPath(Box.PortalRoot).TrimEnd('\\', '/');
        var cur = Path.GetFullPath(_portalCurrent).TrimEnd('\\', '/');
        return !root.Equals(cur, StringComparison.OrdinalIgnoreCase) && Directory.GetParent(cur) is not null;
    }

    private void PortalBackButton_Click(object sender, RoutedEventArgs e)
    {
        if (!CanPortalUp() || _portalCurrent is null) return;
        var parent = Directory.GetParent(_portalCurrent)?.FullName;
        if (parent is null) return;
        Box.Items = CoreBridge.ScanDirectory(parent);
        _portalCurrent = parent;
        UpdatePortalWatcher();
        RefreshItems();
        RefreshAppearance();
    }

    private void ItemsGridView_DoubleTapped(object sender, DoubleTappedRoutedEventArgs e)
    {
        if (ItemsGridView.SelectedItem is not BoxItemConfig item) return;
        if (Box.PortalRoot is not null && item.ItemType == 1 && Directory.Exists(item.TargetPath))
        {
            Box.Items = CoreBridge.ScanDirectory(item.TargetPath);
            _portalCurrent = item.TargetPath;
            UpdatePortalWatcher();
            RefreshItems();
            RefreshAppearance();
            return;
        }
        if (App.CurrentApp.PeekActive)
            App.CurrentApp.TogglePeek(false);
        Win32DesktopHost.OpenTarget(item.TargetPath);
    }

    private void ItemsGridView_RightTapped(object sender, RightTappedRoutedEventArgs e)
    {
        if ((e.OriginalSource as FrameworkElement)?.DataContext is not BoxItemConfig clicked)
            return;

        if (!ItemsGridView.SelectedItems.Contains(clicked))
        {
            ItemsGridView.SelectedItems.Clear();
            ItemsGridView.SelectedItems.Add(clicked);
        }

        var selectedIds = ItemsGridView.SelectedItems
            .OfType<BoxItemConfig>()
            .Select(i => i.Id)
            .ToHashSet();

        ShellContextMenuHost.ShowAsync(clicked.TargetPath, Math.Max(1, selectedIds.Count), DispatcherQueue, action =>
        {
            switch (action)
            {
                case FileContextActionKind.RemoveFromBox:
                    CurrentItemList().RemoveAll(i => selectedIds.Contains(i.Id));
                    RefreshItems();
                    App.CurrentApp.SaveConfig();
                    break;
                case FileContextActionKind.OpenLocation:
                    ShellContextMenuHost.OpenInExplorer(clicked.TargetPath);
                    break;
                case FileContextActionKind.CopyPath:
                    var pkg = new DataPackage();
                    pkg.SetText(clicked.TargetPath);
                    Clipboard.SetContent(pkg);
                    break;
            }
        });
    }

    private void RootGrid_DragOver(object sender, DragEventArgs e)
    {
        if (e.DataView.Contains(StandardDataFormats.StorageItems))
            e.AcceptedOperation = DataPackageOperation.Link;
    }

    private async void RootGrid_Drop(object sender, DragEventArgs e)
    {
        if (!e.DataView.Contains(StandardDataFormats.StorageItems)) return;
        var items = await e.DataView.GetStorageItemsAsync();
        var list = CurrentItemList();
        foreach (var storage in items)
        {
            if (list.Any(i => i.TargetPath.Equals(storage.Path, StringComparison.OrdinalIgnoreCase)))
                continue;
            list.Add(new BoxItemConfig
            {
                Id = Guid.NewGuid().ToString("N"),
                ItemType = storage.IsOfType(Windows.Storage.StorageItemTypes.Folder) ? 1 : 0,
                TargetPath = storage.Path,
                DisplayName = storage.Name,
                Order = list.Count
            });
        }
        RefreshItems();
        App.CurrentApp.SaveConfig();
    }

    private void ApplyViewMode()
    {
        int mode = Math.Clamp(Box.ViewMode, 0, 5);
        string panelKey = mode switch
        {
            1 => "LargeIconsPanel",
            2 => "SmallIconsPanel",
            3 or 4 => "ListPanel",
            5 => "TilesPanel",
            _ => "MediumIconsPanel"
        };
        string templateKey = mode switch
        {
            1 => "LargeIconsTemplate",
            2 => "SmallIconsTemplate",
            3 => "ListTemplate",
            4 => "DetailsTemplate",
            5 => "TilesTemplate",
            _ => "MediumIconsTemplate"
        };

        if (RootGrid.Resources.TryGetValue(panelKey, out var pObj) && pObj is ItemsPanelTemplate panel)
            ItemsGridView.ItemsPanel = panel;
        if (RootGrid.Resources.TryGetValue(templateKey, out var tObj) && tObj is DataTemplate tpl)
            ItemsGridView.ItemTemplate = tpl;

        if (mode is 3 or 4)
        {
            var style = new Style(typeof(GridViewItem));
            style.Setters.Add(new Setter(Control.HorizontalContentAlignmentProperty, HorizontalAlignment.Stretch));
            style.Setters.Add(new Setter(FrameworkElement.MarginProperty, new Thickness(0, 1, 0, 1)));
            ItemsGridView.ItemContainerStyle = style;
        }
        else
        {
            ItemsGridView.ItemContainerStyle = null;
        }

        DetailsHeaderBar.Visibility = !Box.IsCollapsed && mode == 4 ? Visibility.Visible : Visibility.Collapsed;
    }

    private bool HandleEdgeStripClick()
    {
        if (!_isEdgeHidden) return false;
        DispatcherQueue.TryEnqueue(() => AnimateEdgeDock(hide: false));
        return true;
    }

    private void OnEnterSizeMove()
    {
        _isUserDragging = true;
        _edgeHideDebounce?.Cancel();
        StopEdgeAnimation();
        _edgeHoverTimer?.Stop();
        _isEdgeHidden = false;
        App.CurrentApp.BeginMoveDrag(this);
    }

    private void OnExitSizeMove()
    {
        _isUserDragging = false;
        App.CurrentApp.EndMoveDrag();
        App.CurrentApp.EndResizeFollow();
        if (_isAnimatingEdge || IsLocked()) return;
        _isEdgeHidden = false;
        var hwnd = WindowNative.GetWindowHandle(this);
        var appWindow = AppWindow.GetFromWindowId(Win32Interop.GetWindowIdFromWindow(hwnd));
        int x = appWindow.Position.X;
        int y = appWindow.Position.Y;
        int w = appWindow.Size.Width;
        int h = appWindow.Size.Height;

        var insets = Win32DesktopHost.GetFrameInsets(hwnd);
        int visLeft = x + insets.Left;
        int visTop = y + insets.Top;
        int visW = Math.Max(1, w - insets.Left - insets.Right);
        int visRight = visLeft + visW;

        var work = Win32DesktopHost.GetWorkAreaForWindow(hwnd);
        int dockThreshold = (int)Math.Round(8 * Win32DesktopHost.GetDpiScale(hwnd));
        if (!Box.IsCollapsed && Math.Abs(visTop - work.Top) <= dockThreshold)
        {
            _dockEdge = DockEdge.Top;
            _restoredX = x;
            _restoredY = work.Top - insets.Top;
            Win32DesktopHost.SetWindowPosXY(hwnd, _restoredX, _restoredY);
        }
        else if (!Box.IsCollapsed && Math.Abs(visLeft - work.Left) <= dockThreshold)
        {
            _dockEdge = DockEdge.Left;
            _restoredX = work.Left - insets.Left;
            _restoredY = y;
            Win32DesktopHost.SetWindowPosXY(hwnd, _restoredX, _restoredY);
        }
        else if (!Box.IsCollapsed && Math.Abs(visRight - work.Right) <= dockThreshold)
        {
            _dockEdge = DockEdge.Right;
            _restoredX = work.Right - visW - insets.Left;
            _restoredY = y;
            Win32DesktopHost.SetWindowPosXY(hwnd, _restoredX, _restoredY);
        }
        else
        {
            _dockEdge = DockEdge.None;
            _isEdgeHidden = false;
            _restoredX = x;
            _restoredY = y;
        }

        UpdateEdgeHoverMonitor();

        Box.X = _restoredX;
        Box.Y = _restoredY;
        Box.Width = w;
        Box.Height = h;
        if (!Box.IsCollapsed)
            Box.ExpandedHeight = h;
        App.CurrentApp.ScheduleSave();
    }

    private void UpdateEdgeHoverMonitor()
    {
        if (_dockEdge == DockEdge.None)
        {
            _edgeHoverTimer?.Stop();
            _outsideSinceTick = 0;
            return;
        }

        if (_edgeHoverTimer is null)
        {
            _edgeHoverTimer = DispatcherQueue.CreateTimer();
            _edgeHoverTimer.Interval = TimeSpan.FromMilliseconds(40);
            _edgeHoverTimer.Tick += (_, _) => PollDockedCursorState();
        }
        _outsideSinceTick = 0;
        if (!_edgeHoverTimer.IsRunning)
            _edgeHoverTimer.Start();
    }

    private void PollDockedCursorState()
    {
        if (_dockEdge == DockEdge.None || _isAnimatingEdge || _isUserDragging || Box.IsCollapsed) return;
        if (BoxMenuFlyout.IsOpen || SearchBar.Visibility == Visibility.Visible || App.CurrentApp.PeekActive)
        {
            _outsideSinceTick = 0;
            return;
        }

        var hwnd = WindowNative.GetWindowHandle(this);
        if (!Win32DesktopHost.TryGetCursorPos(out int cx, out int cy) ||
            !Win32DesktopHost.TryGetVisibleRect(hwnd, out int l, out int t, out int r, out int b))
        {
            return;
        }

        bool inside = cx >= l && cx <= r && cy >= t && cy <= b;
        if (inside)
        {
            _outsideSinceTick = 0;
            if (_isEdgeHidden && !App.CurrentApp.Config.Settings.EdgeClickToReveal)
                AnimateEdgeDock(hide: false);
        }
        else if (!_isEdgeHidden)
        {
            long now = Environment.TickCount64;
            if (_outsideSinceTick == 0)
                _outsideSinceTick = now;
            else if (now - _outsideSinceTick >= 260)
            {
                _outsideSinceTick = 0;
                AnimateEdgeDock(hide: true);
            }
        }
    }

    private void ScheduleEdgeHide()
    {
        if (_dockEdge == DockEdge.None || _isEdgeHidden || Box.IsCollapsed) return;
        if (BoxMenuFlyout.IsOpen || SearchBar.Visibility == Visibility.Visible || App.CurrentApp.PeekActive) return;

        _edgeHideDebounce?.Cancel();
        var cts = new CancellationTokenSource();
        _edgeHideDebounce = cts;
        Task.Delay(260, cts.Token).ContinueWith(t =>
        {
            if (t.IsCanceled) return;
            DispatcherQueue.TryEnqueue(() =>
            {
                if (!_hovered && _dockEdge != DockEdge.None && !_isEdgeHidden && !BoxMenuFlyout.IsOpen)
                    AnimateEdgeDock(hide: true);
            });
        }, TaskScheduler.Default);
    }

    private void AnimateEdgeDock(bool hide)
    {
        if (_dockEdge == DockEdge.None) return;
        var hwnd = WindowNative.GetWindowHandle(this);
        var appWindow = AppWindow.GetFromWindowId(Win32Interop.GetWindowIdFromWindow(hwnd));
        var insets = Win32DesktopHost.GetFrameInsets(hwnd);
        int startX = appWindow.Position.X;
        int startY = appWindow.Position.Y;
        int w = appWindow.Size.Width;
        int h = appWindow.Size.Height;
        int visW = Math.Max(1, w - insets.Left - insets.Right);
        int visH = Math.Max(1, h - insets.Top - insets.Bottom);
        double scale = RootGrid.XamlRoot?.RasterizationScale ?? Win32DesktopHost.GetDpiScale(hwnd);
        int peekPx = Math.Max(8, (int)Math.Round(8.0 * scale));
        var work = Win32DesktopHost.GetWorkAreaForWindow(hwnd);

        int endX = _restoredX;
        int endY = _restoredY;
        if (hide)
        {
            switch (_dockEdge)
            {
                case DockEdge.Top:
                    endY = work.Top - visH + peekPx - insets.Top;
                    break;
                case DockEdge.Left:
                    endX = work.Left - visW + peekPx - insets.Left;
                    break;
                case DockEdge.Right:
                    endX = work.Right - peekPx - insets.Left;
                    break;
            }
        }

        StopEdgeAnimation();
        _isAnimatingEdge = true;
        _isEdgeHidden = hide;

        if (hide)
            UpdateDragRegions();

        long startTs = Stopwatch.GetTimestamp();
        double freqMs = Stopwatch.Frequency / 1000.0;
        double durationMs = hide ? 180.0 : 150.0;
        int lastX = startX;
        int lastY = startY;

        EventHandler<object>? handler = null;
        handler = (_, _) =>
        {
            double elapsedMs = (Stopwatch.GetTimestamp() - startTs) / freqMs;
            double p = Math.Clamp(elapsedMs / durationMs, 0.0, 1.0);
            double ease = 1.0 - Math.Pow(1.0 - p, 3.0);
            int nx = (int)Math.Round(startX + (endX - startX) * ease);
            int ny = (int)Math.Round(startY + (endY - startY) * ease);
            if (nx != lastX || ny != lastY)
            {
                lastX = nx;
                lastY = ny;
                Win32DesktopHost.SetWindowPosXY(hwnd, nx, ny);
            }
            if (p >= 1.0)
            {
                StopEdgeAnimation();
                UpdateDragRegions();
            }
        };
        _edgeAnimHandler = handler;
        CompositionTarget.Rendering += handler;
    }

    private void StopEdgeAnimation()
    {
        if (_edgeAnimHandler is not null)
        {
            CompositionTarget.Rendering -= _edgeAnimHandler;
            _edgeAnimHandler = null;
        }
        _isAnimatingEdge = false;
    }

    private void UpdateIdleFadeState(bool immediate)
    {
        var settings = App.CurrentApp.Config.Settings;
        bool shouldFade = settings.IdleFadeEnabled
                          && !_hovered
                          && !_isUserDragging
                          && !BoxMenuFlyout.IsOpen
                          && SearchBar.Visibility != Visibility.Visible
                          && !App.CurrentApp.PeekActive;

        _idleFadeDebounce?.Cancel();

        if (!shouldFade)
        {
            AnimateIdleOpacity(1.0, durationMs: immediate ? 0 : 180, fadingOut: false);
            return;
        }

        if (immediate)
        {
            AnimateIdleOpacity(0.42, durationMs: 0, fadingOut: true);
            return;
        }

        // Gentle 420ms grace delay before breathing smoothly into idle opacity.
        var cts = new CancellationTokenSource();
        _idleFadeDebounce = cts;
        Task.Delay(420, cts.Token).ContinueWith(t =>
        {
            if (t.IsCanceled) return;
            DispatcherQueue.TryEnqueue(() =>
            {
                var cur = App.CurrentApp.Config.Settings;
                bool stillShouldFade = cur.IdleFadeEnabled
                                       && !_hovered
                                       && !_isUserDragging
                                       && !BoxMenuFlyout.IsOpen
                                       && SearchBar.Visibility != Visibility.Visible
                                       && !App.CurrentApp.PeekActive;
                if (stillShouldFade)
                    AnimateIdleOpacity(0.42, durationMs: 520, fadingOut: true);
            });
        }, TaskScheduler.Default);
    }

    private void AnimateIdleOpacity(double targetOpacity, double durationMs, bool fadingOut)
    {
        if (Math.Abs(_idleTargetOpacity - targetOpacity) < 0.001 && Math.Abs(RootGrid.Opacity - targetOpacity) < 0.005)
            return;

        _idleTargetOpacity = targetOpacity;
        double currentOpacity = RootGrid.Opacity;
        _idleFadeStoryboard?.Stop();
        _idleFadeStoryboard = null;
        RootGrid.Opacity = currentOpacity;

        if (durationMs <= 1)
        {
            RootGrid.Opacity = targetOpacity;
            return;
        }

        EasingFunctionBase ease = fadingOut
            ? new QuadraticEase { EasingMode = EasingMode.EaseInOut }
            : new CubicEase { EasingMode = EasingMode.EaseOut };

        var anim = new DoubleAnimation
        {
            From = currentOpacity,
            To = targetOpacity,
            Duration = TimeSpan.FromMilliseconds(durationMs),
            EasingFunction = ease
        };
        Storyboard.SetTarget(anim, RootGrid);
        Storyboard.SetTargetProperty(anim, "Opacity");

        var sb = new Storyboard();
        sb.Children.Add(anim);
        _idleFadeStoryboard = sb;
        sb.Begin();
    }

    private void RootGrid_PointerEntered(object sender, PointerRoutedEventArgs e)
    {
        _hovered = true;
        _edgeHideDebounce?.Cancel();
        if (_isEdgeHidden && !App.CurrentApp.Config.Settings.EdgeClickToReveal)
            AnimateEdgeDock(hide: false);
        if (App.CurrentApp.Config.Settings.IdleFadeEnabled)
            UpdateIdleFadeState(immediate: false);
    }

    private void RootGrid_PointerExited(object sender, PointerRoutedEventArgs e)
    {
        _hovered = false;
        if (_dockEdge != DockEdge.None && !_isEdgeHidden)
            ScheduleEdgeHide();
        if (App.CurrentApp.Config.Settings.IdleFadeEnabled)
            UpdateIdleFadeState(immediate: false);
    }

    private void RootGrid_PointerPressed(object sender, PointerRoutedEventArgs e)
    {
        if (_isEdgeHidden)
            AnimateEdgeDock(hide: false);
    }

    private void UpdateDragRegions()
    {
        try
        {
            if (IsLocked() || _isEdgeHidden)
                SetTitleBar(null);
            else
                SetTitleBar(HeaderBar);
        }
        catch (Exception ex)
        {
            App.LogError("BoxWindow.UpdateDragRegions", ex);
        }
    }

    private void RootGrid_KeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.F &&
            InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control).HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down))
        {
            ToggleSearch_Click(sender, e);
            e.Handled = true;
            return;
        }
        if (e.Key == VirtualKey.Escape)
        {
            if (App.CurrentApp.PeekActive) { App.CurrentApp.TogglePeek(false); return; }
            if (SearchBar.Visibility == Visibility.Visible)
            {
                SearchBar.Visibility = Visibility.Collapsed;
                SearchTextBox.Text = string.Empty;
                RefreshItems();
                return;
            }
            ItemsGridView.SelectedItems.Clear();
        }
        else if (e.Key == VirtualKey.Back && CanPortalUp() && SearchBar.Visibility != Visibility.Visible)
        {
            PortalBackButton_Click(sender, e);
        }
        else if (e.Key == VirtualKey.Enter && ItemsGridView.SelectedItems.Count > 0 && SearchBar.Visibility != Visibility.Visible)
        {
            foreach (var item in ItemsGridView.SelectedItems.OfType<BoxItemConfig>().Take(5))
                Win32DesktopHost.OpenTarget(item.TargetPath);
        }
        else if (e.Key == VirtualKey.Delete && ItemsGridView.SelectedItems.Count > 0)
        {
            var ids = ItemsGridView.SelectedItems.OfType<BoxItemConfig>().Select(i => i.Id).ToHashSet();
            CurrentItemList().RemoveAll(i => ids.Contains(i.Id));
            RefreshItems();
            App.CurrentApp.SaveConfig();
        }
    }

    private void CollapseButton_Click(object sender, RoutedEventArgs e)
    {
        Box.IsCollapsed = !Box.IsCollapsed;
        var hwnd = WindowNative.GetWindowHandle(this);
        var appWindow = AppWindow.GetFromWindowId(Win32Interop.GetWindowIdFromWindow(hwnd));
        double scale = RootGrid.XamlRoot?.RasterizationScale ?? Win32DesktopHost.GetDpiScale(hwnd);
        var cur = appWindow.Size;
        _syncingControls = true;
        if (!Box.IsCollapsed)
        {
            appWindow.Resize(new SizeInt32(cur.Width, Math.Max(160, (int)Math.Round(Box.ExpandedHeight))));
        }
        else
        {
            Box.ExpandedHeight = cur.Height;
            Win32DesktopHost.SetClientHeightPx(hwnd, (int)Math.Round(44.0 * scale));
        }
        Box.Height = appWindow.Size.Height;
        _syncingControls = false;
        RefreshTabs();
        RefreshItems();
        RefreshAppearance();
        App.CurrentApp.SaveConfig();
    }

    private void DesktopIconsButton_Click(object sender, RoutedEventArgs e) => Win32DesktopHost.ToggleDesktopIcons();
    private void NewBox_Click(object sender, RoutedEventArgs e) => App.CurrentApp.AddNewBox();
    private void TidyDesktop_Click(object sender, RoutedEventArgs e) => App.CurrentApp.TidyDesktop();
    private void SystemIcons_Click(object sender, RoutedEventArgs e) => App.CurrentApp.AddSystemIconsBox();
    private void Peek_Click(object sender, RoutedEventArgs e) { BoxMenuFlyout.Hide(); App.CurrentApp.TogglePeek(); }
    private void DeleteBox_Click(object sender, RoutedEventArgs e) { BoxMenuFlyout.Hide(); App.CurrentApp.RemoveBox(this); }

    private async void FolderPortal_Click(object sender, RoutedEventArgs e)
    {
        BoxMenuFlyout.Hide();
        var picker = new FolderPicker();
        picker.FileTypeFilter.Add("*");
        InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));
        var folder = await picker.PickSingleFolderAsync();
        if (folder is not null)
            App.CurrentApp.AddFolderPortalBox(folder.Path);
    }

    private void ToggleSearch_Click(object sender, RoutedEventArgs e)
    {
        BoxMenuFlyout.Hide();
        bool show = SearchBar.Visibility != Visibility.Visible;
        SearchBar.Visibility = show ? Visibility.Visible : Visibility.Collapsed;
        if (!show) SearchTextBox.Text = string.Empty;
        else SearchTextBox.Focus(FocusState.Programmatic);
        RefreshItems();
    }

    private void SearchTextBox_TextChanged(object sender, TextChangedEventArgs e) => RefreshItems();

    private void LockSwitch_Toggled(object sender, RoutedEventArgs e)
    {
        if (_syncingControls) return;
        var locked = App.CurrentApp.Config.Settings.LockedBoxIds;
        if (LockSwitch.IsOn && !locked.Contains(Box.Id)) locked.Add(Box.Id);
        else if (!LockSwitch.IsOn) locked.Remove(Box.Id);
        RefreshAppearance();
        App.CurrentApp.SaveConfig();
    }

    private void ViewModeCombo_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_syncingControls || ViewModeCombo.SelectedItem is not ComboBoxItem item) return;
        if (!int.TryParse(item.Tag?.ToString(), out int mode)) return;
        Box.ViewMode = Math.Clamp(mode, 0, 5);
        ApplyViewMode();
        RefreshItems();
        App.CurrentApp.SaveConfig();
    }

    private void BoxSnapSwitch_Toggled(object sender, RoutedEventArgs e)
    {
        if (_syncingControls) return;
        App.CurrentApp.Config.Settings.EnableBoxSnap = BoxSnapSwitch.IsOn;
        App.CurrentApp.SaveConfig();
    }

    private void ResizeFollowSwitch_Toggled(object sender, RoutedEventArgs e)
    {
        if (_syncingControls) return;
        App.CurrentApp.Config.Settings.EnableResizeFollow = ResizeFollowSwitch.IsOn;
        App.CurrentApp.SaveConfig();
    }

    private void BoxMenuFlyout_Opened(object? sender, object e)
    {
        SettingsTitleText.Text = Box.DisplayName;
        UpdateIdleFadeState(immediate: false);
        SwitchSettingsTab(_settingsTabIndex, animate: false);

        // Smooth Fluent 2 drop-in + scale-up entrance animation.
        var ease = new CubicEase { EasingMode = EasingMode.EaseOut };
        var dur = TimeSpan.FromMilliseconds(210);
        var sb = new Storyboard();

        var fade = new DoubleAnimation { From = 0.0, To = 1.0, Duration = dur, EasingFunction = ease };
        Storyboard.SetTarget(fade, SettingsRoot);
        Storyboard.SetTargetProperty(fade, "Opacity");

        var slideY = new DoubleAnimation { From = -8.0, To = 0.0, Duration = dur, EasingFunction = ease };
        Storyboard.SetTarget(slideY, SettingsRootTransform);
        Storyboard.SetTargetProperty(slideY, "TranslateY");

        var scaleX = new DoubleAnimation { From = 0.975, To = 1.0, Duration = dur, EasingFunction = ease };
        Storyboard.SetTarget(scaleX, SettingsRootTransform);
        Storyboard.SetTargetProperty(scaleX, "ScaleX");

        var scaleY = new DoubleAnimation { From = 0.975, To = 1.0, Duration = dur, EasingFunction = ease };
        Storyboard.SetTarget(scaleY, SettingsRootTransform);
        Storyboard.SetTargetProperty(scaleY, "ScaleY");

        sb.Children.Add(fade);
        sb.Children.Add(slideY);
        sb.Children.Add(scaleX);
        sb.Children.Add(scaleY);
        sb.Begin();
    }

    private void BoxMenuFlyout_Closed(object? sender, object e)
    {
        UpdateIdleFadeState(immediate: false);
    }

    private void SettingsTab_Click(object sender, RoutedEventArgs e)
    {
        if (sender is not Button btn || !int.TryParse(btn.Tag?.ToString(), out int next)) return;
        if (next == _settingsTabIndex) return;
        SwitchSettingsTab(next, animate: true);
    }

    private void SwitchSettingsTab(int nextIndex, bool animate)
    {
        int prev = _settingsTabIndex;
        _settingsTabIndex = Math.Clamp(nextIndex, 0, 2);

        PanelQuick.Visibility = _settingsTabIndex == 0 ? Visibility.Visible : Visibility.Collapsed;
        PanelLook.Visibility = _settingsTabIndex == 1 ? Visibility.Visible : Visibility.Collapsed;
        PanelBehavior.Visibility = _settingsTabIndex == 2 ? Visibility.Visible : Visibility.Collapsed;

        TabQuickBtn.Opacity = _settingsTabIndex == 0 ? 1.0 : 0.62;
        TabLookBtn.Opacity = _settingsTabIndex == 1 ? 1.0 : 0.62;
        TabBehaviorBtn.Opacity = _settingsTabIndex == 2 ? 1.0 : 0.62;

        double segW = SettingsTabTrack.ActualWidth > 0 ? SettingsTabTrack.ActualWidth / 3.0 : 102.0;
        double targetX = _settingsTabIndex * segW;

        if (!animate)
        {
            SettingsTabPillTransform.X = targetX;
            SettingsContentTransform.X = 0;
            SettingsContentHost.Opacity = 1.0;
            return;
        }

        var ease = new CubicEase { EasingMode = EasingMode.EaseOut };
        var sb = new Storyboard();

        var pillAnim = new DoubleAnimation
        {
            To = targetX,
            Duration = TimeSpan.FromMilliseconds(200),
            EasingFunction = ease
        };
        Storyboard.SetTarget(pillAnim, SettingsTabPillTransform);
        Storyboard.SetTargetProperty(pillAnim, "X");

        double slideFrom = _settingsTabIndex > prev ? 14.0 : -14.0;
        var contentSlide = new DoubleAnimation
        {
            From = slideFrom,
            To = 0.0,
            Duration = TimeSpan.FromMilliseconds(185),
            EasingFunction = ease
        };
        Storyboard.SetTarget(contentSlide, SettingsContentTransform);
        Storyboard.SetTargetProperty(contentSlide, "X");

        var contentFade = new DoubleAnimation
        {
            From = 0.0,
            To = 1.0,
            Duration = TimeSpan.FromMilliseconds(185),
            EasingFunction = ease
        };
        Storyboard.SetTarget(contentFade, SettingsContentHost);
        Storyboard.SetTargetProperty(contentFade, "Opacity");

        sb.Children.Add(pillAnim);
        sb.Children.Add(contentSlide);
        sb.Children.Add(contentFade);
        sb.Begin();
    }

    private void UpdateMaterialAndThemePills(AppSettings settings)
    {
        var accent = Application.Current.Resources["AccentButtonStyle"] as Style;
        var normal = Application.Current.Resources["DefaultButtonStyle"] as Style;

        var mat = (settings.MaterialStyle ?? (settings.UseAcrylicStyle ? "acrylic" : "solid")).ToLowerInvariant();
        MatAcrylicBtn.Style = (mat != "liquidglass" && mat != "glass" && mat != "solid") ? accent : normal;
        MatGlassBtn.Style = (mat is "liquidglass" or "glass") ? accent : normal;
        MatSolidBtn.Style = (mat == "solid") ? accent : normal;

        var theme = settings.ThemeMode.ToLowerInvariant();
        ThemeDarkBtn.Style = (theme != "light" && theme != "system") ? accent : normal;
        ThemeLightBtn.Style = (theme == "light") ? accent : normal;
        ThemeSystemBtn.Style = (theme == "system") ? accent : normal;
    }

    private void MaterialPill_Click(object sender, RoutedEventArgs e)
    {
        if (sender is not Button btn) return;
        App.CurrentApp.Config.Settings.MaterialStyle = btn.Tag?.ToString() ?? "acrylic";
        App.CurrentApp.Config.Settings.UseAcrylicStyle = App.CurrentApp.Config.Settings.MaterialStyle != "solid";
        App.CurrentApp.BroadcastAppearance();
    }

    private void ThemePill_Click(object sender, RoutedEventArgs e)
    {
        if (sender is not Button btn) return;
        App.CurrentApp.Config.Settings.ThemeMode = btn.Tag?.ToString() ?? "dark";
        App.CurrentApp.BroadcastAppearance();
    }

    private void BlurSlider_ValueChanged(object sender, Microsoft.UI.Xaml.Controls.Primitives.RangeBaseValueChangedEventArgs e)
    {
        BlurValueText.Text = $"{Math.Round(e.NewValue):0}";
        if (_syncingControls) return;
        App.CurrentApp.Config.Settings.AcrylicBlurRadius = (float)e.NewValue;
        App.CurrentApp.BroadcastAppearance();
    }

    private void Sort_Click(object sender, RoutedEventArgs e)
    {
        if (sender is not Button btn || !int.TryParse(btn.Tag?.ToString(), out int field)) return;
        var sorted = CoreBridge.SortItems(CurrentItemList(), field, false);
        var target = CurrentItemList();
        target.Clear();
        target.AddRange(sorted);
        RefreshItems();
        App.CurrentApp.SaveConfig();
    }

    private void IdleFadeSwitch_Toggled(object sender, RoutedEventArgs e)
    {
        if (_syncingControls) return;
        App.CurrentApp.Config.Settings.IdleFadeEnabled = IdleFadeSwitch.IsOn;
        App.CurrentApp.BroadcastAppearance();
    }

    private void EdgeClickSwitch_Toggled(object sender, RoutedEventArgs e)
    {
        if (_syncingControls) return;
        App.CurrentApp.Config.Settings.EdgeClickToReveal = EdgeClickSwitch.IsOn;
        App.CurrentApp.SaveConfig();
    }

    private void AutoStartSwitch_Toggled(object sender, RoutedEventArgs e)
    {
        if (_syncingControls) return;
        Win32DesktopHost.SetAutoStartEnabled(AutoStartSwitch.IsOn);
    }

    private void AddRule_Click(object sender, RoutedEventArgs e)
    {
        var pat = RulePatternBox.Text.Trim();
        var tab = RuleTabBox.Text.Trim();
        if (string.IsNullOrEmpty(pat) || string.IsNullOrEmpty(tab)) return;
        App.CurrentApp.Config.Settings.OrganizeRules.Add(new OrganizeRule { Pattern = pat, TabName = tab });
        RulePatternBox.Text = string.Empty;
        RuleTabBox.Text = string.Empty;
        App.CurrentApp.TidyDesktop();
    }
}
