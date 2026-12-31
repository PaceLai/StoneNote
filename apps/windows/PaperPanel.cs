using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text.Json;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using static StoneNote.Native;

namespace StoneNote;

public sealed partial class MainWindow
{
    private static readonly string[] Patterns = ["空白", "中式信笺", "美式横线", "宽横线", "窄横线", "网格", "网点", "康奈尔"];
    private static readonly string[] Tints = ["白纸蓝红", "白纸石墨", "米白朱红", "米白棕", "鼠尾草绿", "雾蓝", "浅玫瑰", "淡紫", "沙色", "炭灰", "午夜蓝", "纯黑"];
    private readonly double[] draft = new double[16];
    private readonly double[][] papers = new double[20][];
    private readonly HashSet<int> invalidFields = [];
    private readonly string paperFile = System.IO.Path.Combine(App.UserFolder, "paper-v1.json");
    private sealed class LibraryData
    {
        public Dictionary<string, double[]> Favorites { get; set; } = [];
        public double[]? Infinite { get; set; }
        public double[]? Paged { get; set; }
    }
    private LibraryData library = new();
    private bool loadingPaper;
    private string templateName = "";
    private bool WithPages => draft[13] > 0;
    private int PaperKind => (int)draft[0];
    private string Dimensions => $"{draft[11]:0.##} × {draft[12]:0.##} mm";

    private void InitPaper()
    {
        for (int i = 0; i < papers.Length; i++)
        {
            papers[i] = new double[16];
            sn_paper(session, i < 8 ? i + 10 : i + 12, 0, papers[i]);
        }
        PaperRange.SelectionChanged += (_, _) => PreviewPaper();
        try
        {
            if (!File.Exists(paperFile)) return;
            var data = JsonSerializer.Deserialize<LibraryData>(File.ReadAllText(paperFile));
            if (data?.Favorites == null || data.Favorites.Values.Any(v => v?.Length != 13))
                throw new InvalidDataException();
            library = data;
            if (library.Infinite is { Length: 13 } infinite) sn_paper(session, 5, 0, [..infinite, 0, 0, 0]);
            if (library.Paged is { Length: 13 } pages) sn_paper(session, 6, 0, [..pages, 0, 0, 0]);
        }
        catch (Exception ex) { RecoveryWarning("读取纸张收藏失败 · " + ex.Message); }
    }

    private void SaveLibrary(Action<LibraryData> change)
    {
        var next = new LibraryData { Favorites = new(library.Favorites), Infinite = library.Infinite, Paged = library.Paged };
        change(next);
        try
        {
            Directory.CreateDirectory(System.IO.Path.GetDirectoryName(paperFile)!);
            string temp = paperFile + "." + Environment.ProcessId;
            File.WriteAllText(temp, JsonSerializer.Serialize(next));
            File.Move(temp, paperFile, true);
            library = next;
            if (next.Paged is { Length: 13 } v) sn_paper(session, 6, 0, [..v, 0, 0, 0]);
            else sn_paper(session, 7, 0, draft);
            BuildPaper();
        }
        catch (Exception ex) { PaperError.Text = "保存收藏失败 · " + ex.Message; }
    }

    private void OpenPaper(object sender, RoutedEventArgs args)
    {
        if (session == 0 || fileBusy || failed || dialogOpen) return;
        Tick();
        if (sn_paper(session, 0, 0, draft) == 0) return;
        ToggleSettings(PaperPanel);
        PageOptions.Visibility = Visibility.Collapsed;
        MainTools.Visibility = PageBar.Visibility = Visibility.Collapsed;
        PaperToolbar.Visibility = Visibility.Visible;
        PaperPanel.Visibility = Visibility.Visible;
        PlaceToolbar();
        PaperTitle.Text = WithPages ? $"纸张样式  ·  第 {draft[13]} 页" : "纸张样式  ·  无限画布";
        templateName = "";
        loadingPaper = true;
        PaperRange.ItemsSource = WithPages
            ? new[] { "当前页", "全部普通页", "仅后续新增页", "全部普通页及后续新增页" }
            : new[] { "当前画布" };
        PaperRange.SelectedIndex = 0;
        PaperRange.Visibility = WithPages ? Visibility.Visible : Visibility.Collapsed;
        BuildPaper();
    }

