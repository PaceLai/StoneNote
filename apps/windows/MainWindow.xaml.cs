using System;
using System.Runtime.InteropServices;
using System.Threading;
using DispatcherQueue = Microsoft.UI.Dispatching.DispatcherQueue;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Input;
using Windows.Foundation;
using Windows.System;
using WinRT;
using static StoneNote.Native;

namespace StoneNote;

public sealed partial class MainWindow : Window
{
    private static readonly Wake Signal = OnInput;
    private static volatile MainWindow? active;
    private readonly DispatcherQueue queue;
    private readonly DispatcherTimer statsTimer = new() { Interval = TimeSpan.FromMilliseconds(100) };
    private readonly DispatcherTimer confirmTimer = new() { Interval = TimeSpan.FromSeconds(3) };
    private readonly DispatcherTimer retry = new() { Interval = TimeSpan.FromMilliseconds(100) };
    private readonly ushort[] text = new ushort[2048];
    private nint session;
    private int queued;
    private bool closed, failed, busy, paged;
    private Layout layout;
    private double lastZoom;

    public MainWindow()
    {
        InitializeComponent();
        queue = DispatcherQueue;
        SetupInkPanel();
        SetupTools();
        SetupPalette();
        SetupFiles();
        SetupToolbars();
        SetupPressureFilter();
        AppWindow.Resize(new Windows.Graphics.SizeInt32(1140, 780));
        Host.SizeChanged += (_, _) => UpdateLayout();
        Host.PointerWheelChanged += (_, args) =>
        {
            // Only for wheel messages routed to XAML. The input HWND consumes
            // the messages it receives directly, without forwarding them here.
            var point = args.GetCurrentPoint(Host);
            if (dialogOpen || point.Properties.IsHorizontalMouseWheel) return;
            Tick(Command.Wheel, point.Position.X, point.Position.Y, point.Properties.MouseWheelDelta / 120.0);
            args.Handled = true;
        };
        Root.SizeChanged += (_, _) =>
        {
            PaperPanel.Width = Math.Clamp(Root.ActualWidth * 0.48, 312, 354);
            FitTopStrip();
        };
        Host.Loaded += (_, _) =>
        {
            Root.Focus(FocusState.Programmatic);
            Root.XamlRoot.Changed += (_, _) => UpdateLayout();
            UpdateLayout();
        };
        statsTimer.Tick += (_, _) => RefreshStats();
        retry.Tick += (_, _) => { retry.Stop(); Tick(); };
        confirmTimer.Tick += (_, _) => Disarm();
        Activated += (_, e) =>
        {
            if (session != 0)
                Tick(e.WindowActivationState == WindowActivationState.Deactivated ? Command.Cancel : Command.Redraw);
        };
        Closed += (_, _) =>
        {
            closed = true;
            recoveryTimer?.Stop();
            lease?.Dispose();
            foreach (var held in recoveryLeases.Values) held.Dispose();
            active = null;
            statsTimer.Stop();
            retry.Stop();
            settingsTimer.Stop();
            FlushPressureFilter();
            confirmTimer.Stop();
            if (session != 0)
            {
                try { DetachSwapChain(); }
                finally { sn_close(session); }
            }
            session = 0;
        };
        Shortcut(VirtualKey.F7, SwitchCanvas);
        Shortcut(VirtualKey.F12, () => ToggleStats(this, null!));
        Shortcut(VirtualKey.F11, ToggleFullScreen);
        Shortcut(VirtualKey.Z, Undo, true);
        Shortcut(VirtualKey.Y, Redo, true);
        Shortcut(VirtualKey.Z, Redo, true, true);
        Shortcut(VirtualKey.Number0, () => Tick(Command.Reset), true);
        Shortcut(VirtualKey.NumberPad0, () => Tick(Command.Reset), true);
        foreach (var key in new[]{VirtualKey.Add, (VirtualKey)187})
            Shortcut(key, () => Tick(Command.ZoomIn), true);
        foreach (var key in new[]{VirtualKey.Subtract, (VirtualKey)189})
            Shortcut(key, () => Tick(Command.ZoomOut), true);
    }

    private void Shortcut(VirtualKey key, Action action, bool ctrl = false, bool shift = false)
    {
        var modifiers = ctrl ? VirtualKeyModifiers.Control : VirtualKeyModifiers.None;
        if (shift) modifiers |= VirtualKeyModifiers.Shift;
        var shortcut = new KeyboardAccelerator { Key = key, Modifiers = modifiers };
        shortcut.Invoked += (_, args) =>
        {
            if (dialogOpen) return;
            if (PaperPanel.Visibility == Visibility.Visible) {
                if (key == VirtualKey.Escape) { FinishPaper(3); args.Handled = true; }
                return;
            }
            // Preserve text editing in the picker and page fields. Function
            // keys remain available even while the page number has focus.
            if (key != VirtualKey.S && key != VirtualKey.O && (key is VirtualKey.B or VirtualKey.E or VirtualKey.V or VirtualKey.Delete || ctrl) &&
                (ColorEditor.Visibility == Visibility.Visible || paged) &&
                FocusManager.GetFocusedElement(Root.XamlRoot) is Microsoft.UI.Xaml.Controls.TextBox) return;
            args.Handled = true;
            action();
        };
        Root.KeyboardAccelerators.Add(shortcut);
    }

