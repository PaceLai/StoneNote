using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.Foundation;
using static StoneNote.Native;

namespace StoneNote;

public sealed partial class MainWindow
{
    private sealed class ToolbarPreferences
    {
        public List<string> Top { get; set; } = ["Open", "Save", "Import", "|", "Cut", "Copy", "Paste", "|",
            "Undo", "Redo", "|", "Pen", "Eraser", "Marker", "Select", "Palette", "|", "Switch", "Paper", "Page", "|", "Out", "Zoom", "In"];
        public List<string> Free { get; set; } = ["Pen", "Eraser", "|", "Colors", "|", "Widths", "Palette"];
        public string Dock { get; set; } = "Float";
        public double X { get; set; } = .5;
        public double Y { get; set; } = .94;
        public bool ShowTop { get; set; } = true;
        public bool ShowFree { get; set; } = true;
        public bool ShowStatus { get; set; }
        public bool Vertical { get; set; }
        public bool Locked { get; set; }
        public bool Folded { get; set; }
        // Pressure pen, monoline, marker (pressure/monoline), stroke and area erasers.
        public double[][] Widths { get; set; } = [[3, 6, 12.6], [1, 2, 4], [8, 16, 24], [8, 16, 24], [10, 20, 40], [10, 20, 40]];
        public int ColorCount { get; set; } = 6;
        public int[] InkColors { get; set; } = [0x171C24, 0xD53442, 0x235AD6, 0x008461, 0xEB761D, 0x774ACB];
        public int[] MarkerColors { get; set; } = [0xFFE000, 0x85E465, 0xFF87B3, 0xFFAB45, 0x67CDF8, 0xBC90ED];
    }

    private ToolbarPreferences prefs = new();
    private static readonly string[] DockNames = ["Float", "Left", "Right", "Top", "Bottom"];
    private static readonly string[] DockLabels = ["自由悬浮", "贴靠左侧", "贴靠右侧", "贴靠顶部", "贴靠底部"];
    private readonly string toolbarFile = Path.Combine(App.UserFolder, "windows-toolbars-v1.json");
    private readonly int[] overlayBounds = new int[8];
    private uint? movingGrip;
    private Point dragOffset, dragStart;
    private bool dragging;
    private string dropEdge = "Float";
    private string previousDock = "";
    private double previousX, previousY;

    private void SetupFreeStrip()
    {
        try
        {
            if (File.Exists(toolbarFile))
            {
                var saved = JsonSerializer.Deserialize<ToolbarPreferences>(File.ReadAllText(toolbarFile));
                bool Valid(List<string>? items) => items is { Count: > 0 and < 100 }
                    && items.Any(k => k != "|") && items.All(k => k is "|" or "Colors" or "Widths" || (k != null && commands.ContainsKey(k)));
                bool ValidWidths(double[][]? rows) => rows is { Length: 6 } && rows.Select((row, i) =>
                    row is { Length: 3 } && row.All(v => i < 4 ? v is >= .1 and <= 32 : v is >= 4 and <= 128)).All(ok => ok);
                if (saved == null || !ValidWidths(saved.Widths) || !Valid(saved.Top) || !Valid(saved.Free) || !DockNames.Contains(saved.Dock)
                    || saved.InkColors?.Length != 6 || saved.MarkerColors?.Length != 6 || saved.ColorCount is < 3 or > 6
                    || saved.InkColors.Concat(saved.MarkerColors).Any(rgb => rgb is < 0 or > 0xFFFFFF)
                    || saved.X is < 0 or > 1 || saved.Y is < 0 or > 1) throw new InvalidDataException();
                prefs = saved;
            }
        }
        catch (Exception ex) { RecoveryWarning("工具栏配置读取失败，使用默认布局 · " + ex.Message); }
        FreeStrip.SizeChanged += (_, _) => PlaceToolbar();
        CanvasArea.SizeChanged += (_, _) => PlaceToolbar();
        Grip.PointerPressed += StartGrip;
        Grip.PointerMoved += MoveGrip;
        Grip.PointerReleased += (_, e) => { if (movingGrip == e.Pointer.PointerId) FinishGrip(true); };
        Grip.PointerCanceled += (_, e) => { if (movingGrip == e.Pointer.PointerId) FinishGrip(false); };
        Grip.PointerCaptureLost += (_, e) => { if (movingGrip == e.Pointer.PointerId) FinishGrip(false); };
        Grip.DoubleTapped += (_, e) => { e.Handled = true; ChangeLayout(() => prefs.Folded = !prefs.Folded); };
        Grip.RightTapped += (_, e) =>
        {
            e.Handled = true;
            var menu = new MenuFlyout { ShouldConstrainToRootBounds = false };
            AddLayoutMenu(menu);
            menu.ShowAt(Grip);
        };
        Activated += (_, e) => { if (e.WindowActivationState == WindowActivationState.Deactivated) FinishGrip(false); };
    }