    private void PreviewPaper()
    {
        if (loadingPaper || PaperPanel.Visibility != Visibility.Visible) return;
        int scope = PaperRange.SelectedIndex;
        RangeHint.Text = scope switch {
            2 => "仅预览，当前页不变。只设置本笔记的新增页样式。",
            1 or 3 => "跳过 PDF 背景页，保留各页尺寸和笔迹。",
            _ => WithPages ? "只改样式，保留本页尺寸和笔迹。" : "只改背景，保留已有笔迹。"
        };
        bool ok = invalidFields.Count == 0 && sn_paper(session, 1, scope, draft) != 0;
        ApplyStyleButton.IsEnabled = ok;
        PaperError.Text = ok ? "" : "请检查颜色和尺寸。线宽或点径必须小于间距。";
        ContrastWarning.Visibility = ok && draft[14] < 3 ? Visibility.Visible : Visibility.Collapsed;
        if (ok) Tick();
    }

    private void DismissPaper(object sender, RoutedEventArgs args) => FinishPaper(3);
    private void CommitPaper(object sender, RoutedEventArgs args) => FinishPaper(2);
    private void FinishPaper(int op)
    {
        if (op != 3 && !ApplyStyleButton.IsEnabled) return;
        if (sn_paper(session, op, PaperRange.SelectedIndex, draft) == 0 && op != 3)
        { PaperError.Text = "请先结束拖动再应用。"; return; }
        PaperPanel.Visibility = Visibility.Collapsed;
        PlaceToolbar();
        PaperToolbar.Visibility = Visibility.Collapsed;
        MainTools.Visibility = Visibility.Visible;
        PageBar.Visibility = paged ? Visibility.Visible : Visibility.Collapsed;
        Root.Focus(FocusState.Programmatic);
        Tick();
        if (paged) RefreshPageInfo();
    }

    private void WhiteInk(object sender, RoutedEventArgs args)
    {
        UsePen(false);
        palette.SetOpacity(100);
        ChooseColor(0xffffff);
        PreviewPaper();
    }

