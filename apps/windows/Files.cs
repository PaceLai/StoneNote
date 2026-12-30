using System;
using System.IO;
using System.Threading.Tasks;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.Windows.Storage.Pickers;
using Windows.System;
using static StoneNote.Native;

namespace StoneNote;

public sealed partial class MainWindow
{
    private readonly string?[] paths = new string?[2];
    private int CurrentSlot => paged ? 1 : 0;
    private bool fileBusy, closePending, allowClose, dialogOpen;
    private (int Slot, string? Path, bool Modified)? displayedFile;

    private void SetupFiles()
    {
        UpdateFileTitle(false);
        Shortcut(VirtualKey.O, OpenFile, true);
        Shortcut(VirtualKey.S, () => SaveFile(false), true);
        Shortcut(VirtualKey.S, () => SaveFile(true), true, true);
        AppWindow.Closing += OnClosing;
    }

    private static string Kind(int slot) => slot == 0 ? "无限画布" : "分页文档";
    private string NameOf(int slot) => Path.GetFileName(paths[slot]) ?? "未命名";
    private void UpdateFileTitle(bool modified)
    {
        var key = (CurrentSlot, paths[CurrentSlot], modified);
        if (key == displayedFile) return;
        displayedFile = key;
        Title = $"{(modified ? "*" : "")}{NameOf(CurrentSlot)}  ·  {Kind(CurrentSlot)}  ·  StoneNote 0.0.9";
    }

    private void ToggleFiles(object sender, RoutedEventArgs args)
    {
        FileBar.Visibility = FileBar.Visibility == Visibility.Visible ? Visibility.Collapsed : Visibility.Visible;
        Root.Focus(FocusState.Programmatic);
    }

    private void OpenClick(object sender, RoutedEventArgs args) => OpenFile();
    private void SaveClick(object sender, RoutedEventArgs args) => SaveFile(false);
    private void SaveAsClick(object sender, RoutedEventArgs args) => SaveFile(true);

    private Task<ContentDialogResult> Ask(int slot, string action) =>
        ShowFileDialog("要保存更改吗？",
            $"{action}后，{Kind(slot)}「{NameOf(slot)}」中未保存的更改将丢失。",
            "保存", "不保存");

    private async Task<ContentDialogResult> ShowFileDialog(string title, string message,
        string primary = "", string secondary = "", string close = "取消")
    {
        var dialog = new ContentDialog
        {
            XamlRoot = Root.XamlRoot,
            Title = title,
            Content = new TextBlock { Text = message, TextWrapping = TextWrapping.Wrap },
            PrimaryButtonText = primary,
            SecondaryButtonText = secondary,
            CloseButtonText = primary.Length == 0 ? "确定" : close,
            DefaultButton = primary.Length == 0 ? ContentDialogButton.Close : ContentDialogButton.Primary
        };
        return await ShowModal(dialog);
    }

    private async Task<ContentDialogResult> ShowModal(ContentDialog dialog)
    {
        dialog.Resources["AccentButtonBackground"] = new SolidColorBrush(Windows.UI.Color.FromArgb(255, 21, 95, 84));
        dialog.Resources["AccentButtonBackgroundPointerOver"] = new SolidColorBrush(Windows.UI.Color.FromArgb(255, 27, 112, 99));
        dialog.Resources["AccentButtonBackgroundPressed"] = new SolidColorBrush(Windows.UI.Color.FromArgb(255, 15, 76, 67));

        // The ink HWND sits above XAML and otherwise captures dialog clicks.
        dialogOpen = true;
        try
        {
            sn_suspend_input(session, 1);
            Tick(Command.Cancel);
            return await dialog.ShowAsync();
        }
        finally
        {
            dialogOpen = false;
            if (!closed)
            {
                sn_suspend_input(session, 0);
                Root.Focus(FocusState.Programmatic);
            }
        }
    }

    private static string ErrorText(ushort[] error) => OutputText(error);

    private async void RunFileCommand(Func<Task> command)
    {
        if (closed || fileBusy || session == 0) return;
        fileBusy = true;
        FileButton.IsEnabled = false;
        FileBar.Visibility = Visibility.Collapsed;
        Disarm();
        try
        {
            await recoveryWrite;
            if (closed) return;
            Tick();
            await command();
        }
        catch (Exception e)
        {
            closePending = false;
            if (!closed)
            {
                try { await ShowFileDialog("文件操作失败", e.Message); }
                catch (Exception)
                {
                    // A disconnected XamlRoot cannot host another dialog.
                    Warning.Text = "文件操作失败  ·  " + e.Message;
                    Notice.Visibility = Visibility.Visible;
                }
            }
        }
        finally
        {
            fileBusy = false;
            if (!closed)
            {
                FileButton.IsEnabled = true;
                if (closePending)
                {
                    closePending = false;
                    queue.TryEnqueue(RequestClose);
                }
            }
        }
    }

    private DocumentInfo FileInfoFor(int slot)
    {
        sn_document_info(session, slot, out var info);
        return info;
    }
    private bool Modified(int slot) => FileInfoFor(slot).Modified != 0;
    private static bool SamePath(string a, string? b) =>
        b != null && string.Equals(Path.GetFullPath(a), Path.GetFullPath(b), StringComparison.OrdinalIgnoreCase);

