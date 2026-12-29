using Microsoft.UI.Xaml;
using Canvas = Microsoft.UI.Xaml.Controls.Canvas;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Dispatching;
using System;
using System.Runtime.InteropServices;
using System.Threading;
using Windows.Foundation;
using VirtualKey = Windows.System.VirtualKey;
using WinRT;
using static StoneNote.Native;

namespace StoneNote;

public sealed partial class MainWindow : Window
{
    [DllImport("stonenote_ffi", CallingConvention = CallingConvention.Cdecl)]
    private static extern void sn_probe_region(nint session, int l, int t, int r, int b);

    [StructLayout(LayoutKind.Sequential)]
    private struct Reading
    {
        public nuint Strokes, Points, Inside, WithPressure;
        public int Writing;
    }

    [DllImport("stonenote_ffi", CallingConvention = CallingConvention.Cdecl)]
    private static extern void sn_probe_read(nint session, double x, double y, double w, double h, out Reading data);

    private readonly ushort[] message = new ushort[2048];
    private readonly DispatcherQueue queue;
    private readonly DispatcherQueueTimer refresh;
    private readonly Wake wake;
    private nint session;
    private Layout layout;
    private int pending, clicks;
    private bool erasing, hidden, retry, failed, closed;
    private uint? drag;
    private Point grab;
    private double left = double.NaN, top;
    private nint Owner => WinRT.Interop.WindowNative.GetWindowHandle(this);

    public MainWindow()
    {
        InitializeComponent();
        queue = DispatcherQueue;
        wake = WakeUp;
        AppWindow.Resize(new Windows.Graphics.SizeInt32(1120, 760));
        Host.Loaded += (_, _) =>
        {
            Root.Focus(FocusState.Programmatic);
            Root.XamlRoot.Changed += (_, _) => LayoutHost();
            LayoutHost();
        };
        Host.SizeChanged += (_, _) => LayoutHost();
        Shortcut(VirtualKey.F6, ToggleBlock);
        Shortcut(VirtualKey.F12, ToggleStats);
        refresh = queue.CreateTimer();
        refresh.Interval = TimeSpan.FromMilliseconds(150);
        refresh.Tick += (_, _) => Refresh();
        Activated += (_, e) =>
        {
            if (e.WindowActivationState == WindowActivationState.Deactivated)
            {
                CancelDrag();
                Tick(Command.Cancel);
            }
            else Tick(Command.Redraw);
        };
        Closed += (_, _) =>
        {
            closed = true;
            refresh.Stop();
            if (session == 0) return;
            try { DetachSwapChain(); }
            finally { sn_close(session); session = 0; }
        };
    }

    private void Shortcut(VirtualKey key, RoutedEventHandler action)
    {
        var shortcut = new KeyboardAccelerator { Key = key };
        shortcut.Invoked += (_, e) => { e.Handled = true; action(this, null!); };
        Root.KeyboardAccelerators.Add(shortcut);
    }

    private void LayoutHost()
    {
        if (closed || failed || !Host.IsLoaded || Host.ActualWidth < 1 || Host.ActualHeight < 1) return;
        var scale = Host.XamlRoot.RasterizationScale;
        var origin = Host.TransformToVisual(Root).TransformPoint(new Point());
        int Px(double dip) => (int)Math.Round(dip * scale);
        var next = new Layout
        {
            X = Px(origin.X),
            Y = Px(origin.Y),
            Width = Px(Host.ActualWidth),
            Height = Px(Host.ActualHeight),
            Scale = scale
        };
        if (next.Equals(layout)) return;
        layout = next;
        if (session == 0)
        {
            var native = QuerySwapChainPanel();
            try { session = sn_open(Owner, native, in layout, wake, message); }
            finally { Marshal.Release(native); }
            if (session == 0) { ReportError(); return; }
            refresh.Start();
        }
        Tick(Command.Redraw);
        if (double.IsNaN(left))
            Place((Host.ActualWidth - Block.Width) / 2, (Host.ActualHeight - Block.Height) / 2);
        else Place(left, top);
    }

    // Match the physical pixel grid of the HWND and pin the edges on resize.
    private static (int L, int T, int R, int B) BlockBounds(Layout area, double x, double y, double width, double height)
    {
        int w = (int)Math.Round(width * area.Scale), h = (int)Math.Round(height * area.Scale);
        int l = Math.Clamp((int)Math.Round(x * area.Scale), 0, Math.Max(0, area.Width - w));
        int t = Math.Clamp((int)Math.Round(y * area.Scale), 0, Math.Max(0, area.Height - h));
        return (l, t, l + w, t + h);
    }

    private void Place(double x, double y)
    {
        if (session == 0) return;
        var (l, t, r, b) = BlockBounds(layout, x, y, Block.Width, Block.Height);
        left = l / layout.Scale;
        top = t / layout.Scale;
        Canvas.SetLeft(Block, left);
        Canvas.SetTop(Block, top);
        bool visible = !hidden && r <= layout.Width && b <= layout.Height;
        Block.Visibility = visible ? Visibility.Visible : Visibility.Collapsed;
        if (visible) sn_probe_region(session, l, t, r, b);
        else sn_probe_region(session, 0, 0, 0, 0);
    }

