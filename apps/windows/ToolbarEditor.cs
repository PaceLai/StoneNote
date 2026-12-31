using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace StoneNote;

public sealed partial class MainWindow
{
    private void CustomizeToolbar() => RunFileCommand(async () =>
    {
        var drafts = new[] { new List<string>(prefs.Top), new List<string>(prefs.Free) };
        string Label(string key) => key switch
        {
            "|" => "── 分隔线 ──",
            "Colors" => "快捷色",
            "Widths" => "快捷粗细",
            _ => commands[key].Label
        };
        var keys = commands.Keys.Concat(new[] { "Colors", "Widths", "|" }).ToArray();
        var which = new ComboBox { ItemsSource = new[] { "顶部工具栏", "自由工具栏" }, SelectedIndex = 0 };
        var colors = new ComboBox { ItemsSource = new[] { "3 色", "4 色", "5 色", "6 色" }, SelectedIndex = prefs.ColorCount - 3 };
        var available = new ComboBox { ItemsSource = keys.Select(Label).ToArray(), SelectedIndex = 0, Width = 212 };
        var current = new ListView { Height = 212, SelectionMode = ListViewSelectionMode.Single };
        List<string> Items() => drafts[which.SelectedIndex];
        var add = new Button { Content = "添加" };
        var up = new Button { Content = "上移" };
        var down = new Button { Content = "下移" };
        var remove = new Button { Content = "移除" };
        add.Click += (_, _) =>
        {
            if (available.SelectedIndex < 0) return;
            var items = Items();
            var key = keys[available.SelectedIndex];
            int i = current.SelectedIndex < 0 ? items.Count : current.SelectedIndex + 1;
            items.Insert(i, key);
            Refresh(i);
        };
        void Move(int delta)
        {
            var items = Items();
            int i = current.SelectedIndex;
            (items[i], items[i + delta]) = (items[i + delta], items[i]);
            Refresh(i + delta);
        }
        up.Click += (_, _) => Move(-1);
        down.Click += (_, _) => Move(1);
        remove.Click += (_, _) =>
        {
            int i = current.SelectedIndex;
            Items().RemoveAt(i);
            Refresh(i);
        };
        var reset = new Button { Content = "恢复默认" };
        reset.Click += (_, _) =>
        {
            var d = new ToolbarPreferences();
            drafts[which.SelectedIndex] = which.SelectedIndex == 0 ? d.Top : d.Free;
            Refresh(0);
        };
        void Buttons()
        {
            int i = current.SelectedIndex;
            var items = Items();
            up.IsEnabled = i > 0;
            down.IsEnabled = i >= 0 && i + 1 < items.Count;
            remove.IsEnabled = i >= 0 && i < items.Count && (items[i] == "|" || items.Count(k => k != "|") > 1);
            add.IsEnabled = available.SelectedIndex >= 0 && items.Count < 64 &&
                (keys[available.SelectedIndex] == "|" || !items.Contains(keys[available.SelectedIndex]));
        }
        void Refresh(int index)
        {
            current.ItemsSource = Items().Select(Label).ToArray();
            current.SelectedIndex = Math.Min(index, Items().Count - 1);
            if (current.SelectedItem != null) current.ScrollIntoView(current.SelectedItem);
            Buttons();
        }
        which.SelectionChanged += (_, _) => Refresh(0);
        available.SelectionChanged += (_, _) => Buttons();
        current.SelectionChanged += (_, _) => Buttons();
        Refresh(0);
        static StackPanel ToolbarRow(params UIElement[] controls)
        {
            var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 5 };
            foreach (var control in controls) row.Children.Add(control);
            return row;
        }
        var body = new StackPanel
        {
            Spacing = 10,
            Children = {
                ToolbarRow(which, new TextBlock { Text = "快捷色数量", FontSize = 13, VerticalAlignment = VerticalAlignment.Center }, colors),
                ToolbarRow(available, add), current, ToolbarRow(up, down, remove, reset)
            }
        };
        var result = await ShowModal(new ContentDialog
        {
            XamlRoot = Root.XamlRoot,
            Title = "自定义工具栏",
            Content = body,
            PrimaryButtonText = "应用",
            CloseButtonText = "取消"
        });
        if (result == ContentDialogResult.Primary)
            ChangeLayout(() => { prefs.Top = drafts[0]; prefs.Free = drafts[1]; prefs.ColorCount = colors.SelectedIndex + 3; });
    });
}
