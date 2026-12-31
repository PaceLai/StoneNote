using System;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using static StoneNote.Native;

namespace StoneNote;

public sealed partial class MainWindow
{
    private readonly double[] editInfo = new double[6];

    private void CloseEditPanels()
    {
        EditColorPanel.Visibility = EditWidthPanel.Visibility = EditOptionsPanel.Visibility = Visibility.Collapsed;
    }

    private void WidthModeClick(object sender, RoutedEventArgs args)
    {
        var absolute = AbsoluteWidth.IsChecked == true;
        SelectionWidth.Header = absolute ? "笔宽（文档单位）" : "相对粗细（%）";
        SelectionWidth.Minimum = absolute ? 0.5 : 10;
        SelectionWidth.Maximum = absolute ? 64 : 400;
        SelectionWidth.StepFrequency = absolute ? 0.5 : 1;
        SelectionWidth.Value = absolute ? 4 : 100;
    }

    private void EditPanelClick(object sender, RoutedEventArgs args)
    {
        var button = (Button)sender;
        var panel = button == EditColorButton ? EditColorPanel :
            button == EditWidthButton ? EditWidthPanel : EditOptionsPanel;
        bool show = panel.Visibility != Visibility.Visible;
        CloseEditPanels();
        if (!show) return;
        if (panel == EditColorPanel && SelectionColors.Children.Count == 0)
        {
            foreach (var (name, rgb) in PenPalette.Common)
            {
                var color = Windows.UI.Color.FromArgb(255, (byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb);
                var swatch = new Button {
                    Content = new Border { Width = 24, Height = 24, CornerRadius = new CornerRadius(12),
                        Background = new SolidColorBrush(color) },
                    Padding = new Thickness(4)
                };
                ToolTipService.SetToolTip(swatch, name);
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(swatch, "选区颜色 " + name);
                swatch.Click += (_, _) => { CloseEditPanels(); Tick(Command.Recolor, steps: rgb); };
                SelectionColors.Children.Add(swatch);
            }
        }
        if (panel == EditWidthPanel)
        {
            AbsoluteWidth.IsChecked = false;
            WidthModeClick(sender, args);
        }
        panel.Visibility = Visibility.Visible;
    }

    private void EditActionClick(object sender, RoutedEventArgs args)
    {
        var action = Enum.Parse<Command>((string)((FrameworkElement)sender).Tag);
        double value = 0;
        if (action == Command.ScaleWidth)
        {
            if (AbsoluteWidth.IsChecked == true) action = Command.SetWidth;
            value = action == Command.SetWidth ? SelectionWidth.Value : SelectionWidth.Value / 100;
        }
        if (action == Command.SetOpacity) value = SelectionAlpha.Value / 100;
        if (action is not (Command.ToggleSnap or Command.ToggleWidth)) CloseEditPanels();
        Tick(action, steps: value);
    }

    private void UpdateEditBar()
    {
        if (selecting) sn_edit_info(session, editInfo);
        int bits = selecting ? (int)editInfo[4] : 0;
        bool rotating = (bits & 64) != 0;
        if (bits == 0 || ((bits & 32) != 0 && !rotating) || editInfo[2] < 0 || editInfo[3] < 0 ||
            editInfo[0] > Host.ActualWidth || editInfo[1] > Host.ActualHeight)
        {
            if (EditBar.Visibility == Visibility.Visible)
            {
                CloseEditPanels();
                EditBar.Visibility = Visibility.Collapsed;
                SetOverlay(0, 0, 0, 0, 0);
            }
            return;
        }
        if ((bits & 32) != 0) CloseEditPanels();
        EditButtons.Visibility = rotating ? Visibility.Collapsed : Visibility.Visible;
        RotationReading.Visibility = rotating ? Visibility.Visible : Visibility.Collapsed;
        if (rotating) RotationReading.Text = $"{editInfo[5]:0}°";
        EditColorButton.Visibility = EditWidthButton.Visibility = SyncWidth.Visibility =
            (bits & 1) != 0 ? Visibility.Visible : Visibility.Collapsed;
        GroupButton.Visibility = (bits & 2) != 0 ? Visibility.Visible : Visibility.Collapsed;
        UngroupButton.Visibility = (bits & 4) != 0 ? Visibility.Visible : Visibility.Collapsed;
        SyncWidth.IsChecked = (bits & 8) != 0;
        SnapRotation.IsChecked = (bits & 16) != 0;
        EditBar.MaxWidth = Math.Max(1, Host.ActualWidth - 12);
        EditBar.MaxHeight = Math.Max(1, Host.ActualHeight - 12);
        EditBar.Visibility = Visibility.Visible;
        PlaceEditBar();
    }

    private void EditBarSizeChanged(object sender, SizeChangedEventArgs args) => PlaceEditBar();

    private void PlaceEditBar()
    {
        if (session == 0 || closed || EditBar.Visibility != Visibility.Visible) return;
        var w = EditBar.ActualWidth;
        var h = EditBar.ActualHeight;
        var x = Math.Clamp((editInfo[0] + editInfo[2] - w) / 2, 6, Math.Max(6, Host.ActualWidth - w - 6));
        var y = editInfo[1] - h - 16;
        if (y < 6) y = editInfo[3] + 16;
        y = Math.Clamp(y, 6, Math.Max(6, Host.ActualHeight - h - 6));
        if (FreeStrip.Visibility == Visibility.Visible)
        {
            var left = FreePosition.X;
            var top = FreePosition.Y;
            if (x < left + FreeStrip.ActualWidth && x+w > left && y < top+FreeStrip.ActualHeight && y+h > top)
            {
                if (prefs.Dock == "Right" && left >= w+12) x = left-w-6;
                else if (prefs.Dock == "Left" && FreeStrip.ActualWidth+w+12 <= Host.ActualWidth)
                    x = FreeStrip.ActualWidth+6;
                else y = top >= h+12 ? top-h-6 : Math.Min(top+FreeStrip.ActualHeight+6, Math.Max(6, Host.ActualHeight-h-6));
            }
        }
        Canvas.SetLeft(EditBar, x);
        Canvas.SetTop(EditBar, y);
        SetOverlay(0, x, y, w, h);
    }
}
