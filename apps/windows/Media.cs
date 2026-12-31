using System;
using System.IO;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.Windows.Storage.Pickers;
using static StoneNote.Native;

namespace StoneNote;

public sealed partial class MainWindow
{
    private void RaiseClick(object sender, RoutedEventArgs args) => Tick(Command.Raise);
    private void LowerClick(object sender, RoutedEventArgs args) => Tick(Command.Lower);
    private void RotateClick(object sender, RoutedEventArgs args) => Tick(Command.Rotate);
    private void RemoveObjectClick(object sender, RoutedEventArgs args) => Tick(Command.RemoveObject);

    private FrameFlags? objectState;
    private static readonly string[] Modes = ["点选", "矩形套索", "自由套索"];
    private static readonly string[] Operations = ["替换选择", "添加选择", "减少选择"];
    private static readonly string[] Filters = ["笔迹", "图片", "PDF 对象"];
    private int SelectionOptions => (int)(objectState ?? 0) >> 9;
    private bool selectionConfigured;
    private int CurrentMode => selectionConfigured ? SelectionOptions & 3 : 2;

    private void StartSelection()
    {
        if (!selectionConfigured)
        {
            selectionConfigured = true;
            Tick(Command.Lasso);
        }
        else Tick(Command.SelectObject);
    }

    private void DeselectClick(object sender, RoutedEventArgs args) => Tick(Command.Deselect);

    private void SelectionMenu(object sender, RoutedEventArgs args)
    {
        var menu = new MenuFlyout { ShouldConstrainToRootBounds = false };
        void Group(string[] names, Command first, int mask)
        {
            if (menu.Items.Count > 0) menu.Items.Add(new MenuFlyoutSeparator());
            for (var i = 0; i < names.Length; ++i)
            {
                var command = first + i;
                var item = new ToggleMenuFlyoutItem {
                    Text = names[i], IsChecked = (mask & (1 << i)) != 0,
                    IsEnabled = first != Command.FilterInk || mask != (1 << i)
                };
                item.Click += (_, _) =>
                {
                    if (!selectionConfigured && first != Command.Pick) StartSelection();
                    selectionConfigured = true;
                    Tick(command);
                };
                menu.Items.Add(item);
            }
        }
        Group(Modes, Command.Pick, 1 << CurrentMode);
        Group(Operations, Command.Replace, 1 << ((SelectionOptions >> 2) & 3));
        Group(Filters, Command.FilterInk, (SelectionOptions >> 4) & 7);
        if (selecting) MenuAction(menu, "返回书写", () => SelectTool(false));
        menu.ShowAt((Button)sender);
    }

    private void UpdateObjectTools(FrameFlags flags)
    {
        flags &= FrameFlags.Selecting | FrameFlags.Selected | FrameFlags.IncompleteMedia | (FrameFlags)0x7ffffe00;
        if (objectState == flags) return;
        objectState = flags;
        var active = (flags & FrameFlags.Selecting) != 0;
        if (selecting != active)
        {
            selecting = active;
            Disarm();
        }
        var selected = (flags & FrameFlags.Selected) != 0;
        var count = SelectionOptions >> 7;
        SelectionCount.Content = $"{count}{(count == 32767 ? "+" : "")} 项 ▾";
        ObjectActions.Visibility = selected ? Visibility.Visible : Visibility.Collapsed;
        var warning = (flags & FrameFlags.IncompleteMedia) != 0 ? Visibility.Visible : Visibility.Collapsed;
        MediaWarning.Visibility = warning;
        RefreshToolbarState();
    }

    private void ImportClick(object sender, RoutedEventArgs args) => RunFileCommand(async () =>
    {
        sn_page_info(session, out var target);
        var picker = new FileOpenPicker(AppWindow.Id);
        foreach (var ext in new[] { ".png", ".jpg", ".jpeg", ".pdf" }) picker.FileTypeFilter.Add(ext);
        var file = await picker.PickSingleFileAsync();
        if (closed || file == null) return;
        await ImportMedia(file.Path, target);
    });

    private async Task ImportMedia(string path, PageInfo target)
    {
        var error = new ushort[2048];
        uint count = 0;
        var file = await Task.Run(() => sn_media_read(path, (nuint)path.Length, out count, error));
        if (file == 0) throw new IOException(ErrorText(error));
        try
        {
            if (closed) return;
            bool pdf = count > 0;
            var panel = new StackPanel { Spacing = 12 };
            panel.Children.Add(new TextBlock { Text = Path.GetFileName(path), TextWrapping = TextWrapping.Wrap });
            var page = new TextBox { Header = $"目标页（共 {target.Count} 页）", Text = (target.Index + 1).ToString() };
            if (target.Count > 0) panel.Children.Add(page);
            var mode = new ComboBox { Header = "插入方式", HorizontalAlignment = HorizontalAlignment.Stretch };
            var pages = new TextBox { Header = $"PDF 页码（共 {count} 页）", Text = "1", MaxLength = 1024 };
            if (pdf)
            {
                mode.Items.Add("单页自由对象");
                if (target.Count > 0)
                {
                    mode.Items.Add("在目标页之前插入背景页");
                    mode.Items.Add("在目标页之后插入背景页");
                }
                mode.SelectedIndex = 0;
                panel.Children.Add(mode);
                panel.Children.Add(pages);
                if (target.Count > 0)
                    panel.Children.Add(new TextBlock { Text = "背景页按输入顺序插入，例如 3,1-2。", FontSize = 13 });
                panel.Children.Insert(0, new TextBlock {
                    Text = "笔记会保存整份原始 PDF。分享笔记时，对方也能获取未显示的页面。",
                    TextWrapping = TextWrapping.Wrap, Foreground = new SolidColorBrush(Windows.UI.Color.FromArgb(255, 151, 70, 22))
                });
            }
            var problem = new TextBlock { TextWrapping = TextWrapping.Wrap,
                Foreground = new SolidColorBrush(Windows.UI.Color.FromArgb(255, 155, 51, 48)) };
            panel.Children.Add(problem);
            var dialog = new ContentDialog {
                XamlRoot = Root.XamlRoot, Title = pdf ? "插入 PDF" : "插入图片",
                Content = new ScrollViewer { Content = panel, MaxHeight = Math.Max(150, Root.ActualHeight - 220) },
                PrimaryButtonText = "插入", CloseButtonText = "取消"
            };
            dialog.PrimaryButtonClick += (_, args) =>
            {
                args.Cancel = true;
                if (closed) return;
                if (!int.TryParse(page.Text, out int number) || number < 1 || number > Math.Max(1, target.Count))
                {
                    problem.Text = "请填写有效的目标页。";
                    problem.StartBringIntoView();
                    return;
                }
                string range = pages.Text;
                if (sn_media_insert(session, file, target.LayoutId, number - 1, pdf ? mode.SelectedIndex : 0,
                                    range, (nuint)range.Length, error) < 0)
                {
                    problem.Text = ErrorText(error);
                    problem.StartBringIntoView();
                    return;
                }
                args.Cancel = false;
            };
            if (await ShowModal(dialog) == ContentDialogResult.Primary && !closed)
            {
                Tick(Command.Redraw);
                if (paged) RefreshPageInfo();
            }
        }
        // A duplicate import may still own a full original after interning.
        finally { await Task.Run(() => sn_media_release(file)); }
    }
}