    private static void OnInput()
    {
        // Called by native input and media workers. Never access XAML or wait here.
        var w = active;
        if (w == null || Interlocked.Exchange(ref w.queued, 1) != 0) return;
        try
        {
            if (w.queue.TryEnqueue(() => { Interlocked.Exchange(ref w.queued, 0); w.Tick(); })) return;
        }
        catch (COMException) { }
        Interlocked.Exchange(ref w.queued, 0);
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

    private void UpdateLayout()
    {
        if (closed || failed || !Host.IsLoaded || Host.XamlRoot == null || Host.ActualWidth < 1 || Host.ActualHeight < 1) return;
        var scale = Host.XamlRoot.RasterizationScale;
        Point p = Host.TransformToVisual(Root).TransformPoint(new Point(0, 0));
        int Px(double v) => (int)Math.Round(v * scale);
        var next = new Layout { X = Px(p.X), Y = Px(p.Y), Width = Px(Host.ActualWidth), Height = Px(Host.ActualHeight), Scale = scale };
        if (next.Equals(layout) && session != 0) return;
        layout = next;
        if (session == 0)
        {
            try
            {
                var native = QuerySwapChainPanel();
                try
                {
                    active = this;
                    session = sn_open(WinRT.Interop.WindowNative.GetWindowHandle(this), native, in layout, Signal, text);
                }
                finally { Marshal.Release(native); }
                if (session == 0) { Fail(Message()); return; }
                ApplyPressureFilter();
                InitPaper();
                queue.TryEnqueue(StartRecovery);
            }
            catch (Exception ex) { Fail(ex.Message); return; }
        }
        UpdateFreeRegion();
        Tick(Command.Redraw);
    }

    private string Message() => MemoryMarshal.Cast<ushort, char>(text.AsSpan(0, Array.IndexOf(text, (ushort)0))).ToString();
    private void Fail(string error)
    {
        failed = true;
        Warning.Text = "画布启动或渲染失败  ·  " + error;
        Notice.Visibility = Visibility.Visible;
    }
    private void Tick(Command command = Command.Frame, double x = 0, double y = 0, double steps = 0)
    {
        if (closed || failed || busy || session == 0) return;
        busy = true;
        try
        {
            text[0] = 0;
            if (settingsChanged && !ApplyInkSettings()) return;
            int result = sn_tick(session, command, in layout, x, y, steps, out double zoom, text);
            if (result < 0) { Fail(Message()); return; }
            var flags = (FrameFlags)result;
            UpdateObjectTools(flags);
            UpdateEditBar();
            if (sn_context(session, out double cx, out double cy) != 0 && !dialogOpen && PaperPanel.Visibility != Visibility.Visible)
                queue.TryEnqueue(() => PasteMenu(cx, cy));
            if ((flags & FrameFlags.Retry) != 0 && !retry.IsEnabled) retry.Start();
            bool isPaged = (flags & FrameFlags.Paged) != 0;
            if (isPaged != paged)
            {
                paged = isPaged;
                RefreshToolbarState();
                PageBar.Visibility = paged ? Visibility.Visible : Visibility.Collapsed;
                PageOptions.Visibility = Visibility.Collapsed;
                RestoreAppearance();
                Disarm();
            }
            UpdateFileTitle((flags & FrameFlags.Modified) != 0);
            if (paged && (flags & FrameFlags.PageViewChanged) != 0) RefreshPageInfo();
            var enabled = flags & (FrameFlags.CanUndo | FrameFlags.CanRedo | FrameFlags.Selected);
            if (toolbarFlags != enabled || zoom != lastZoom)
            {
                toolbarFlags = enabled;
                lastZoom = zoom;
                RefreshToolbarState();
            }
            if (text[0] != 0 && Notice.Visibility != Visibility.Visible)
            {
                Warning.Text = "笔输入异常  ·  " + Message();
                Notice.Visibility = Visibility.Visible;
            }
            if (command == Command.ResetStats) Notice.Visibility = Visibility.Collapsed;
        }
        finally { busy = false; }
    }

    private void RefreshStats()
    {
        if (session == 0 || closed || failed) return;
        sn_stats(session, text);
        Stats.Text = Message();
    }
    private void ToggleStats(object sender, RoutedEventArgs args)
    {
        if (Diagnostics.Visibility == Visibility.Visible)
        {
            statsTimer.Stop();
            Diagnostics.Visibility = Visibility.Collapsed;
        }
        else
        {
            InkPanel.Visibility = Visibility.Collapsed;
            CloseToolPopup();
            Diagnostics.Visibility = Visibility.Visible;
            RefreshStats();
            statsTimer.Start();
        }
    }
    private void SwitchCanvas() { Disarm(); Tick(Command.SwitchCanvas); }
    private void ZoomOut(object sender, RoutedEventArgs args) => Tick(Command.ZoomOut);
    private void ZoomIn(object sender, RoutedEventArgs args) => Tick(Command.ZoomIn);
    private void ResetZoom(object sender, RoutedEventArgs args) => Tick(Command.Reset);
    private void Undo() { Disarm(); Tick(Command.Undo); }
    private void Redo() { Disarm(); Tick(Command.Redo); }
    private void ResetStatsClick(object sender, RoutedEventArgs args)
    {
        Tick(Command.ResetStats);
        RefreshStats();
    }
    private void Disarm() { confirmTimer.Stop(); DeletePageButton.Content = "删除本页"; deleteArmed = false; }
    private void ConfirmClear() => RunFileCommand(async () =>
    {
        var answer = await ShowFileDialog(paged ? "清空本页？" : "清空画布？",
            "移除笔迹和自由对象，保留纸张和背景。此操作可以撤销。", "清空", defaultClose: true);
        if (answer == Microsoft.UI.Xaml.Controls.ContentDialogResult.Primary) Tick(Command.Clear);
    });
}
