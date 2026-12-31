using Microsoft.UI.Xaml;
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
        Shortcut(VirtualKey.V, StartSelection);
        Shortcut(VirtualKey.Delete, () => { if (selecting) Tick(Command.RemoveObject); });
        Shortcut(VirtualKey.Escape, () => { if (selecting) SelectTool(false); });
        Shortcut(VirtualKey.B, () => SelectTool(false));
        Shortcut(VirtualKey.E, () => SelectTool(true));
        EraserSize.ValueChanged += (_, _) =>
        {
            SizeHint.Text = $"直径 {EraserSize.Value:0} DIP · 不随画布缩放";
            RefreshPresets();
            if (erasing && !selecting) Tick(eraser, steps: EraserSize.Value);
        };
    }

    private void ModeClick(object sender, RoutedEventArgs args)
    {
        var mode = AreaMode.IsChecked == true ? Command.AreaEraser : Command.StrokeEraser;
        if (mode != eraser)
        {
            eraser = mode;
            double previous = EraserSize.Value;
            EraserSize.Value = otherDiameter;
            otherDiameter = previous;
            // ValueChanged only sends a command when the diameters differ.
            if (erasing && !selecting && previous == EraserSize.Value) Tick(eraser, steps: previous);
        }
        SelectTool(true);
        RefreshPresets();
        Root.Focus(FocusState.Programmatic);
    }

    private void SelectTool(bool erase)
    {
        if ((!selecting && erasing == erase) || session == 0 || failed) return;
        Disarm();
        erasing = erase;
        RefreshToolbarState();
        Tick(erase ? eraser : Command.Pen, steps: EraserSize.Value);
    }
}
