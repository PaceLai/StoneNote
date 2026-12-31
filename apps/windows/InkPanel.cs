using System;
using Microsoft.UI.Xaml;
using Windows.System;
using static StoneNote.Native;

namespace StoneNote;

public sealed partial class MainWindow
{
    private bool editing;
    private bool settingsChanged;
    // WinUI can round XAML slider values to float. Preserve the document's
    // exact exponent across unrelated tool changes and document switches.
    private double gammaValue = 1.6;
    // Coalesce slider events. Each application is atomic at a frame boundary.
    private readonly DispatcherTimer settingsTimer = new() { Interval = TimeSpan.FromMilliseconds(40) };
    private readonly DispatcherTimer filterSaveTimer = new() { Interval = TimeSpan.FromMilliseconds(300) };

    private void SetupPressureFilter()
    {
        FilterPressure.IsOn = prefs.FilterPressure;
        DeadZone.Value = Math.Clamp(prefs.DeadZonePermille, 0, 500) / 10.0;
        RemapPressure.IsChecked = prefs.RemapPressure;
        UpdatePressureFilter();
        FilterPressure.Toggled += (_, _) => UpdatePressureFilter();
        DeadZone.ValueChanged += (_, _) => UpdatePressureFilter();
        RemapPressure.Click += (_, _) => UpdatePressureFilter();
        filterSaveTimer.Tick += (_, _) => FlushPressureFilter();
    }

    private void UpdatePressureFilter()
    {
        if (editing || closed) return;
        prefs.FilterPressure = FilterPressure.IsOn;
        prefs.DeadZonePermille = (int)Math.Round(DeadZone.Value * 10);
        prefs.RemapPressure = RemapPressure.IsChecked == true;
        DeadZoneText.Text = $"{prefs.DeadZonePermille / 10.0:0.0}%";
        FilterControls.Visibility = prefs.FilterPressure ? Visibility.Visible : Visibility.Collapsed;
        if (session == 0) return;
        ApplyPressureFilter();
        filterSaveTimer.Stop();
        filterSaveTimer.Start();
    }

    private void ApplyPressureFilter()
    {
        if (sn_pressure_filter(session, prefs.FilterPressure ? prefs.DeadZonePermille : 0,
            prefs.RemapPressure ? 1 : 0, text) < 0) Fail(Message());
    }

    private void FlushPressureFilter()
    {
        if (!filterSaveTimer.IsEnabled) return;
        filterSaveTimer.Stop();
        SaveToolbar();
    }

    private void SetupInkPanel()
    {
        BrushChoice.SelectedIndex = PressureChoice.SelectedIndex = 0;
        GeometryChoice.SelectedIndex = 1;
        Shortcut(VirtualKey.F8, () => ToggleInkPanel(this, null!));
        Shortcut(VirtualKey.F9, SwitchGeometry);
        GeometryChoice.SelectionChanged += (_, _) => SettingsChanged();
        BrushChoice.SelectionChanged += (_, _) => SettingsChanged();
        PressureChoice.SelectionChanged += (_, _) => SettingsChanged();
        SmoothingEdges.Toggled += (_, _) => SettingsChanged();
        LightWidth.ValueChanged += (_, _) => SettingsChanged(true);
        HeavyWidth.ValueChanged += (_, _) => SettingsChanged();
        FixedWidth.ValueChanged += (_, _) => SettingsChanged();
        Exponent.ValueChanged += (_, _) =>
        {
            if (editing) return;
            gammaValue = Math.Round(Exponent.Value, 2);
            SettingsChanged();
        };
        settingsTimer.Tick += (_, _) =>
        {
            settingsTimer.Stop();
            if (settingsChanged) Tick();
        };
        SettingsChanged();
    }

    private void RestoreAppearance()
    {
        var info = FileInfoFor(CurrentSlot);
        editing = true;
        PressureChoice.SelectedIndex = info.Pressure;
        gammaValue = info.Gamma;
        Exponent.Value = info.Gamma;
        GeometryChoice.SelectedIndex = info.Geometry;
        UpdateInkLabels();
        editing = false;
        settingsChanged = false;
        settingsTimer.Stop();
    }

    private void SettingsChanged(bool lightMoved = false)
    {
        if (editing || closed) return;
        editing = true;
        if (LightWidth.Value > HeavyWidth.Value)
        {
            if (lightMoved) HeavyWidth.Value = LightWidth.Value;
            else LightWidth.Value = HeavyWidth.Value;
        }
        UpdateInkLabels();
        editing = false;
        settingsChanged = true;
        if (!settingsTimer.IsEnabled) settingsTimer.Start();
    }

    private void UpdateInkLabels()
    {
        bool pen = BrushChoice.SelectedIndex == 0;
        PenControls.Visibility = pen ? Visibility.Visible : Visibility.Collapsed;
        FixedControls.Visibility = pen ? Visibility.Collapsed : Visibility.Visible;
        GammaControls.Visibility = PressureChoice.SelectedIndex == 1 ? Visibility.Visible : Visibility.Collapsed;
        RefreshPresets();
        LightText.Text = LightWidth.Value.ToString("0.0");
        HeavyText.Text = HeavyWidth.Value.ToString("0.0");
        FixedText.Text = FixedWidth.Value.ToString("0.0");
        GammaText.Text = Exponent.Value.ToString("0.00");
    }

    private bool ApplyInkSettings()
    {
        var snapshot = new InkSettings
        {
            Brush = BrushChoice.SelectedIndex,
            Pressure = PressureChoice.SelectedIndex,
            Geometry = GeometryChoice.SelectedIndex,
            Antialias = SmoothingEdges.IsOn ? 1 : 0,
            Minimum = LightWidth.Value,
            Maximum = HeavyWidth.Value,
            Fixed = FixedWidth.Value,
            Gamma = gammaValue,
        };
        if (sn_configure(session, in snapshot, text) < 0)
        {
            Fail(Message());
            return false;
        }
        settingsChanged = false;
        return true;
    }

    private void ResetBrush(object sender, RoutedEventArgs args)
    {
        editing = true;
        BrushChoice.SelectedIndex = 0;
        LightWidth.Value = 0.6;
        HeavyWidth.Value = 12.6;
        FixedWidth.Value = 2;
        editing = false;
        SettingsChanged();
    }

    private void ResetInkSettings(object sender, RoutedEventArgs args)
    {
        editing = true;
        PressureChoice.SelectedIndex = 0;
        GeometryChoice.SelectedIndex = 1;
        gammaValue = 1.6;
        Exponent.Value = gammaValue;
        SmoothingEdges.IsOn = true;
        FilterPressure.IsOn = false;
        DeadZone.Value = 15;
        RemapPressure.IsChecked = true;
        editing = false;
        UpdatePressureFilter();
        SettingsChanged();
    }

    private void SwitchGeometry() => GeometryChoice.SelectedIndex = 1 - GeometryChoice.SelectedIndex;

    private void ToggleInkPanel(object sender, RoutedEventArgs args) => ToggleSettings(InkPanel);
    private void ToggleSettings(FrameworkElement panel)
    {
        statsTimer.Stop();
        Diagnostics.Visibility = Visibility.Collapsed;
        var open = panel.Visibility != Visibility.Visible;
        CloseToolPopup();
        InkPanel.Visibility = open && panel == InkPanel ? Visibility.Visible : Visibility.Collapsed;
    }
}
