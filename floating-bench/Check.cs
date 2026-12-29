using System;
using System.IO;
using System.Linq;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Automation.Provider;
using Microsoft.UI.Xaml.Media;
using Windows.Foundation;
using static StoneNote.Native;

namespace StoneNote;

public sealed partial class MainWindow
{
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern nint FindWindowEx(nint parent, nint after, string cls, string title);
    [DllImport("user32.dll")] private static extern int GetWindowRgn(nint h, nint region);
    [DllImport("gdi32.dll")] private static extern nint CreateRectRgn(int x, int y, int r, int b);
    [DllImport("gdi32.dll")] private static extern bool PtInRegion(nint region, int x, int y);
    [DllImport("gdi32.dll")] private static extern bool DeleteObject(nint handle);
    [DllImport("user32.dll")] private static extern bool PostMessageW(nint h, uint msg, nint w, nint l);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(nint h, nint pid);
    [DllImport("user32.dll")] private static extern bool GetGUIThreadInfo(uint tid, ref ThreadInfo info);
    [StructLayout(LayoutKind.Sequential)]
    private struct ThreadInfo
    {
        public int Size, Flags;
        public nint Active, Focus, Capture, Menu, Move, Caret;
        public int Left, Top, Right, Bottom;
    }

    private static void Log(string text) => File.AppendAllText("check.log", text + "\n");
    private static void Require(bool ok, string message)
    {
        if (!ok) throw new InvalidOperationException(message);
    }

    private async Task Wait(Func<bool> ready, string reason)
    {
        var clock = Stopwatch.StartNew();
        while (!ready())
        {
            Require(!failed && clock.ElapsedMilliseconds < 3000, reason + " " + Warning.Text);
            await Task.Delay(10);
        }
    }