    private static StackPanel RowOf(params UIElement[] children)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 5 };
        foreach (var child in children) row.Children.Add(child);
        return row;
    }
    private static TextBlock Caption(string label) => new() { Text = label, FontSize = 13,
        TextWrapping = TextWrapping.Wrap, VerticalAlignment = VerticalAlignment.Center };
    private static Button Choice(string name, Action click, object? content = null)
    {
        var button = new Button { Content = content ?? name, IsTabStop = true, Padding = new Thickness(5, 2, 5, 2) };
        AutomationProperties.SetName(button, name);
        ToolTipService.SetToolTip(button, name);
        button.Click += (_, _) => click();
        return button;
    }

    private static Border SampleSheet(double[] v)
    {
        var ink = new SolidColorBrush(ToColor((int)v[2]));
        var accent = new SolidColorBrush(ToColor((int)v[3]));
        var sheet = new Canvas { Width = 50, Height = 46, Background = new SolidColorBrush(ToColor((int)v[1])) };
        void Mark(double x, double y, double w, double h, bool special = false)
        {
            var mark = new Rectangle { Width = w, Height = h, Fill = special ? accent : ink,
                Opacity = v[4] / 255, RadiusX = 0.7, RadiusY = 0.7 };
            Canvas.SetLeft(mark,x); Canvas.SetTop(mark,y); sheet.Children.Add(mark);
        }
        int kind = (int)v[0];
        int step = Math.Clamp((int)Math.Round(v[5]), 4, 14);
        if (kind == 2) for (int x = step; x < 49; x += step) Mark(x,0,1,46);
        if (kind == 4) { Mark(4,7,42,1,true); Mark(4,9,42,1,true); }
        if (kind == 5) Mark(10,0,1,46,true);
        if (kind == 6) { Mark(14,6,1,28,true); Mark(3,34,44,1,true); Mark(3,6,44,1,true); }
        for (int y = (kind is 4 or 6 ? 10 : 0)+step; kind != 0 && y < (kind == 6 ? 34 : 45); y += step)
        {
            if (kind == 3) { for (int x = step; x < 49; x += step) Mark(x,y,1.6,1.6); }
            else if (kind == 6) Mark(15,y,32,1);
            else if (kind == 4) Mark(4,y,42,1);
            else Mark(0,y,50,1);
        }
        return new Border { Child = sheet, BorderThickness = new Thickness(1),
            BorderBrush = new SolidColorBrush(ToColor(0xd2dcda)), CornerRadius = new CornerRadius(3) };
    }

    private void BuildPaper()
    {
        loadingPaper = true;
        invalidFields.Clear();
        var body = PaperBody.Children;
        body.Clear();
        body.Add(Caption("预设纸张"));
        StackPanel row = null!;
        int count = 0;
        for (int n = 0; n < 8; n++)
        {
            int i = n;
            if (!WithPages && papers[i][0] > 3) continue;
            if (count++ % 4 == 0) { row = RowOf(); body.Add(row); }
            var card = new StackPanel { Spacing = 4, HorizontalAlignment = HorizontalAlignment.Center };
            card.Children.Add(SampleSheet(papers[i]));
            card.Children.Add(new TextBlock { Text = Patterns[i], FontSize = 12, HorizontalAlignment = HorizontalAlignment.Center });
            var button = Choice(Patterns[i], () => { Array.Copy(papers[i],draft,11); BuildPaper(); }, card);
            button.Height = 78; button.Width = 65;
            if (draft[0] == papers[i][0] && (PaperKind != 1 || (draft[5] >= 7.5) == (i == 3)))
                button.Background = new SolidColorBrush(ToColor(0xdeeeea));
            row.Children.Add(button);
        }
        int selectedTint = Array.FindIndex(papers, 8, tint => tint.AsSpan(1, 4).SequenceEqual(draft.AsSpan(1, 4)));
        body.Add(Caption("配色 · " + (selectedTint < 8 ? "自定义" : Tints[selectedTint - 8])));
        for (int n = 0; n < 12; n++)
        {
            int i = n;
            if (i % 6 == 0) { row = RowOf(); body.Add(row); }
            var tint = papers[8+i];
            var icon = new Border { Width = 29, Height = 26, Background = new SolidColorBrush(ToColor((int)tint[1])),
                BorderBrush = new SolidColorBrush(ToColor((int)tint[2])), BorderThickness = new Thickness(1,1,1,4), CornerRadius = new CornerRadius(6) };
            row.Children.Add(Choice(Tints[i], () => { Array.Copy(tint,1,draft,1,4); BuildPaper(); }, icon));
        }
        var details = new StackPanel { Spacing = 5 };
        void Field(int index, string label, double min = 0, double max = 0, double step = 0.1)
        {
            bool rgb = index < 4;
            var input = new TextBox { Width = 96, Text = rgb ? $"{(int)draft[index]:X6}" : draft[index].ToString("0.######", CultureInfo.InvariantCulture) };
            AutomationProperties.SetName(input,label);
            var title = Caption(label); title.Width = 72;
            var line = RowOf(title,input);
            bool changing = false;
            Slider? slider = null;
            input.TextChanged += (_, _) => {
                if (changing || loadingPaper || !input.IsLoaded) return;
                var value = rgb ? input.Text.Trim().TrimStart('#') : input.Text.Trim();
                double number = 0;
                bool valid = rgb ? value.Length == 6 && int.TryParse(value,NumberStyles.HexNumber,null,out _)
                    : double.TryParse(value, NumberStyles.Float, CultureInfo.InvariantCulture, out number) && number >= min && number <= max && (index != 4 || number == Math.Truncate(number));
                if (!valid) invalidFields.Add(index);
                else {
                    invalidFields.Remove(index);
                    draft[index] = rgb ? Convert.ToInt32(value,16) : number;
                    changing = true;
                    if (slider != null) slider.Value = Math.Min(slider.Maximum, number);
                    changing = false;
                }
                PreviewPaper();
            };
            if (!rgb) {
                slider = new Slider { Minimum = min, Maximum = Math.Min(max,index switch { 4=>255, 5=>24, 6=>3, _=>120 }), StepFrequency = step, Width = 82 };
                slider.Value = Math.Min(slider.Maximum, draft[index]);
                AutomationProperties.SetName(slider,label);
                slider.ValueChanged += (_, args) => {
                    if (changing || loadingPaper || !input.IsLoaded) return;
                    input.Text = args.NewValue.ToString("0.######",CultureInfo.InvariantCulture);
                };
                line.Children.Add(slider);
            }
            details.Children.Add(line);
        }
        Field(1,"纸色 #");
        if (PaperKind != 0) {
            Field(2,"主线 #"); Field(3,"辅助线 #"); Field(4,"浓度 0–255",0,255,1);
            Field(5,"间距 mm",0.5,1000); Field(6,PaperKind == 3 ? "点径 mm" : "线宽 mm",0.01,100,0.01);
            if (PaperKind >= 4) Field(7,"边距 mm",PaperKind == 5 ? 0.1 : 0,10000);
            if (PaperKind is 4 or 6) Field(8,"顶部 mm",0.1,10000);
            if (PaperKind == 6) { Field(9,"提示栏 mm",0.1,10000); Field(10,"总结区 mm",0.1,10000); }
        }
        body.Add(new Expander { Header = "详细设置", Content = details, Padding = new Thickness(0), HorizontalAlignment = HorizontalAlignment.Stretch });
        body.Add(Caption(WithPages ? "我的收藏  ·  " + Dimensions : "我的收藏"));
        var name = new TextBox { PlaceholderText = "模板名称", MaxLength = 40, Text = templateName, Width = 161 };
        name.TextChanged += (_,_) => templateName = name.Text.Trim();
        body.Add(RowOf(name,Choice("另存收藏", () => {
            if (!ApplyStyleButton.IsEnabled) return;
            if (templateName == "" || library.Favorites.ContainsKey(templateName)) { PaperError.Text = "请输入未使用的名称，或选择覆盖。"; return; }
            SaveLibrary(data => data.Favorites[templateName] = draft[..13]);
        })));
        foreach (var (key, v) in library.Favorites)
        {
            if (!WithPages && v[0] > 3) continue;
            var label = v[11] > 0 ? $"{key}\n{v[11]:0.##} × {v[12]:0.##} mm" : key;
            var select = Choice(key, () => {
                Array.Copy(v, draft, WithPages && v[11] > 0 ? 13 : 11);
                templateName = key; BuildPaper();
            }, RowOf(SampleSheet(v), Caption(label)));
            select.Height = 58; select.MaxWidth = 260;
            body.Add(select);
            body.Add(RowOf(Choice("重命名", () => {
                if (templateName == "" || library.Favorites.ContainsKey(templateName)) { PaperError.Text = "先在名称框输入新名称。"; return; }
                SaveLibrary(data => { data.Favorites.Remove(key); data.Favorites[templateName] = v; });
            }),Choice("覆盖", () => { if (ApplyStyleButton.IsEnabled) SaveLibrary(data => data.Favorites[key] = draft[..13]); }),
            Choice("删除", () => SaveLibrary(data => data.Favorites.Remove(key)))));
        }
        if (WithPages) body.Add(Choice("在本页后插入  ·  " + Dimensions, () => FinishPaper(4)));
        body.Add(RowOf(Choice("设为新笔记默认", () => {
            if (ApplyStyleButton.IsEnabled) SaveLibrary(data => { if (WithPages) data.Paged = draft[..13]; else data.Infinite = draft[..13]; });
        }), Choice("恢复白纸默认", () => SaveLibrary(data => { if (WithPages) data.Paged = null; else data.Infinite = null; }))));
        body.Add(Caption((WithPages ? library.Paged : library.Infinite) == null ? "新笔记默认使用白纸" : "已设置自定义默认模板，仅用于新笔记"));
        loadingPaper = false;
        PreviewPaper();
    }
}
