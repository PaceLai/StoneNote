using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Windowing;
using static StoneNote.Native;

namespace StoneNote;

public sealed partial class MainWindow
{
    private sealed record Tool(string Label, string Glyph, Action<Button> Invoke, Action<Button>? Options = null);
    private readonly Dictionary<string, Tool> commands = [];
    private readonly List<(string Key, Button Button)> toolButtons = [];
    private readonly Dictionary<FrameworkElement, Flyout> settings = [];
    private Flyout? popup;
    private FrameFlags toolbarFlags;
    private readonly SolidColorBrush activeTool = new(ToColor(0xDCEFEA));
    private readonly SolidColorBrush normalTool = new(Microsoft.UI.Colors.Transparent);
    private readonly SolidColorBrush toolInk = new(ToColor(0x234146));

    private void SetupToolbars()
    {
        // Own the settings controls once, independent of either toolbar's lifetime.
        Root.Children.Remove(SizePanel);
        Workspace.Children.Remove(BrushPanel);
        Workspace.Children.Remove(PalettePanel);
        foreach (var panel in new FrameworkElement[] { SizePanel, BrushPanel, PalettePanel })
        {
            panel.Visibility = Visibility.Visible;
            var flyout = new Flyout
            {
                Content = panel,
                ShouldConstrainToRootBounds = false,
                Placement = FlyoutPlacementMode.Bottom
            };
            flyout.Closed += (_, _) =>
            {
                if (popup == flyout) popup = null;
                if (panel == PalettePanel) EndColorEdit();
            };
            settings.Add(panel, flyout);
        }
        commands["Open"] = new("打开…", "\uE8E5", _ => OpenFile());
        commands["Save"] = new("保存", "\uE74E", _ => SaveFile(false));
        commands["SaveAs"] = new("另存为…", "\uE792", _ => SaveFile(true));
        commands["Import"] = new("插入图片或 PDF…", "\uEB9F", b => ImportClick(b, null!));
        commands["Undo"] = new("撤销", "\uE7A7", _ => Undo());
        commands["Redo"] = new("重做", "\uE7A6", _ => Redo());
        commands["Copy"] = new("复制", "\uE8C8", _ => Clip(ClipAction.Copy));
        commands["Cut"] = new("剪切", "\uE8C6", _ => Clip(ClipAction.Cut));
        commands["Paste"] = new("粘贴", "\uE77F", _ => Clip(ClipAction.Paste));
        commands["Pen"] = new("笔", "\uED63", _ => UsePen(false), b => { UsePen(false); ShowSettings(b, BrushPanel); });
        commands["Marker"] = new("荧光笔", "\uE7E6", _ => UsePen(true), b => { UsePen(true); ShowSettings(b, BrushPanel); });
        commands["Eraser"] = new("橡皮", "\uE75C", _ => SelectTool(true), b => { SelectTool(true); ShowSettings(b, SizePanel); });
        commands["Select"] = new("选择", "\uEF20", _ => StartSelection(), b => SelectionMenu(b, null!));
        commands["Palette"] = new("调色盘", "\uE790", b => ShowSettings(b, PalettePanel));
        commands["Switch"] = new("分页 / 无限画布", "\uE8A5", _ => SwitchCanvas());
        commands["Paper"] = new("纸张样式", "\uE81E", b => OpenPaper(b, null!));
        commands["Page"] = new("页面管理", "\uE8A9", b => TogglePageOptions(b, null!));
        commands["Add"] = new("新增页", "\uE710", b => AddPageClick(b, null!));
        commands["Prev"] = new("上一页", "\uE76B", b => PreviousClick(b, null!));
        commands["Next"] = new("下一页", "\uE76C", b => NextClick(b, null!));
        commands["Fit"] = new("适应页宽", "\uE9A6", b => FitWidthClick(b, null!));
        commands["FitPage"] = new("适应整页", "\uE9A8", b => FitPageClick(b, null!));
        commands["Out"] = new("缩小", "\uE738", _ => Tick(Command.ZoomOut));
        commands["Zoom"] = new("实际大小", "\uE71E", _ => Tick(Command.Reset));
        commands["In"] = new("放大", "\uE710", _ => Tick(Command.ZoomIn));
        commands["Full"] = new("全屏", "\uE740", _ => ToggleFullScreen());
        commands["Ink"] = new("书写算法", "\uE9E9", b => ToggleInkPanel(b, null!));
        commands["Stats"] = new("性能诊断", "\uE9D9", b => ToggleStats(b, null!));
        commands["Clear"] = new("清空笔迹和自由对象…", "\uE74D", _ => ConfirmClear());

        Menu("文件", "Open", "Save", "SaveAs", "|", "Import");
        Menu("编辑", "Undo", "Redo", "|", "Cut", "Copy", "Paste", "|", "Clear");
        Menu("视图", "Out", "Zoom", "In", "Fit", "FitPage", "|", "Full");
        Menu("导航", "Prev", "Next", "Switch");
        Menu("页面", "Add", "Page", "Paper");
        Menu("工具", "Pen", "Marker", "Eraser", "Select", "Palette", "|", "Ink");
        Menu("窗口", "Layout");
        Menu("帮助", "Stats", "Keys");
        SetupFreeStrip();
        TopStrip.SizeChanged += (_, _) => FitTopStrip();
        BuildToolbars();
    }

