using System;
using System.Collections.Generic;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using static StoneNote.Native;

namespace StoneNote;

public sealed partial class MainWindow
{
    private readonly List<(Button Button, Border Dot, bool Color, int Index)> presets = [];
    private readonly record struct BrushState(int Brush, double Light, double Heavy, double Fixed);
    private readonly BrushState[] brushes = [new(0, .6, 12.6, 2), new(1, 2, 18, 16)];
    private int[] ActiveColors => palette.Marker ? prefs.MarkerColors : prefs.InkColors;
    private double ActiveWidth => erasing ? EraserSize.Value : BrushChoice.SelectedIndex == 0 ? HeavyWidth.Value : FixedWidth.Value;
    private double[] WidthSteps => prefs.Widths[erasing ? (eraser == Command.StrokeEraser ? 4 : 5)
        : (palette.Marker ? 2 : 0) + Math.Max(0, BrushChoice.SelectedIndex)];

    private void UsePen(bool marker)
    {
        if (palette.Marker != marker)
        {
            brushes[palette.Marker ? 1 : 0] = new(BrushChoice.SelectedIndex, LightWidth.Value, HeavyWidth.Value, FixedWidth.Value);
            palette.Marker = marker;
            var state = brushes[marker ? 1 : 0];
            editing = true;
            BrushChoice.SelectedIndex = state.Brush;
            LightWidth.Value = state.Light;
            HeavyWidth.Value = state.Heavy;
            FixedWidth.Value = state.Fixed;
            editing = false;
            SettingsChanged();
            MarkerInk.IsChecked = marker;
            NormalInk.IsChecked = !marker;
            ApplyColor();
        }
        SelectTool(false);
        RefreshToolbarState();
    }

    private void AddPresets(StackPanel strip, string key, bool vertical)
    {
        bool color = key == "Colors";
        int count = color ? prefs.ColorCount : 3;
        var group = new StackPanel { Orientation = strip.Orientation, Width = vertical ? 34 : count * 34 };
        for (int i = 0; i < count; i++)
        {
            var slot = i;
            var size = color ? 17 : 4 + i * 4;
            var dot = new Border
            {
                Width = size,
                Height = size,
                CornerRadius = new CornerRadius(size / 2.0),
                BorderThickness = new Thickness(color ? 1 : 0),
                BorderBrush = new SolidColorBrush(Windows.UI.Color.FromArgb(45, 0, 0, 0))
            };
            var b = ToolButton(color ? "快捷色" : "粗细", "", _ =>
            {
                if (color) UseSwatch(slot);
                else SetWidthPreset(slot);
            });
            b.Content = dot;
            b.RightTapped += (_, e) =>
            {
                e.Handled = true;
                var menu = new MenuFlyout { ShouldConstrainToRootBounds = false };
                if (!color)
                {
                    var values = WidthSteps;
                    double width = ActiveWidth;
                    MenuAction(menu, $"替换为当前{(erasing ? "直径" : "笔宽")}  {width:0.#}", () =>
                    {
                        values[slot] = width;
                        SaveToolbar();
                        RefreshPresets();
                    });
                }
                else MenuAction(menu, $"替换为当前墨色  #{palette.Current.Rgb:X6}", () =>
                {
                    ActiveColors[slot] = palette.Current.Rgb;
                    lastPresets = null;
                    SaveToolbar();
                    RefreshPresets();
                });
                menu.ShowAt(b);
            };
            presets.Add((b, dot, color, i));
            group.Children.Add(b);
        }
        strip.Children.Add(group);
    }

    private (bool, bool, int, double, double, double, double)? lastPresets;

    private void RefreshPresets()
    {
        if (prefs.ShowStatus && commands.Count > 0)
        {
            string where = paged ? $"第 {page.Index + 1} / {page.Count} 页" : "无限画布";
            string tool = selecting ? Modes[CurrentMode] : $"{commands[ActiveKey].Label}  {ActiveWidth:0.#}";
            StatusLine.Text = $"{where}      {tool}      {lastZoom * 100:0}%      {(displayedFile?.Modified == true ? "有未保存的更改" : "无待保存更改")}";
        }
        if (presets.Count == 0) return;
        bool hasSelection = selecting && (SelectionOptions >> 7) > 0;
        foreach (var item in presets)
            item.Button.IsEnabled = !hasSelection || item.Color;
        var widths = WidthSteps;
        var key = (erasing, palette.Marker, palette.Current.Rgb, ActiveWidth, widths[0], widths[1], widths[2]);
        if (lastPresets == key) return;
        lastPresets = key;
        foreach (var (b, dot, color, i) in presets)
        {
            int rgb = ActiveColors[i];
            var label = color ? $"快捷色 {i + 1}  #{rgb:X6}" : $"{(erasing ? "橡皮直径" : "笔宽")} {widths[i]:0.#}";
            AutomationProperties.SetName(b, label);
            ToolTipService.SetToolTip(b, label);
            dot.Background = color ? new SolidColorBrush(ToColor(rgb)) : toolInk;
            bool current = color ? palette.Current.Rgb == rgb : Math.Abs(ActiveWidth - widths[i]) < .01;
            b.Background = current ? activeTool : normalTool;
            b.BorderBrush = current ? selection : null;
            b.BorderThickness = new Thickness(current ? 1 : 0);
        }
    }

    private void UseSwatch(int index)
    {
        int rgb = ActiveColors[index];
        if (selecting && (SelectionOptions >> 7) > 0)
        {
            if (((int)editInfo[4] & 1) != 0) Tick(Command.Recolor, steps: rgb);
            return;
        }
        SelectTool(false);
        ChooseColor(rgb);
    }

    private void SetWidthPreset(int index)
    {
        if (selecting && (SelectionOptions >> 7) > 0) return;
        SelectTool(erasing);
        var width = WidthSteps[index];
        if (erasing) EraserSize.Value = width;
        else if (BrushChoice.SelectedIndex != 0) FixedWidth.Value = width;
        else
        {
            double ratio = LightWidth.Value / HeavyWidth.Value;
            editing = true;
            LightWidth.Value = Math.Max(.1, Math.Round(width * ratio, 1));
            HeavyWidth.Value = width;
            editing = false;
            SettingsChanged();
        }
        RefreshPresets();
    }
}
