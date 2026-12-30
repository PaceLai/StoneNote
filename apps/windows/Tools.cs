using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.System;
using static StoneNote.Native;

namespace StoneNote;

public sealed partial class MainWindow
{
    private bool erasing, selecting;
    private Command eraser = Command.StrokeEraser;
    private double otherDiameter = 20;

    private void SetupTools()
    {
        Shortcut(VirtualKey.C, () => Clip(ClipAction.Copy), true);
        Shortcut(VirtualKey.X, () => Clip(ClipAction.Cut), true);
        Shortcut(VirtualKey.V, () => Clip(ClipAction.Paste), true);
        Shortcut(VirtualKey.V, () => Clip(ClipAction.Image), true, true);
        Shortcut(VirtualKey.V, () => Tick(Command.SelectObject));
        Shortcut(VirtualKey.Delete, () => { if (selecting) Tick(Command.RemoveObject); });
        Shortcut(VirtualKey.Escape, () => { if (selecting) SelectTool(false); });
        Shortcut(VirtualKey.B, () => SelectTool(false));
        Shortcut(VirtualKey.E, () => SelectTool(true));
        EraserSize.ValueChanged += (_, _) =>
        {
            SizeLabel.Text = $"{EraserSize.Value:0}";
            SizeHint.Text = $"{SizeLabel.Text} DIP · 不随画布缩放";
            if (erasing && !selecting) Tick(eraser, steps: EraserSize.Value);
        };
    }

    private void ModeClick(object sender, RoutedEventArgs args)
    {
        var mode = AreaMode.IsChecked == true ? Command.AreaEraser : Command.StrokeEraser;
        if (mode != eraser)
        {
            eraser = mode;
            var label = mode == Command.AreaEraser ? "区域橡皮" : "整笔橡皮";
            EraserLabel.Text = label;
            ToolTipService.SetToolTip(EraserButton, label + "  E");
            AutomationProperties.SetName(EraserButton, label);
            double previous = EraserSize.Value;
            EraserSize.Value = otherDiameter;
            otherDiameter = previous;
            // ValueChanged only sends a command when the diameters differ.
            if (erasing && !selecting && previous == EraserSize.Value) Tick(eraser, steps: previous);
        }
        SelectTool(true);
        Root.Focus(FocusState.Programmatic);
    }

    private void ToggleSize(object sender, RoutedEventArgs args)
    {
        SizePanel.Visibility = SizePanel.Visibility == Visibility.Visible
            ? Visibility.Collapsed : Visibility.Visible;
        Root.Focus(FocusState.Programmatic);
    }

    private void PenClick(object sender, RoutedEventArgs args) => SelectTool(false);
    private void EraserClick(object sender, RoutedEventArgs args) => SelectTool(true);

    private void SelectTool(bool erase)
    {
        if ((!selecting && erasing == erase) || session == 0 || failed) return;
        Disarm();
        erasing = erase;
        var activeBrush = new SolidColorBrush(Windows.UI.Color.FromArgb(255, 222, 238, 234));
        var normal = new SolidColorBrush(Microsoft.UI.Colors.Transparent);
        PenButton.Background = erase ? normal : activeBrush;
        EraserButton.Background = erase ? activeBrush : normal;
        Tick(erase ? eraser : Command.Pen, steps: EraserSize.Value);
    }
}
