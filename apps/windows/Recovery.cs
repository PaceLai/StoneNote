using System;
using System.IO;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using static StoneNote.Native;
using static StoneNote.RecoveryFiles;

namespace StoneNote;

public sealed partial class MainWindow
{
    private Microsoft.UI.Dispatching.DispatcherQueueTimer? recoveryTimer;
    private readonly string recoveryRoot = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "StoneNote", "Recovery");
    private readonly string instanceId = Guid.NewGuid().ToString("N");
    private readonly bool[] hasLog = new bool[2];
    private FileStream? lease;
    private Task recoveryWrite = Task.CompletedTask;
    // Adopt both the log and its sidecar directory in place. Two slots
    // from one crashed instance share its exclusive lease.
    private readonly string?[] adopted = new string?[2];
    private readonly Dictionary<string, FileStream> recoveryLeases = new();
    private string LogPath(int slot) => adopted[slot] ?? Path.Combine(recoveryRoot, $"{instanceId}-{slot}.snr");

    private void EnsureLease()
    {
        if (lease != null) return;
        Directory.CreateDirectory(recoveryRoot);
        lease = LockInstance(recoveryRoot, instanceId);
    }

    private void StartRecovery()
    {
        if (closed || session == 0) return;
        // A XAML animation timer can stall when the window is occluded.
        recoveryTimer = queue.CreateTimer();
        recoveryTimer.Interval = TimeSpan.FromSeconds(3);
        recoveryTimer.IsRepeating = true;
        recoveryTimer.Tick += (_, _) =>
        {
            if (!closed && !fileBusy && recoveryWrite.IsCompleted)
                recoveryWrite = FlushRecovery();
        };
        recoveryTimer.Start();
        RunFileCommand(OfferRecovery);
    }

    private void RecoveryWarning(string? error)
    {
        if (error == null && RecoveryNotice.Visibility == Visibility.Collapsed) return;
        RecoveryNotice.Visibility = error == null ? Visibility.Collapsed : Visibility.Visible;
        RecoveryWarningText.Text = error ?? "";
    }

    private async Task<string?> RetireLog(int slot)
    {
        if (!hasLog[slot]) return null;
        try
        {
            // Reset even if just the attachment cleanup fails after unlink.
            sn_log_finish(session, slot, 0);
            await DeleteLog(LogPath(slot));
            if (adopted[slot] is string path)
            {
                adopted[slot] = null;
                string owner = Path.GetFileName(path)[..32];
                if (!adopted.Any(p => p != null && Path.GetFileName(p).StartsWith(owner, StringComparison.Ordinal))
                    && recoveryLeases.Remove(owner, out var held)) held.Dispose();
            }
            hasLog[slot] = false;
        }
        catch (Exception e)
        {
            string message = $"旧恢复文件无法清理，下次启动可能再次提示。{e.Message}";
            RecoveryWarning(message);
            return message;
        }
        return null;
    }

    private async Task FlushRecovery()
    {
        string? failure = null;
        for (int slot = 0; slot < 2 && !closed; slot++)
        {
            try
            {
                if (!Modified(slot))
                {
                    failure = await RetireLog(slot) ?? failure;
                    continue;
                }
                EnsureLease();
                var error = new ushort[2048];
                if (sn_log_capture(session, slot, out nint job, error) < 0)
                    throw new IOException(ErrorText(error));
                if (job == 0) continue;
                try
                {
                    string path = LogPath(slot);
                    int status = await Task.Run(() => sn_log_write(job, path, (nuint)path.Length, error));
                    if (status < 0) throw new IOException(ErrorText(error));
                    hasLog[slot] = true;
                }
                finally { sn_log_finish(session, slot, job); }
            }
            catch (Exception e) { failure = $"恢复文件更新失败，请手动保存。{e.Message}"; }
        }
        if (!closed) RecoveryWarning(failure);
    }

    private Task<ContentDialogResult> AskRecovery(int slot, DateTime when) =>
        ShowFileDialog($"要恢复{Kind(slot)}吗？",
            $"上次未正常关闭，最后记录时间为 {when:yyyy-MM-dd HH:mm:ss}。\n恢复会打开未命名副本，稍后处理可将记录保留到下次启动。",
            "恢复", "删除记录", "稍后处理");

    private async Task OfferRecovery()
    {
        EnsureLease();
        var candidates = await Task.Run(() => Scan(recoveryRoot, instanceId));
        bool[] handled = new bool[2];
        foreach (var file in candidates)
        {
            if (closed) return;
            var name = file.Name;
            int slot = name[33] - '0';
            if (handled[slot] || Modified(slot)) continue;
            string owner = name[..32];
            if (!recoveryLeases.TryGetValue(owner, out var ownerLock))
            {
                try { ownerLock = LockInstance(recoveryRoot, owner); }
                catch (IOException e) when ((e.HResult & 0xffff) == 32) { continue; }
            }
            try
            {
                file.Refresh();
                if (!file.Exists) continue;
                var choice = await AskRecovery(slot, file.LastWriteTime);
                if (choice == ContentDialogResult.Secondary) { await DeleteLog(file.FullName); continue; }
                handled[slot] = true;
                if (choice != ContentDialogResult.Primary) continue;
                try { await RecoverSlot(slot, file.FullName); }
                catch (Exception e)
                {
                    if (!closed) await ShowFileDialog("无法恢复文档", $"恢复记录已保留。\n{e.Message}\n{file.FullName}");
                }
            }
            finally
            {
                if (!closed && adopted[slot] == file.FullName) recoveryLeases[owner] = ownerLock;
                else if (!recoveryLeases.ContainsKey(owner)) ownerLock.Dispose();
            }
        }
    }

    private async Task RecoverSlot(int slot, string path)
    {
        var error = new ushort[2048];
        int torn = 0;
        nint incoming = await Task.Run(() => sn_recover(path, (nuint)path.Length, slot, out torn, error));
        if (incoming == 0) throw new IOException(ErrorText(error));
        try
        {
            if (closed) return;
            Tick();
            if (Modified(slot)) throw new IOException("当前文档已有新修改，未替换。");
            if (sn_install(session, incoming, error) < 0)
                throw new IOException(ErrorText(error));
            adopted[slot] = path;
            hasLog[slot] = true;
            ShowInstalled(slot, null);
            if (torn != 0)
                await ShowFileDialog("文档已恢复", "末尾记录不完整，已恢复到最后一次完整写入。");
        }
        finally { await Task.Run(() => sn_release_file(incoming)); }
    }
}
