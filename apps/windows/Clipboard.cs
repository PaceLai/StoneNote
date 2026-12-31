using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.ApplicationModel.DataTransfer;
using Windows.Graphics.Imaging;
using Windows.Storage.Streams;
using static StoneNote.Native;

namespace StoneNote;

public sealed partial class MainWindow
{
    private enum ClipAction { Copy, Cut, Paste, Image }

    private void CopyClick(object sender, RoutedEventArgs args) => Clip(ClipAction.Copy);
    private void CutClick(object sender, RoutedEventArgs args) => Clip(ClipAction.Cut);

    private void PasteMenu(double x, double y)
    {
        if (closed || dialogOpen || fileBusy) return;
        var menu = new MenuFlyout { ShouldConstrainToRootBounds = false };
        void Add(string label, string shortcut, ClipAction action)
        {
            var item = new MenuFlyoutItem { Text = label, KeyboardAcceleratorTextOverride = shortcut };
            item.Click += (_, _) => Clip(action, x, y);
            menu.Items.Add(item);
        }
        Add("粘贴", "Ctrl+V", ClipAction.Paste);
        if (SystemClip.HasSelection) Add("粘贴为图片", "Ctrl+Shift+V", ClipAction.Image);
        menu.ShowAt(Host, new Windows.Foundation.Point(x, y));
    }

    private void Clip(ClipAction action, double x = double.NaN, double y = double.NaN)
    {
        bool writing = action is ClipAction.Copy or ClipAction.Cut;
        if (writing && (!selecting || (SelectionOptions >> 7) == 0)) return;
        if (closed || session == 0 || dialogOpen) return;
        if (fileBusy)
        {
            if (clipRunning && !writing)
            {
                sn_page_info(session, out var target);
                waitingPastes.Enqueue((action, x, y, target.LayoutId));
            }
            return;
        }
        uint version = SystemClip.Version();
        RunFileCommand(async () =>
        {
            clipRunning = true;
            try
            {
                await Transfer(action, x, y, version);
                while (!closed && !closePending && waitingPastes.TryDequeue(out var paste))
                {
                    sn_page_info(session, out var current);
                    if (current.LayoutId != paste.Layout) throw new IOException("目标笔记已改变，请重新粘贴。");
                    await Transfer(paste.Action, paste.X, paste.Y, SystemClip.Version());
                }
            }
            finally
            {
                clipRunning = false;
                waitingPastes.Clear();
            }
        });
    }

    private bool clipRunning;
    private readonly System.Collections.Generic.Queue<(ClipAction Action, double X, double Y, ulong Layout)> waitingPastes = new();

    private async Task Transfer(ClipAction action, double x, double y, uint version)
    {
        bool writing = action is ClipAction.Copy or ClipAction.Cut;
        var error = new ushort[2048];
        var job = sn_clip_begin(session, (int)action, x, y, error);
        if (job == 0) throw new IOException(ErrorText(error));
        var root = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                                "StoneNote", "Clipboard");
        var owner = WinRT.Interop.WindowNative.GetWindowHandle(this);
        string input = Path.Combine(root, Guid.NewGuid().ToString("N") + ".input");
        Task<int> Prepare(string path) =>
            Task.Run(() => sn_clip_prepare(job, path, (nuint)path.Length, error));
        try
        {
            Directory.CreateDirectory(root);
            if (version != SystemClip.Version()) throw new IOException("剪贴板已变化，请重试。");
            var token = writing ? Guid.NewGuid().ToString("N") : SystemClip.Selection(owner);
            int flags = token == null ? 4 : await Prepare(Path.Combine(root, token));
            if (flags == 4)
            {
                await SystemClip.ReadImage(owner, input);
                flags = await Prepare(input);
                if (token != null && action == ClipAction.Paste) flags |= 1;
            }
            if (flags < 0) throw new IOException(ErrorText(error));
            if (closed) return;
            if (writing)
            {
                var png = Path.Combine(root, "png", token + ".png");
                var payload = await Task.Run(() => SystemClip.Encode(png));
                if (closed) return;
                SystemClip.Publish(owner, token!, payload, version);
            }
            else if (version != SystemClip.Version()) throw new IOException("剪贴板已变化，请重新粘贴。");
            if (sn_clip_commit(session, job, error) < 0) throw new IOException(ErrorText(error));
            Tick(Command.Redraw);
            if ((flags & 2) != 0)
                await ShowFileDialog("已粘贴 PDF", "笔记将包含整份 PDF 原件，包括未显示的页面。");
            else if ((flags & 1) != 0)
                await ShowFileDialog("已粘贴为图片", "可编辑内容已失效，已使用剪贴板中的图片。");
        }
        finally
        {
            await Task.Run(() => { sn_clip_release(job); File.Delete(input); });
        }
    }
}

