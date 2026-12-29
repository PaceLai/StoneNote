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
        GeometryName.Text = GeometryChoice.SelectedIndex == 1 ? "外公切线" : "投影基准";
        BrushName.Text = pen ? "压感测试笔" : "等宽笔";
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
        editing = false;
        SettingsChanged();
    }

    private void SwitchGeometry() => GeometryChoice.SelectedIndex = 1 - GeometryChoice.SelectedIndex;

    private void ToggleInkPanel(object sender, RoutedEventArgs args) => ToggleSettings(InkPanel);
    private void ToggleBrushPanel(object sender, RoutedEventArgs args) => ToggleSettings(BrushPanel);

    private void ToggleSettings(FrameworkElement panel)
    {
        statsTimer.Stop();
        Diagnostics.Visibility = Visibility.Collapsed;
        var open = panel.Visibility != Visibility.Visible;
        ClosePalette();
        if (open && panel == PalettePanel) PalettePanel.Visibility = Visibility.Visible;
        InkPanel.Visibility = open && panel == InkPanel ? Visibility.Visible : Visibility.Collapsed;
        BrushPanel.Visibility = open && panel == BrushPanel ? Visibility.Visible : Visibility.Collapsed;
    }
}