    private void ToggleFullScreen() => AppWindow.SetPresenter(AppWindow.Presenter.Kind == AppWindowPresenterKind.FullScreen
        ? AppWindowPresenterKind.Default : AppWindowPresenterKind.FullScreen);

    private void ShowSettings(Button anchor, FrameworkElement panel)
    {
        var next = settings[panel];
        if (popup != next) CloseToolPopup();
        popup = next;
        panel.MaxHeight = Math.Max(150, Root.ActualHeight - 80);
        var origin = anchor.TransformToVisual(Root).TransformPoint(default);
        next.Placement = origin.Y > Root.ActualHeight / 2 ? FlyoutPlacementMode.Top : FlyoutPlacementMode.Bottom;
        next.ShowAt(anchor);
    }

    private void CloseToolPopup() => popup?.Hide();
    private void CloseToolPopup(object sender, RoutedEventArgs e) => CloseToolPopup();

    private bool ToolEnabled(string key) => key switch
    {
        "Undo" => toolbarFlags.HasFlag(FrameFlags.CanUndo),
        "Redo" => toolbarFlags.HasFlag(FrameFlags.CanRedo),
        "Cut" or "Copy" => (SelectionOptions >> 7) != 0,
        "Page" or "Add" or "Fit" or "FitPage" => paged,
        "Prev" => paged && page.Index > 0,
        "Next" => paged && page.Index + 1 < page.Count,
        _ => true
    };

    private static string ShortcutLabel(string key) => key switch
    {
        "Open" => "Ctrl+O",
        "Save" => "Ctrl+S",
        "SaveAs" => "Ctrl+Shift+S",
        "Undo" => "Ctrl+Z",
        "Redo" => "Ctrl+Y",
        "Copy" => "Ctrl+C",
        "Cut" => "Ctrl+X",
        "Paste" => "Ctrl+V",
        "Eraser" => "E",
        "Select" => "V",
        "Full" => "F11",
        "Stats" => "F12",
        "Ink" => "F8",
        "Switch" => "F7",
        "Zoom" => "Ctrl+0",
        "In" => "Ctrl++",
        "Out" => "Ctrl+−",
        _ => ""
    };

    private static MenuFlyoutItem MenuAction(MenuFlyout menu, string label, Action action)
    {
        var item = new MenuFlyoutItem { Text = label };
        item.Click += (_, _) => action();
        menu.Items.Add(item);
        return item;
    }

