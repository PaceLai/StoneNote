using System;
using System.Collections.Generic;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Color = Windows.UI.Color;
using static StoneNote.Native;

namespace StoneNote;

public sealed partial class MainWindow
{
    private readonly PenPalette palette = new();
    private readonly List<(Border Ring, int Rgb)> swatches = [];
    private readonly SolidColorBrush selection = new(Microsoft.UI.ColorHelper.FromArgb(255, 21, 95, 84));
    private ColorPicker? picker;
    private bool editingSlots;
    private int editingSlot = -1;

    private static Color ToColor(int rgb) =>
        Color.FromArgb(255, (byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb);

    private void SetupPalette()
    {
        for (int i = 0; i < PenPalette.Common.Length; i++)
        {
            var (name, rgb) = PenPalette.Common[i];
            void Pick() => ChooseColor(rgb);
            if (i < 5) AddSwatch(QuickColors, rgb, name, Pick);
            AddSwatch(CommonColors, rgb, name, Pick);
        }
        BuildCustomColors();
        RefreshColor();
        InkOpacity.ValueChanged += (_, _) =>
        {
            int percent = (int)Math.Round(InkOpacity.Value);
            if (percent == palette.Current.Percent) return;
            palette.SetOpacity(percent);
            ApplyColor();
        };
    }

    private void AddSwatch(StackPanel row, int? rgb, string label, Action click)
    {
        var chip = new Border
        {
            Width = 21, Height = 21, CornerRadius = new CornerRadius(11),
            BorderBrush = new SolidColorBrush(Color.FromArgb(42, 0, 0, 0)),
            BorderThickness = new Thickness(1),
            Background = new SolidColorBrush(rgb.HasValue ? ToColor(rgb.Value) : Microsoft.UI.Colors.White)
        };
        if (!rgb.HasValue)
            chip.Child = new FontIcon { Glyph = "\uE710", FontSize = 11, Foreground = selection };
        var ring = new Border
        {
            Width = 30, Height = 30, CornerRadius = new CornerRadius(15),
            BorderThickness = new Thickness(2), Child = chip
        };
        var button = new Button
        {
            Content = ring, Padding = new Thickness(0), Width = 35, Height = 35, IsTabStop = true
        };
        string name = rgb.HasValue ? $"{label}  #{rgb.Value:X6}" : label;
        AutomationProperties.SetName(button, name);
        ToolTipService.SetToolTip(button, name);
        button.Click += (_, _) => click();
        row.Children.Add(button);
        if (rgb.HasValue) swatches.Add((ring, rgb.Value));
    }

    private void BuildCustomColors()
    {
        int permanent = QuickColors.Children.Count + CommonColors.Children.Count;
        swatches.RemoveRange(permanent, swatches.Count - permanent);
        CustomColors.Children.Clear();
        for (int i = 0; i < palette.SlotCount; i++)
        {
            int slot = i;
            int? rgb = palette.Slot(slot);
            AddSwatch(CustomColors, rgb, rgb.HasValue ? $"自定义色 {i+1}" : $"添加自定义色 {i+1}", () =>
            {
                if (editingSlots || !rgb.HasValue) OpenColorEditor(slot);
                else ChooseColor(rgb.Value);
            });
        }
    }

    private void RefreshColor()
    {
        var paint = palette.Current;
        string mode = palette.Marker ? "荧光" : "普通";
        ColorSummary.Text = $"{mode} {paint.Percent}%";
        ColorCode.Text = $"#{paint.Rgb:X6}";
        BlendHint.Text = palette.Marker ? "正片叠底，保留底下的黑色笔迹" : "普通叠色，后写的颜色覆盖在上方";
        ColorChip.Background = PreviewChip.Background = new SolidColorBrush(ToColor(paint.Rgb));
        PreviewChip.Opacity = paint.Percent / 100.0;
        OpacityLabel.Text = $"{paint.Percent}%";
        InkOpacity.Value = paint.Percent;
        string name = $"墨色  {ColorCode.Text}  {ColorSummary.Text}";
        ToolTipService.SetToolTip(PaletteButton, name);
        AutomationProperties.SetName(PaletteButton, name);
        foreach (var (ring, rgb) in swatches)
            ring.BorderBrush = paint.Rgb == rgb ? selection : null;
    }

    private void ApplyColor()
    {
        RefreshColor();
        var paint = palette.Current;
        Tick(Command.PenColor, paint.Rgb, paint.Alpha, palette.Marker ? 1 : 0);
    }

    private void ChooseColor(int rgb)
    {
        EndColorEdit();
        palette.Select(rgb);
        ApplyColor();
        Root.Focus(FocusState.Programmatic);
    }

    private void BlendClick(object sender, RoutedEventArgs args)
    {
        palette.Marker = MarkerInk.IsChecked == true;
        ApplyColor();
    }

    private void TogglePalette(object sender, RoutedEventArgs args) => ToggleSettings(PalettePanel);

    private void ClosePalette()
    {
        EndColorEdit();
        PalettePanel.Visibility = Visibility.Collapsed;
    }

    private void EditColorsClick(object sender, RoutedEventArgs args) => SetSlotEditing(!editingSlots);

    private void SetSlotEditing(bool edit)
    {
        editingSlots = edit;
        EditColors.Content = edit ? "完成" : "编辑";
        CustomHint.Text = edit ? "选择一个色格修改颜色。" : "点加号添加颜色，本次运行内保留。";
    }

    private void OpenColorEditor(int slot)
    {
        editingSlot = slot;
        // Create the native picker only on demand. Dragging inside the editor
        // changes a draft, with no canvas commands until the user saves.
        if (picker == null)
        {
            picker = new ColorPicker
            {
                IsAlphaEnabled = false, IsAlphaSliderVisible = false,
                IsAlphaTextInputVisible = false, IsHexInputVisible = true,
                IsColorChannelTextInputVisible = true, IsMoreButtonVisible = false
            };
            PickerHost.Content = picker;
        }
        picker.Color = ToColor(palette.Slot(slot) ?? palette.Current.Rgb);
        EditorTitle.Text = $"自定义色 {slot+1}";
        PaletteOptions.Visibility = Visibility.Collapsed;
        ColorEditor.Visibility = Visibility.Visible;
    }

    private void EndColorEdit()
    {
        editingSlot = -1;
        SetSlotEditing(false);
        ColorEditor.Visibility = Visibility.Collapsed;
        PaletteOptions.Visibility = Visibility.Visible;
    }

    private void CancelColor(object sender, RoutedEventArgs args)
    {
        EndColorEdit();
        Root.Focus(FocusState.Programmatic);
    }

    private void SaveColor(object sender, RoutedEventArgs args)
    {
        if (picker == null || editingSlot < 0) return;
        var color = picker.Color;
        palette.Save(editingSlot, (color.R << 16) | (color.G << 8) | color.B);
        EndColorEdit();
        BuildCustomColors();
        ApplyColor();
        Root.Focus(FocusState.Programmatic);
    }
}