    private void SaveFile(bool saveAs)
    {
        int slot = CurrentSlot;
        RunFileCommand(() => SaveSlot(slot, saveAs));
    }

    private async Task<bool> SaveSlot(int slot, bool saveAs = false)
    {
        var path = paths[slot];
        if (path == null || saveAs)
        {
            var picker = new FileSavePicker(AppWindow.Id)
            {
                SuggestedFileName = path == null ? Kind(slot) : Path.GetFileNameWithoutExtension(path),
                DefaultFileExtension = NoteFormat.Suffix
            };
            picker.FileTypeChoices.Add($"{NoteFormat.Name} 文档", [NoteFormat.Suffix]);
            path = (await picker.PickSaveFileAsync())?.Path;
            if (closed || string.IsNullOrEmpty(path)) return false;
        }
        await WriteSlot(slot, path);
        return !closed;
    }

    private async Task WriteSlot(int slot, string path)
    {
        if (SamePath(path, paths[1 - slot]))
            throw new IOException("另一份打开的文档正在使用此文件，请另选文件名。");
        Tick();
        var error = new ushort[2048];
        nint snapshot = sn_snapshot(session, slot, error);
        if (snapshot == 0) throw new IOException(ErrorText(error));
        bool success = false;
        try
        {
            // Only a detached snapshot goes to the worker. F7 and new edits
            // can proceed while the file is being encoded and replaced.
            success = await Task.Run(() => sn_write(snapshot, path, (nuint)path.Length, error) == 0);
            if (!success) throw new IOException(ErrorText(error));
            paths[slot] = path;
        }
        finally { sn_finish_save(session, slot, snapshot, success ? 1 : 0); }
        if (closed) return;
        if (!Modified(slot)) await RetireLog(slot);
        UpdateFileTitle(Modified(CurrentSlot));
    }

    private void OpenFile() => RunFileCommand(async () =>
    {
        var picker = new FileOpenPicker(AppWindow.Id);
        picker.FileTypeFilter.Add(NoteFormat.Suffix);
        var file = await picker.PickSingleFileAsync();
        if (!closed && file != null) await ReadFile(file.Path);
    });

    private async Task ReadFile(string path)
    {
        // Validate first. After saving the outgoing file, read again to
        // handle both opening the same path and edits made during the save.
        while (!closed)
        {
            var error = new ushort[2048];
            int slot = 0;
            nint incoming = await Task.Run(() => sn_read(path, (nuint)path.Length, out slot, error));
            if (incoming == 0) throw new IOException(ErrorText(error));
            try
            {
                if (closed) return;
                Tick();
                if (SamePath(path, paths[1 - slot]))
                    throw new IOException("此路径已绑定到另一种文档，请先将另一份文档另存为。");
                if (Modified(slot))
                {
                    var choice = await Ask(slot, "打开文件");
                    if (choice == ContentDialogResult.Primary)
                    {
                        if (!await SaveSlot(slot)) return;
                        continue;
                    }
                    if (choice != ContentDialogResult.Secondary) return;
                }
                if (sn_install(session, incoming, error) < 0) throw new IOException(ErrorText(error));
                ShowInstalled(slot, path);
                await RetireLog(slot);
                return;
            }
            finally { await Task.Run(() => sn_release_file(incoming)); }
        }
    }

    private void ShowInstalled(int slot, string? path)
    {
        paths[slot] = path;
        PageOptions.Visibility = Visibility.Collapsed;
        Disarm();
        if (slot == CurrentSlot) RestoreAppearance();
        Tick(Command.Redraw);
        if (paged) RefreshPageInfo();
    }

    private void OnClosing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        if (allowClose || closed || session == 0) return;
        args.Cancel = true;
        if (dialogOpen) return;
        if (fileBusy) { closePending = true; return; }
        queue.TryEnqueue(RequestClose);
    }

    private void RequestClose() => RunFileCommand(async () =>
    {
        closePending = false;
        var discarded = new DocumentInfo?[2];
        // Recheck after asynchronous saves, including changes to either
        // document while a picker or worker was active.
        while (!closed)
        {
            Tick(Command.Cancel);
            int? save = null;
            foreach (int slot in new[] { CurrentSlot, 1 - CurrentSlot })
            {
                var info = FileInfoFor(slot);
                if (info.Modified == 0 || info.Equals(discarded[slot])) continue;
                var choice = await Ask(slot, "关闭窗口");
                if (choice == ContentDialogResult.Primary) { save = slot; break; }
                if (choice != ContentDialogResult.Secondary) return;
                discarded[slot] = info;
            }
            if (save == null)
            {
                // The final decision covers the state just checked. Prevent
                // new ink and shortcuts while the worker retires both logs.
                dialogOpen = true;
                Root.IsHitTestVisible = false;
                sn_suspend_input(session, 1);
                try
                {
                    var first = await RetireLog(0);
                    var second = await RetireLog(1);
                    if ((first ?? second) is string warning)
                        await ShowFileDialog("无法清理恢复记录", warning);
                    allowClose = true;
                    Close();
                    return;
                }
                finally
                {
                    if (!closed)
                    {
                        dialogOpen = false;
                        Root.IsHitTestVisible = true;
                        sn_suspend_input(session, 0);
                    }
                }
            }
            if (!await SaveSlot(save.Value)) return;
        }
    });
}