    private void Menu(string title, params string[] keys)
    {
        var b = new Button { Content = title, Height = 30, FontSize = 13, Padding = new Thickness(10, 0, 10, 0), IsTabStop = true };
        b.Click += (_, _) => ShowCommands(b, keys);
        MenuRow.Children.Add(b);
    }

    private void ShowCommands(Button anchor, IEnumerable<string> keys)
    {
        var menu = new MenuFlyout { ShouldConstrainToRootBounds = false };
        foreach (var key in keys)
        {
            if (key == "|") { if (menu.Items.Count > 0) menu.Items.Add(new MenuFlyoutSeparator()); continue; }
            if (key == "Layout") { AddLayoutMenu(menu); continue; }
            if (key == "Keys")
            {
                MenuAction(menu, "快捷键", () => RunFileCommand(() => ShowFileDialog("常用快捷键",
                    "B  返回书写     E  橡皮     V  选择     Esc  退出选择\n空格 + 拖动  平移     滚轮  缩放\nF7  切换画布     F8  书写算法     F9  切换几何\nF11  全屏     F12  性能诊断")));
                continue;
            }
            if (key == "Colors") { MenuAction(menu, "快捷色", () => ShowSettings(anchor, PalettePanel)); continue; }
            if (key == "Widths") { MenuAction(menu, "粗细", () => ShowSettings(anchor, erasing ? SizePanel : BrushPanel)); continue; }
            var tool = commands[key];
            var item = MenuAction(menu, tool.Label, () => tool.Invoke(anchor));
            item.IsEnabled = ToolEnabled(key);
            item.KeyboardAcceleratorTextOverride = ShortcutLabel(key);
            if (tool.Options is { } options)
                MenuAction(menu, tool.Label + "选项…", () => options(anchor));
        }
        menu.ShowAt(anchor);
    }

    private void ShowOverflow(object sender, RoutedEventArgs args) =>
        ShowCommands(Overflow, prefs.Top.Skip(visibleTools));

    private int visibleTools;
    private void FitTopStrip()
    {
        if (TopStrip.ActualWidth < 1) return;
        double available = TopStrip.ActualWidth - 16;
        int count = 0;
        foreach (FrameworkElement child in TopItems.Children)
        {
            double width = child.Width + child.Margin.Left + child.Margin.Right;
            if (width + (count + 1 < TopItems.Children.Count ? 36 : 0) > available) break;
            available -= width;
            count++;
        }
        while (count > 0 && count < prefs.Top.Count && prefs.Top[count - 1] == "|") count--;
        visibleTools = count;
        for (int i = 0; i < TopItems.Children.Count; i++)
            TopItems.Children[i].Visibility = i < count ? Visibility.Visible : Visibility.Collapsed;
        Overflow.Visibility = count < TopItems.Children.Count ? Visibility.Visible : Visibility.Collapsed;
    }

    private string ActiveKey => selecting ? "Select" : erasing ? "Eraser" : palette.Marker ? "Marker" : "Pen";

    private void RefreshToolbarState()
    {
        if (prefs.Folded && FreeItems.Children.Count > 0 && foldedTool != ActiveKey)
        {
            // Preserve the top buttons: an open flyout may still be anchored to one.
            toolButtons.RemoveRange(topButtonCount, toolButtons.Count - topButtonCount);
            FreeItems.Children.Clear();
            foldedTool = ActiveKey;
            FillStrip(FreeItems, new[] { foldedTool }, FreeItems.Orientation == Orientation.Vertical);
        }
        foreach (var (key, b) in toolButtons)
        {
            b.IsEnabled = ToolEnabled(key);
            if (key == "Select" && b.Content is FontIcon mode)
            {
                mode.Glyph = CurrentMode == 0 ? "\uE7C9" : "\uEF20";
                ToolTipService.SetToolTip(b, $"{Modes[CurrentMode]} · {Operations[(SelectionOptions >> 2) & 3]}  V");
            }
            b.Background = key == ActiveKey || (key == "Switch" && paged) ? activeTool : normalTool;
            if (key == "Zoom") b.Content = $"{(lastZoom == 0 ? 1 : lastZoom) * 100:0}%";
            if (key == "Palette" && b.Content is FontIcon icon)
            {
                int rgb = palette.Current.Rgb;
                int light = ((rgb >> 16) * 3 + (rgb >> 8 & 255) * 6 + (rgb & 255)) / 10;
                icon.Foreground = light > 175 ? toolInk : new SolidColorBrush(ToColor(rgb));
            }
        }
        RefreshPresets();
    }