// Eager native formats survive closing the source process. The registered
// format holds a UUID only. No file paths or editable resources leave the app.
internal static class SystemClip
{
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern uint RegisterClipboardFormat(string name);
    [DllImport("user32.dll")] private static extern bool OpenClipboard(nint owner);
    [DllImport("user32.dll")] private static extern bool CloseClipboard();
    [DllImport("user32.dll")] private static extern bool EmptyClipboard();
    [DllImport("user32.dll")] private static extern bool IsClipboardFormatAvailable(uint format);
    [DllImport("user32.dll")] private static extern nint SetClipboardData(uint format, nint data);
    [DllImport("user32.dll")] private static extern nint GetClipboardData(uint format);
    [DllImport("user32.dll", EntryPoint = "GetClipboardSequenceNumber")] internal static extern uint Version();
    [DllImport("kernel32.dll")] private static extern nint GlobalAlloc(uint flags, nuint size);
    [DllImport("kernel32.dll")] private static extern nint GlobalFree(nint handle);
    [DllImport("kernel32.dll")] private static extern nuint GlobalSize(nint handle);
    [DllImport("kernel32.dll")] private static extern nint GlobalLock(nint handle);
    [DllImport("kernel32.dll")] private static extern bool GlobalUnlock(nint handle);
    private static readonly uint Token = RegisterClipboardFormat("StoneNote.Selection.v1");
    private static readonly uint Png = RegisterClipboardFormat("PNG");
    internal static bool HasSelection => IsClipboardFormatAvailable(Token);

    private static byte[] Read(nint owner, uint format, int limit)
    {
        if (!OpenClipboard(owner)) throw new IOException("剪贴板正在使用，请重试。");
        try
        {
            var handle = GetClipboardData(format);
            var size = handle == 0 ? 0 : GlobalSize(handle);
            if (size == 0 || size > (nuint)limit) throw new IOException("剪贴板数据无效或过大。");
            var bytes = new byte[(int)size];
            var data = GlobalLock(handle);
            if (data == 0) throw new IOException("读取剪贴板失败。");
            try { Marshal.Copy(data, bytes, 0, bytes.Length); }
            finally { GlobalUnlock(handle); }
            return bytes;
        }
        finally { CloseClipboard(); }
    }
    internal static string? Selection(nint owner)
    {
        if (!HasSelection) return null;
        var data = Read(owner, Token, 64);
        return data.Length >= 16 ? new Guid(data.AsSpan(0, 16)).ToString("N") : null;
    }

    internal static async Task ReadImage(nint owner, string path)
    {
        if (IsClipboardFormatAvailable(Png))
        {
            await File.WriteAllBytesAsync(path, Read(owner, Png, 128 << 20));
            return;
        }
        var view = Clipboard.GetContent();
        if (!view.Contains(StandardDataFormats.Bitmap)) throw new IOException("剪贴板中没有可粘贴的图片。");
        using var source = await (await view.GetBitmapAsync()).OpenReadAsync();
        var decoder = await BitmapDecoder.CreateAsync(source);
        if (decoder.PixelWidth > 8192 || decoder.PixelHeight > 8192 ||
            (ulong)decoder.PixelWidth * decoder.PixelHeight > 16777216)
            throw new IOException("图片超过解码限制。");
        using var image = await decoder.GetSoftwareBitmapAsync(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Straight);
        using var file = File.Create(path);
        using var stream = file.AsRandomAccessStream();
        var encoder = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, stream);
        encoder.SetSoftwareBitmap(image);
        await encoder.FlushAsync();
    }

    internal static async Task<(byte[] Png, byte[] Dib)> Encode(string path)
    {
        var png = await File.ReadAllBytesAsync(path);
        using var file = File.OpenRead(path);
        using var stream = file.AsRandomAccessStream();
        var decoder = await BitmapDecoder.CreateAsync(stream);
        var pixels = (await decoder.GetPixelDataAsync(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Straight,
            new BitmapTransform(), ExifOrientationMode.IgnoreExifOrientation,
            ColorManagementMode.DoNotColorManage)).DetachPixelData();
        // Top-down BITMAPV5HEADER with explicit alpha for native editors.
        var dib = new byte[124 + pixels.Length];
        using var header = new BinaryWriter(new MemoryStream(dib));
        header.Write(124); header.Write(decoder.PixelWidth); header.Write(-(int)decoder.PixelHeight);
        header.Write((short)1); header.Write((short)32); header.Write(3); header.Write(pixels.Length);
        header.Write(0); header.Write(0); header.Write(0); header.Write(0);
        header.Write(0x00ff0000); header.Write(0x0000ff00); header.Write(0x000000ff);
        header.Write(0xff000000u); header.Write(0x73524742);
        pixels.CopyTo(dib, 124);
        return (png, dib);
    }
    private static void Set(uint format, byte[] bytes)
    {
        var handle = GlobalAlloc(2, (nuint)bytes.Length);
        if (handle == 0) throw new OutOfMemoryException();
        try
        {
            var ptr = GlobalLock(handle);
            if (ptr == 0) throw new IOException("剪贴板内存不可用。");
            try { Marshal.Copy(bytes, 0, ptr, bytes.Length); }
            finally { GlobalUnlock(handle); }
            if (SetClipboardData(format, handle) == 0) throw new IOException("写入系统剪贴板失败。");
            handle = 0;
        }
        finally { if (handle != 0) GlobalFree(handle); }
    }
    internal static void Publish(nint owner, string token, (byte[] Png, byte[] Dib) payload, uint version)
    {
        if (Token == 0 || Png == 0 || !OpenClipboard(owner)) throw new IOException("剪贴板正在使用，请重试。");
        try
        {
            if (version != Version()) throw new IOException("剪贴板已变化，已保留新内容，请重试。");
            if (!EmptyClipboard()) throw new IOException("无法写入剪贴板。");
            Set(Png, payload.Png);
            Set(17, payload.Dib);
            Set(Token, Guid.ParseExact(token, "N").ToByteArray());
        }
        finally { CloseClipboard(); }
    }
}