    internal async Task Verify()
    {
        Content = null;
        using var island = new Microsoft.UI.Xaml.Hosting.DesktopWindowXamlSource();
        island.Initialize(AppWindow.Id);
        void Resize(int w, int h) => island.SiteBridge.MoveAndResize(new Windows.Graphics.RectInt32(0, 0, w, h));
        Resize(1440, 960);
        island.Content = Root;
        island.SiteBridge.Show();
        await Wait(() => session != 0 && !double.IsNaN(left), "WinUI initialization");
        nint ink = 0;
        await Wait(() => (ink = FindWindowEx(Owner, 0, "STATIC", "StoneNote Ink")) != 0, "Ink HWND");
        Require(!Visible, "Expected hidden host");
        var region = CreateRectRgn(0, 0, 0, 0);
        try
        {
            bool Inside(int x, int y) => PtInRegion(region, x, y);
            int Px(double v) => (int)Math.Round(v * layout.Scale);
            bool Aligned()
            {
                if (GetWindowRgn(ink, region) == 0) return false;
                var p = Block.TransformToVisual(Host).TransformPoint(new Point());
                int x = Px(p.X), y = Px(p.Y), r = x + Px(Block.ActualWidth), b = y + Px(Block.ActualHeight);
                return x == Px(left) && y == Px(top) && r > x && b > y &&
                    !Inside(x, y) && !Inside(r - 1, b - 1) && !Inside((x + r) / 2, (y + b) / 2)
                    && (x == 0 || Inside(x - 1, y)) && (r == layout.Width || Inside(r, y))
                    && (y == 0 || Inside(x, y - 1)) && (b == layout.Height || Inside(x, b));
            }
            await Wait(Aligned, "Initial region");
            Log($"WinUI/DX12 + input HWND at {layout.Scale:P0} scale, {layout.Width}x{layout.Height} px");
            var center = Counter.TransformToVisual(Root).TransformPoint(new Point(50, 20));
            Require(VisualTreeHelper.FindElementsInHostCoordinates(center, Root).Contains(Counter), "Button not hit by XAML");
            var peer = new ButtonAutomationPeer(Counter);
            ((IInvokeProvider)peer.GetPattern(PatternInterface.Invoke)).Invoke();
            await Wait(() => clicks == 1, "WinUI click");
            Require(Read().Strokes == 0, "Button added ink");
            Log("Native region excludes button, XAML hit test + button invoke passed");
            foreach (double scale in new[] { 1.0, 1.25, 1.5, 1.75, 2.0 })
            {
                var simulated = layout;
                simulated.Scale = scale;
                var (l, t, r, b) = BlockBounds(simulated, 33.375, 40.625, Block.Width, Block.Height);
                Require(Math.Abs(l - 33.375 * scale) <= 0.5 && Math.Abs(t - 40.625 * scale) <= 0.5, "Rounding");
                Require(r - l == 216 * scale && b - t == 56 * scale, "Size");
                sn_probe_region(session, l, t, r, b);
                await Wait(() => GetWindowRgn(ink, region) != 0 && !Inside(l, t) && !Inside(r - 1, b - 1)
                    && Inside(l - 1, t) && Inside(r, t) && Inside(l, t - 1) && Inside(l, b), "Scaled bounds");
            }
            Log("Synthetic DPI to native region edges: 100/125/150/175/200% passed");
            double midX = left, midY = top;
            Place(-300, -10);
            await Wait(Aligned, "Top left");
            Require(Inside(Px(midX + 100), Px(midY + 28)), "Old hole not restored");
            Place(4000, 4000);
            await Wait(Aligned, "Bottom right");
            Resize(980, 740);
            await Wait(() => layout.Width < 1050 && Aligned(), "Shrink");
            Resize(1440, 960);
            await Wait(() => layout.Width > 1200 && Aligned(), "Grow");
            ToggleBlock(this, null!);
            await Wait(() => GetWindowRgn(ink, region) == 0, "Remove region");
            ToggleBlock(this, null!);
            Place(midX, midY);
            await Wait(Aligned, "Restore region");
            Log("Drag endpoints, vacated area, shrink/grow, hide/show passed");

            // Probe request-to-observation delay on a worker. Keep pumping
            // the host queue while the input thread updates its own window.
            var elapsed = new double[200];
            for (int i = -20; i < elapsed.Length; i++)
            {
                int x = Px(midX + 8), y = Px(midY + 20);
                bool outside = (i & 1) == 0;
                var startTime = Stopwatch.GetTimestamp();
                Place(midX + (outside ? 32 : 0), midY);
                double duration = await Task.Run(() =>
                {
                    while (GetWindowRgn(ink, region) == 0 || Inside(x, y) != outside)
                        Require(Stopwatch.GetElapsedTime(startTime).TotalSeconds < 1, "Timed out updating region");
                    return Stopwatch.GetElapsedTime(startTime).TotalMilliseconds;
                });
                if (i >= 0) elapsed[i] = duration;
            }
            Array.Sort(elapsed);
            Log($"200 moves: observed region change ms P50 {elapsed[99]:F4} P95 {elapsed[189]:F4} P99 {elapsed[197]:F4} max {elapsed[199]:F4}");
            for (int i = 0; i < 1000; i++) Place(i % 400, i % 280);
            Place(midX, midY);
            await Wait(Aligned, "Burst final position");
            Require(Read().Strokes == 0, "Moving the block created ink");
            Log("Burst of 1000 moves settled correctly");

            var tid = GetWindowThreadProcessId(ink, 0);
            bool Captured()
            {
                var info = new ThreadInfo { Size = Marshal.SizeOf<ThreadInfo>() };
                return GetGUIThreadInfo(tid, ref info) && info.Capture == ink;
            }
            // Only address the experiment's own hidden window. No system input injection.
            void Mouse(uint msg, int x, int y) =>
                Require(PostMessageW(ink, msg, msg == 0x202 ? 0 : 1, Px(x) | (Px(y) << 16)), "PostMessage");
            int start = (int)left - 36, row = (int)top + 25;
            Mouse(0x201, start, row);
            await Wait(() => Read().Writing != 0, "Start stroke");
            Require(Captured(), "Mouse capture not owned");
            for (int i = 1; i <= 24; i++) Mouse(0x200, start + 12 * i, row);
            await Wait(() => Read().Points == 25, "Mouse stream");
            Require(Captured(), "Lost capture");
            Mouse(0x202, start + 288, row);
            await Wait(() => Read().Writing == 0 && !Captured(), "Release");
            var data = Read();
            Log($"Directed mouse stream: {data.Strokes} stroke, {data.Points} points, {data.Inside} under block");
            Require(data.Strokes == 1 && data.Inside >= 17 && clicks == 1, "Crossing");
            Tick(Command.ZoomIn);
            await Wait(Aligned, "Canvas zoom");
            Tick(Command.Reset);
            Require(Read().Inside == data.Inside, "Counts after zoom roundtrip");
            SwitchTool(this, null!);
            Mouse(0x201, start + 144, row - 80);
            Mouse(0x200, start + 144, row + 80);
            Mouse(0x202, start + 144, row + 80);
            await Wait(() => Read().Strokes == 0 && !Captured(), "Erase");
            Tick(Command.Undo);
            Require(Read().Strokes == 1 && Read().Points == 25, "Undo erase");
            Tick(Command.Undo);
            Require(Read().Strokes == 0, "Undo stroke");
            Log("Crossing erase, one undo per gesture passed");
            Require(Warning.Visibility != Visibility.Visible, Warning.Text);
        }
        finally
        {
            DeleteObject(region);
            Close();
        }
    }
}