    private static Button ToolButton(string label, string glyph, Action<Button> click, double width = 34)
    {
        var b = new Button
        {
            Width = width,
            MinWidth = 0,
            Height = 34,
            Padding = new Thickness(0),
            Content = new FontIcon { Glyph = glyph, FontSize = width < 24 ? 10 : 17 },
            IsTabStop = true
        };
        AutomationProperties.SetName(b, label);
        ToolTipService.SetToolTip(b, label);
        b.Click += (_, _) => click(b);
        return b;
    }

    private void FillStrip(StackPanel strip, IEnumerable<string> keys, bool vertical)
    {
        foreach (string key in keys)
        {
            if (key == "|")
            {
                strip.Children.Add(new Border
                {
                    Background = new SolidColorBrush(ToColor(0xD4DEDF)),
                    Width = vertical ? 24 : 1,
                    Height = vertical ? 1 : 20,
                    Margin = new Thickness(5),
                    VerticalAlignment = VerticalAlignment.Center,
                    HorizontalAlignment = HorizontalAlignment.Center
                });
                continue;
            }
            if (key is "Colors" or "Widths") { AddPresets(strip, key, vertical); continue; }
            var tool = commands[key];
            var group = new StackPanel { Orientation = Orientation.Horizontal, Width = tool.Options != null ? 51 : key == "Zoom" ? 62 : 34 };
            var button = ToolButton(tool.Label, tool.Glyph, tool.Invoke, key == "Zoom" ? 62 : 34);
            button.Foreground = key switch
            {
                "Save" => new SolidColorBrush(ToColor(0x2065A5)),
                "Import" => new SolidColorBrush(ToColor(0x127668)),
                "Eraser" => new SolidColorBrush(ToColor(0xAE4657)),
                "Marker" => new SolidColorBrush(ToColor(0xAD6C05)),
                _ => toolInk
            };
            ToolTipService.SetToolTip(button, (tool.Label + "   " + ShortcutLabel(key)).TrimEnd());
            toolButtons.Add((key, button));
            group.Children.Add(button);
            if (tool.Options is { } show) group.Children.Add(ToolButton(tool.Label + "选项", "\uE70D", show, 17));
            strip.Children.Add(group);
        }
    }

    private int topButtonCount;
    private string? foldedTool;
    private void BuildToolbars()
    {
        toolButtons.Clear();
        presets.Clear();
        lastPresets = null;
        TopItems.Children.Clear();
        FreeItems.Children.Clear();
        TopStrip.Visibility = prefs.ShowTop ? Visibility.Visible : Visibility.Collapsed;
        FillStrip(TopItems, prefs.Top, false);
        topButtonCount = toolButtons.Count;
        bool vertical = prefs.Dock is "Left" or "Right" || (prefs.Dock == "Float" && prefs.Vertical);
        FreeItems.Orientation = FreeLayout.Orientation = vertical ? Orientation.Vertical : Orientation.Horizontal;
        foldedTool = prefs.Folded ? ActiveKey : null;
        FillStrip(FreeItems, foldedTool != null ? [foldedTool] : prefs.Free, vertical);
        RefreshToolbarState();
        FitTopStrip();
        PlaceToolbar();
    }
}