    private void SaveToolbar()
    {
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(toolbarFile)!);
            string temp = toolbarFile + "." + Environment.ProcessId;
            File.WriteAllText(temp, JsonSerializer.Serialize(prefs));
            File.Move(temp, toolbarFile, true);
        }
        catch (Exception ex) { RecoveryWarning("工具栏配置未保存 · " + ex.Message); }
    }

    private void ChangeLayout(Action change)
    {
        FinishGrip(false);
        change();
        BuildToolbars();
        SaveToolbar();
    }

    private void AddLayoutMenu(MenuFlyout menu)
    {
        MenuAction(menu, prefs.ShowTop ? "隐藏顶部工具栏" : "显示顶部工具栏", () => ChangeLayout(() => prefs.ShowTop = !prefs.ShowTop));
        MenuAction(menu, prefs.ShowStatus ? "隐藏状态栏" : "显示状态栏", () => ChangeLayout(() => prefs.ShowStatus = !prefs.ShowStatus));
        MenuAction(menu, prefs.ShowFree ? "隐藏自由工具栏" : "显示自由工具栏", () => ChangeLayout(() => prefs.ShowFree = !prefs.ShowFree));
        menu.Items.Add(new MenuFlyoutSeparator());
        for (int i = 0; i < DockNames.Length; i++)
        {
            string dock = DockNames[i];
            var item = new ToggleMenuFlyoutItem { Text = DockLabels[i], IsChecked = prefs.Dock == dock, IsEnabled = !prefs.Locked };
            item.Click += (_, _) => ChangeLayout(() => { prefs.Dock = dock; prefs.ShowFree = true; });
            menu.Items.Add(item);
        }
        MenuAction(menu, prefs.Vertical ? "改为横排" : "改为竖排", () => ChangeLayout(() => prefs.Vertical = !prefs.Vertical))
            .IsEnabled = prefs.Dock == "Float" && !prefs.Locked;
        MenuAction(menu, prefs.Folded ? "展开自由工具栏" : "折叠自由工具栏", () => ChangeLayout(() => prefs.Folded = !prefs.Folded));
        MenuAction(menu, prefs.Locked ? "解锁位置" : "锁定位置", () => ChangeLayout(() => prefs.Locked = !prefs.Locked));
        menu.Items.Add(new MenuFlyoutSeparator());
        MenuAction(menu, "自定义工具栏…", CustomizeToolbar);
    }

    private void StartGrip(object sender, PointerRoutedEventArgs e)
    {
        var point = e.GetCurrentPoint(CanvasArea);
        if (prefs.Locked || movingGrip != null || !point.IsInContact || point.Properties.IsRightButtonPressed
            || !Grip.CapturePointer(e.Pointer)) return;
        movingGrip = e.Pointer.PointerId;
        dragOffset = e.GetCurrentPoint(FreeStrip).Position;
        dragStart = point.Position;
        previousX = prefs.X;
        previousY = prefs.Y;
        previousDock = prefs.Dock;
        e.Handled = true;
    }

    private void MoveGrip(object sender, PointerRoutedEventArgs e)
    {
        if (movingGrip != e.Pointer.PointerId) return;
        var p = e.GetCurrentPoint(CanvasArea).Position;
        if (!dragging && Math.Abs(p.X - dragStart.X) + Math.Abs(p.Y - dragStart.Y) < 5) return;
        dragging = true;
        double width = CanvasArea.ActualWidth, height = CanvasArea.ActualHeight;
        // Keep the canvas stable until release, even when starting from a docked edge.
        double left = Math.Clamp(p.X - dragOffset.X, 0, Math.Max(0, width - FreeStrip.ActualWidth));
        double top = Math.Clamp(p.Y - dragOffset.Y, 0, Math.Max(0, height - FreeStrip.ActualHeight));
        prefs.X = left / Math.Max(1, width - FreeStrip.ActualWidth);
        prefs.Y = top / Math.Max(1, height - FreeStrip.ActualHeight);
        FreeStrip.Margin = new Thickness(left, top, 0, 0);
        UpdateFreeRegion();
        double[] distances = [24, p.X, width - p.X, p.Y, height - p.Y];
        dropEdge = DockNames[Array.IndexOf(distances, distances.Min())];
        DockPreview.Margin = dropEdge switch
        {
            "Left" => new Thickness(0, 0, Math.Max(0, width - 60), 0),
            "Right" => new Thickness(Math.Max(0, width - 60), 0, 0, 0),
            "Top" => new Thickness(0, 0, 0, Math.Max(0, height - 44)),
            _ => new Thickness(0, Math.Max(0, height - 44), 0, 0)
        };
        DockPreview.Visibility = dropEdge == "Float" ? Visibility.Collapsed : Visibility.Visible;
        e.Handled = true;
    }

    private void FinishGrip(bool commit)
    {
        if (movingGrip == null) return;
        movingGrip = null;
        Grip.ReleasePointerCaptures();
        DockPreview.Visibility = Visibility.Collapsed;
        if (!dragging) return;
        dragging = false;
        if (commit) prefs.Dock = dropEdge;
        else (prefs.X, prefs.Y) = (previousX, previousY);
        if (prefs.Dock != previousDock) BuildToolbars();
        else PlaceToolbar();
        if (commit) SaveToolbar();
    }

    private void PlaceToolbar()
    {
        if (dragging || closed) return;
        double width = CanvasArea.ActualWidth, height = CanvasArea.ActualHeight;
        bool show = prefs.ShowFree && PaperPanel.Visibility != Visibility.Visible && width > 88 && height > 76;
        StatusLine.Visibility = prefs.ShowStatus && PaperPanel.Visibility != Visibility.Visible ? Visibility.Visible : Visibility.Collapsed;
        FreeStrip.Visibility = show ? Visibility.Visible : Visibility.Collapsed;
        bool vertical = FreeLayout.Orientation == Orientation.Vertical;
        FreeScroll.MaxWidth = vertical ? 70 : Math.Max(1, width - 34);
        FreeScroll.MaxHeight = vertical ? Math.Max(1, height - 34) : 36;
        FreeScroll.HorizontalScrollMode = vertical ? ScrollMode.Disabled : ScrollMode.Enabled;
        FreeScroll.VerticalScrollMode = vertical ? ScrollMode.Enabled : ScrollMode.Disabled;
        FreeScroll.VerticalScrollBarVisibility = vertical ? ScrollBarVisibility.Auto : ScrollBarVisibility.Disabled;
        FreeScroll.HorizontalScrollBarVisibility = vertical ? ScrollBarVisibility.Disabled : ScrollBarVisibility.Auto;
        var w = FreeStrip.ActualWidth;
        var h = FreeStrip.ActualHeight;
        var x = Math.Max(0, width - w) * prefs.X;
        var y = Math.Max(0, height - h) * prefs.Y;
        var space = new Thickness(0);
        if (show)
        {
            switch (prefs.Dock)
            {
                case "Left": x = 0; space = new Thickness(w, 0, 0, 0); break;
                case "Right": x = Math.Max(0, width - w); space = new Thickness(0, 0, w, 0); break;
                case "Top": y = 0; space = new Thickness(0, h, 0, 0); break;
                case "Bottom": y = Math.Max(0, height - h); space = new Thickness(0, 0, 0, h); break;
            }
        }
        FreeStrip.Margin = new Thickness(x, y, 0, 0);
        if (!Host.Margin.Equals(space))
        {
            Host.Margin = space;
            // Left → right and top → bottom change the origin without changing
            // size. Dispatcher work can run before Arrange, so wait for layout.
            Host.LayoutUpdated -= DockArranged;
            Host.LayoutUpdated += DockArranged;
        }
        UpdateFreeRegion();
        if (EditBar.Visibility == Visibility.Visible) PlaceEditBar();
    }

    private void DockArranged(object? sender, object args)
    {
        Host.LayoutUpdated -= DockArranged;
        UpdateLayout();
    }

    private void UpdateFreeRegion()
    {
        if (FreeStrip.Visibility != Visibility.Visible || (!dragging && prefs.Dock != "Float"))
            SetOverlay(4, 0, 0, 0, 0);
        else SetOverlay(4, FreeStrip.Margin.Left - Host.Margin.Left, FreeStrip.Margin.Top - Host.Margin.Top,
            FreeStrip.ActualWidth, FreeStrip.ActualHeight);
    }

    private void SetOverlay(int offset, double x, double y, double width, double height)
    {
        int Px(double dip) => (int)Math.Round(dip * layout.Scale);
        overlayBounds[offset] = Px(x);
        overlayBounds[offset + 1] = Px(y);
        overlayBounds[offset + 2] = Px(x + width);
        overlayBounds[offset + 3] = Px(y + height);
        if (session != 0 && !closed) sn_overlay_regions(session, overlayBounds);
    }
}
