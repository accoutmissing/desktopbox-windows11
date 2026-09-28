using System;
using CommunityToolkit.Mvvm.ComponentModel;
using DesktopBox.Services;

namespace DesktopBox.ViewModels;

public partial class SettingsViewModel : ObservableObject
{
    private readonly IStartupService _startup;
    private readonly IThemeService _theme;
    private readonly IPersistenceService _store;
    private readonly ILocalizerService _localizer;
    private bool _persistedFollowSystemTheme;
    private bool _persistedIsDark;
    private string _persistedLanguage = "auto";
    private bool _persistedAutoStart;
    private bool _persistedEnableBoxSnap;
    private bool _persistedUseAcrylicStyle;
    private bool _persistedEnableLiveAcrylicInteraction;
    private bool _persistedEnableResizeFollow;
    private bool _isRollingBack;

    public event EventHandler<Exception>? PersistenceFailed;

    [ObservableProperty] private bool _autoStart;
    [ObservableProperty] private bool _followSystemTheme;
    [ObservableProperty] private bool _isDark;
    [ObservableProperty] private string _language = "auto";
    [ObservableProperty] private bool _enableBoxSnap;
    [ObservableProperty] private bool _useAcrylicStyle = true;
    [ObservableProperty] private bool _enableLiveAcrylicInteraction = true;
    [ObservableProperty] private bool _enableResizeFollow = true;

    /// <summary>语言下拉选中索引:0=auto(跟随系统), 1=简体中文, 2=English。</summary>
    public int LangIndex
    {
        get => Language switch { "zh-CN" => 1, "en-US" => 2, _ => 0 };
        set => Language = value switch { 1 => "zh-CN", 2 => "en-US", _ => "auto" };
    }

    public SettingsViewModel(IStartupService startup, IThemeService theme, IPersistenceService store, ILocalizerService localizer)
    {
        _startup = startup;
        _theme = theme;
        _store = store;
        _localizer = localizer;

        var cfg = store.Load();
        // Prefer live registry state; config is a durable preference used to re-apply after upgrades/moves.
        _autoStart = startup.IsEnabled() || cfg.Settings.AutoStart;
        _followSystemTheme = cfg.Settings.FollowSystemTheme;
        _isDark = _followSystemTheme ? _theme.IsSystemDark()
            : cfg.Settings.Theme.Equals("Dark", StringComparison.OrdinalIgnoreCase);
        _language = string.IsNullOrEmpty(cfg.Settings.Language) ? "auto" : cfg.Settings.Language;
        _enableBoxSnap = cfg.Settings.EnableBoxSnap;
        _useAcrylicStyle = cfg.Settings.UseAcrylicStyle;
        _enableLiveAcrylicInteraction = cfg.Settings.EnableLiveAcrylicInteraction;
        _enableResizeFollow = cfg.Settings.EnableResizeFollow;
        _persistedFollowSystemTheme = _followSystemTheme;
        _persistedIsDark = _isDark;
        _persistedLanguage = _language;
        _persistedAutoStart = _autoStart;
        _persistedEnableBoxSnap = _enableBoxSnap;
        _persistedUseAcrylicStyle = _useAcrylicStyle;
        _persistedEnableLiveAcrylicInteraction = _enableLiveAcrylicInteraction;
        _persistedEnableResizeFollow = _enableResizeFollow;
    }

    partial void OnAutoStartChanged(bool value)
    {
        if (_isRollingBack) return;
        try
        {
            if (value) _startup.Enable();
            else _startup.Disable();

            var cfg = _store.Load();
            cfg.Settings.AutoStart = value;
            _store.Save(cfg);
            _persistedAutoStart = value;
        }
        catch (Exception ex)
        {
            _isRollingBack = true;
            try { AutoStart = _persistedAutoStart; }
            finally { _isRollingBack = false; }
            ReportPersistenceFailure(ex);
        }
    }

    partial void OnFollowSystemThemeChanged(bool value)
    {
        if (!_isRollingBack) ApplyChanges();
    }