    private void StartDrag(object sender, PointerRoutedEventArgs e)
    {
        var point = e.GetCurrentPoint(Host);
        if (drag != null || !point.IsInContact || !Grip.CapturePointer(e.Pointer)) return;
        drag = e.Pointer.PointerId;
        grab = new Point(point.Position.X - left, point.Position.Y - top);
        e.Handled = true;
    }

    private void MoveDrag(object sender, PointerRoutedEventArgs e)
    {
        if (e.Pointer.PointerId != drag) return;
        var p = e.GetCurrentPoint(Host).Position;
        Place(p.X - grab.X, p.Y - grab.Y);
        e.Handled = true;
    }

    private void CancelDrag()
    {
        drag = null;
        Grip.ReleasePointerCaptures();
    }

    private void StopDrag(object sender, PointerRoutedEventArgs e)
    {
        if (drag != e.Pointer.PointerId) return;
        CancelDrag();
        e.Handled = true;
    }

    private void CountClick(object sender, RoutedEventArgs e) => Counter.Content = $"点按  {++clicks}";
    private void Undo(object sender, RoutedEventArgs e) => Tick(Command.Undo);
    private void Clear(object sender, RoutedEventArgs e) => Tick(Command.Clear);
    private void SwitchTool(object sender, RoutedEventArgs e)
    {
        erasing = !erasing;
        Tool.Content = erasing ? "切到笔" : "切到橡皮";
        Tick(erasing ? Command.StrokeEraser : Command.Pen, 20);
    }
    private void ToggleBlock(object sender, RoutedEventArgs e)
    {
        CancelDrag();
        hidden = !hidden;
        Tick(Command.ResetStats);
        Toggle.Content = hidden ? "显示浮块  F6" : "隐藏浮块  F6";
        Place(left, top);
    }
    private void ToggleStats(object sender, RoutedEventArgs e) =>
        Diagnostics.Visibility = Diagnostics.Visibility == Visibility.Visible ? Visibility.Collapsed : Visibility.Visible;

    private void WakeUp()
    {
        if (Interlocked.Exchange(ref pending, 1) != 0) return;
        try
        {
            if (queue.TryEnqueue(() => { Interlocked.Exchange(ref pending, 0); Tick(); })) return;
        }
        catch (COMException) { }
        Interlocked.Exchange(ref pending, 0);
    }

    private string Message => MemoryMarshal.Cast<ushort, char>(message.AsSpan(0, Array.IndexOf(message, (ushort)0))).ToString();
    private void ReportError()
    {
        failed = true;
        Warning.Text = Message;
        Warning.Visibility = Visibility.Visible;
    }
    private void Tick(Command cmd = Command.Frame, double value = 0)
    {
        if (session == 0 || closed || failed) return;
        message[0] = 0;
        var flags = sn_tick(session, cmd, in layout, 0, 0, value, out _, message);
        if (flags < 0) { ReportError(); return; }
        retry = (flags & (int)FrameFlags.Retry) != 0;
        if (message[0] != 0 && Warning.Visibility != Visibility.Visible)
        {
            Warning.Text = Message;
            Warning.Visibility = Visibility.Visible;
        }
    }

    private Reading Read()
    {
        sn_probe_read(session, left, top, Block.Width, Block.Height, out var data);
        return data;
    }
    private void Refresh()
    {
        if (session == 0 || closed || failed) return;
        if (retry) Tick();
        var r = Read();
        string counts = $"画布 {r.Strokes} 笔    ·    末笔 {r.Points} 点";
        string area = Block.Visibility == Visibility.Visible ? "当前浮块下" : "对照区内";
        counts += $"    ·    {area} {r.Inside} 点，其中有压感 {r.WithPressure} 点";
        if (ReadingLabel.Text != counts) ReadingLabel.Text = counts;
        if (Diagnostics.Visibility == Visibility.Visible)
        {
            sn_stats(session, message);
            Stats.Text = Message;
        }
    }

    private nint QuerySwapChainPanel()
    {
        var guid = new Guid("63aad0b8-7c24-40ff-85a8-640d944cc325");
        var panel = ((IWinRTObject)Panel).NativeObject.ThisPtr;
        Marshal.ThrowExceptionForHR(Marshal.QueryInterface(panel, in guid, out nint native));
        return native;
    }

    [UnmanagedFunctionPointer(CallingConvention.StdCall)]
    private delegate int SetSwapChain(nint panel, nint swapChain);

    private void DetachSwapChain()
    {
        // WinUI holds its own swap chain reference. Release it on the UI
        // thread while the wgpu device and command queue are still alive.
        var native = QuerySwapChainPanel();
        try
        {
            // ISwapChainPanelNative::SetSwapChain follows the three IUnknown slots.
            var method = Marshal.ReadIntPtr(Marshal.ReadIntPtr(native), 3 * IntPtr.Size);
            var detach = Marshal.GetDelegateForFunctionPointer<SetSwapChain>(method);
            Marshal.ThrowExceptionForHR(detach(native, 0));
        }
        finally { Marshal.Release(native); }
    }

}
