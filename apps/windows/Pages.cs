using System;
using System.Globalization;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.System;
using static StoneNote.Native;

namespace StoneNote;

public sealed partial class MainWindow
{
    private PageInfo page;
    private bool deleteArmed;
    private const string ResizeHint = "缩小纸张会隐藏越界部分。扩大后可重新看到，笔迹和对象的位置、大小保持不变。";

    private void RefreshPageInfo()
    {
        sn_page_info(session, out var next);
        if (next.Count == 0 || next.Equals(page)) return;
        page = next;
        RefreshToolbarState();
        Disarm();
        PageNumber.Text = (page.Index + 1).ToString();
        PageTotal.Text = $"/ {page.Count}";
        PageSizeLabel.Text = $"{page.WidthMm:0.##} × {page.HeightMm:0.##} mm";
        PreviousPage.IsEnabled = MoveEarlier.IsEnabled = page.Index > 0;
        NextPage.IsEnabled = MoveLater.IsEnabled = page.Index + 1 < page.Count;
        DeletePageButton.IsEnabled = page.Count > 1;
        if (PageOptions.Visibility == Visibility.Visible) LoadPaper();
    }

    private void PageCommand(Command op, int index, double y = 0, double z = 0)
    {
        Disarm();
        Root.Focus(FocusState.Programmatic);
        Tick(op, index, y, z);
        PageNumber.Text = (page.Index + 1).ToString();
    }

    private void PageNumberLostFocus(object sender, RoutedEventArgs args) =>
        PageNumber.Text = (page.Index + 1).ToString();

    private void PageNumberKeyDown(object sender, KeyRoutedEventArgs args)
    {
        if (args.Key != VirtualKey.Enter && args.Key != VirtualKey.Escape) return;
        args.Handled = true;
        if (args.Key == VirtualKey.Enter && int.TryParse(PageNumber.Text, out var number)
            && number >= 1 && number <= page.Count)
        {
            PageCommand(Command.GoToPage, number - 1);
        }
        else
        {
            PageNumber.Text = (page.Index + 1).ToString();
            Root.Focus(FocusState.Programmatic);
        }
    }

    private void PreviousClick(object sender, RoutedEventArgs args) => PageCommand(Command.GoToPage, page.Index - 1);
    private void NextClick(object sender, RoutedEventArgs args) => PageCommand(Command.GoToPage, page.Index + 1);
    private void FitWidthClick(object sender, RoutedEventArgs args) => PageCommand(Command.FitWidth, page.Index);
    private void FitPageClick(object sender, RoutedEventArgs args) => PageCommand(Command.FitPage, page.Index);
    private void MoveEarlierClick(object sender, RoutedEventArgs args) => PageCommand(Command.MovePage, page.Index, page.Index - 1);
    private void MoveLaterClick(object sender, RoutedEventArgs args) => PageCommand(Command.MovePage, page.Index, page.Index + 1);
    private void AddPageClick(object sender, RoutedEventArgs args) =>
        PageCommand(Command.InsertPage, page.Index + 1, Math.Round(page.WidthMm, 6), Math.Round(page.HeightMm, 6));

    private void DeletePageClick(object sender, RoutedEventArgs args)
    {
        if (deleteArmed && confirmTimer.IsEnabled)
        {
            PageCommand(Command.RemovePage, page.Index);
            return;
        }
        Disarm();
        deleteArmed = true;
        DeletePageButton.Content = $"确认删除第 {page.Index + 1} 页";
        confirmTimer.Start();
    }

    private void TogglePageOptions(object sender, RoutedEventArgs args)
    {
        Disarm();
        if (PageOptions.Visibility == Visibility.Visible)
            PageOptions.Visibility = Visibility.Collapsed;
        else
        {
            LoadPaper();
            PageOptions.Visibility = Visibility.Visible;
        }
        Root.Focus(FocusState.Programmatic);
    }

    private void LoadPaper()
    {
        PaperWidth.Text = page.WidthMm.ToString("0.######");
        PaperHeight.Text = page.HeightMm.ToString("0.######");
        PaperHint.Text = ResizeHint;
    }

    private void PaperPreset(object sender, RoutedEventArgs args)
    {
        var (width, height) = (string)((Button)sender).Tag switch
        {
            "A3" => (297.0, 420.0),
            "A5" => (148.0, 210.0),
            "B5" => (176.0, 250.0),
            "Letter" => (215.9, 279.4),
            _ => (210.0, 297.0)
        };
        PaperWidth.Text = width.ToString();
        PaperHeight.Text = height.ToString();
        PaperHint.Text = ResizeHint;
    }

    private void RotatePaper(object sender, RoutedEventArgs args) =>
        (PaperWidth.Text, PaperHeight.Text) = (PaperHeight.Text, PaperWidth.Text);

    private void ApplyPaper(object sender, RoutedEventArgs args) => UsePaper(Command.ResizePage, page.Index);
    private void InsertBeforeClick(object sender, RoutedEventArgs args) => UsePaper(Command.InsertPage, page.Index);
    private void InsertAfterClick(object sender, RoutedEventArgs args) => UsePaper(Command.InsertPage, page.Index + 1);

    private void UsePaper(Command op, int index)
    {
        static bool Read(TextBox box, out double mm) =>
            double.TryParse(box.Text, NumberStyles.Float, CultureInfo.CurrentCulture, out mm)
            && mm is >= 1 and <= 10000;
        if (!Read(PaperWidth, out var w) || !Read(PaperHeight, out var h))
        {
            PaperHint.Text = "宽度和高度请输入 1 至 10000 之间的数值，单位为毫米。";
            return;
        }
        PageCommand(op, index, Math.Round(w, 6), Math.Round(h, 6));
        LoadPaper();
    }
}