    partial void OnIsDarkChanged(bool value)
    {
        if (!_isRollingBack && !FollowSystemTheme) ApplyChanges();
    }

    partial void OnLanguageChanged(string value)
    {
        if (_isRollingBack) return;
        try
        {
            // Persist before applying so a failed write cannot leave UI and disk disagreeing.
            var cfg = _store.Load();
            cfg.Settings.Language = value;
            _store.Save(cfg);
            _persistedLanguage = value;
            _localizer.Apply(value);
        }
        catch (Exception ex)
        {
            _isRollingBack = true;
            try { Language = _persistedLanguage; }
            finally { _isRollingBack = false; }
            OnPropertyChanged(nameof(LangIndex));
            ReportPersistenceFailure(ex);
        }
    }

    partial void OnEnableBoxSnapChanged(bool value)
    {
        if (_isRollingBack) return;
        try
        {
            var cfg = _store.Load();
            cfg.Settings.EnableBoxSnap = value;
            _store.Save(cfg);
            _persistedEnableBoxSnap = value;
        }
        catch (Exception ex)
        {
            _isRollingBack = true;
            try { EnableBoxSnap = _persistedEnableBoxSnap; }
            finally { _isRollingBack = false; }
            ReportPersistenceFailure(ex);
        }
    }

    partial void OnUseAcrylicStyleChanged(bool value)
    {
        if (_isRollingBack) return;
        try
        {
            var cfg = _store.Load();
            cfg.Settings.UseAcrylicStyle = value;
            _store.Save(cfg);
            _persistedUseAcrylicStyle = value;
        }
        catch (Exception ex)
        {
            _isRollingBack = true;
            try { UseAcrylicStyle = _persistedUseAcrylicStyle; }
            finally { _isRollingBack = false; }
            ReportPersistenceFailure(ex);
        }
    }

    partial void OnEnableResizeFollowChanged(bool value)
    {
        if (_isRollingBack) return;
        try
        {
            var cfg = _store.Load();
            cfg.Settings.EnableResizeFollow = value;
            _store.Save(cfg);
            _persistedEnableResizeFollow = value;
        }
        catch (Exception ex)
        {
            _isRollingBack = true;
            try { EnableResizeFollow = _persistedEnableResizeFollow; }
            finally { _isRollingBack = false; }
            ReportPersistenceFailure(ex);
        }
    }

    partial void OnEnableLiveAcrylicInteractionChanged(bool value)
    {
        if (_isRollingBack) return;
        try
        {
            var cfg = _store.Load();
            cfg.Settings.EnableLiveAcrylicInteraction = value;
            _store.Save(cfg);
            _persistedEnableLiveAcrylicInteraction = value;
        }
        catch (Exception ex)
        {
            _isRollingBack = true;
            try { EnableLiveAcrylicInteraction = _persistedEnableLiveAcrylicInteraction; }
            finally { _isRollingBack = false; }
            ReportPersistenceFailure(ex);
        }
    }

    public void ApplyChanges()
    {
        try
        {
            var cfg = _store.Load();
            cfg.Settings.FollowSystemTheme = FollowSystemTheme;
            if (!FollowSystemTheme) cfg.Settings.Theme = IsDark ? "Dark" : "Light";
            _store.Save(cfg);
            _persistedFollowSystemTheme = FollowSystemTheme;
            _persistedIsDark = IsDark;
        }
        catch (Exception ex)
        {
            _isRollingBack = true;
            try
            {
                FollowSystemTheme = _persistedFollowSystemTheme;
                IsDark = _persistedIsDark;
            }
            finally { _isRollingBack = false; }
            ReportPersistenceFailure(ex);
            return;
        }

        if (FollowSystemTheme)
        {
            _theme.ApplySystem();
        }
        else
        {
            _theme.StopFollowingSystem();
            _theme.Apply(IsDark ? "Dark" : "Light");
        }
    }

    private void ReportPersistenceFailure(Exception exception)
    {
        App.LogError(exception, "SettingsViewModel.Save");
        PersistenceFailed?.Invoke(this, exception);
    }
}
