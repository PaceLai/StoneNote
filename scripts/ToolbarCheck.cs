using System;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using System.Runtime.InteropServices;
using static StoneNote.Native;
namespace StoneNote;

// Only copied into an isolated WinUI build by check-toolbar.ps1.
public partial class App : Application
{
    internal static string UserFolder { get; } = Path.Combine(AppContext.BaseDirectory, "test-" + Guid.NewGuid().ToString("N"));
    private MainWindow? window;
    public App() { InitializeComponent(); }
    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        window = new MainWindow();
        window.AppWindow.Move(new Windows.Graphics.PointInt32(-4500, 300));
        window.Activate();
        window.CheckWindow();
    }
}

public sealed partial class MainWindow
{
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern nint FindWindowEx(nint h, nint start, string? cl, string? title);
    [DllImport("gdi32.dll")] static extern nint CreateRectRgn(int x,int y,int r,int b);
    [DllImport("user32.dll")] static extern int GetWindowRgn(nint hwnd, nint rgn);
    [DllImport("gdi32.dll")] static extern bool PtInRegion(nint rgn,int x,int y);
    [DllImport("gdi32.dll")] static extern bool DeleteObject(nint rgn);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(nint hwnd);
    [DllImport("user32.dll")] private static extern bool PostMessageW(nint h, uint msg, nint w, nint l);
    static void Log(string msg)=>File.AppendAllText("check.txt",msg+Environment.NewLine);
    public async void CheckWindow()
    {
        try
        {
            if (Path.GetDirectoryName(toolbarFile) != App.UserFolder || recoveryRoot != Path.Combine(App.UserFolder, "Recovery")
                || Path.GetDirectoryName(paperFile) != App.UserFolder || !App.UserFolder.StartsWith(AppContext.BaseDirectory))
                throw new Exception("Check paths must be isolated.");
            if (prefs.ColorCount != 6 || prefs.ShowStatus) throw new Exception("Expected fresh toolbar defaults.");
            for(int i=0;i<100 && (session==0||fileBusy||layout.Width==0);i++) await Task.Delay(100);
            if (failed || session == 0) throw new Exception("Initialization failed " + Warning.Text);
            AppWindow.Resize(new Windows.Graphics.SizeInt32((int)(1140*layout.Scale),(int)(780*layout.Scale)));
            await Task.Delay(500);
            void Check(bool ok,string name){ if(!ok)throw new Exception(name); Log(name+" OK"); }
            async Task WaitFor(Func<bool> ready, string name)
            {
                for (int i=0; i<100 && !ready(); i++) await Task.Delay(30);
                Check(ready(), name);
            }
            Button Find(string key)=>toolButtons.First(t=>t.Key==key).Button;
            void Invoke(string key)=>commands[key].Invoke(Find(key));
            Check(session!=0&&!failed,"render "+Warning.Text);
            Check(!FilterPressure.IsOn && DeadZone.Value == 15 && RemapPressure.IsChecked == true,
                "pressure filter defaults");
            FilterPressure.IsOn = true;
            DeadZone.Value = 17.3;
            FlushPressureFilter();
            var filterPrefs = System.Text.Json.JsonSerializer.Deserialize<ToolbarPreferences>(File.ReadAllText(toolbarFile))!;
            Check(!failed && FilterControls.Visibility == Visibility.Visible && filterPrefs.FilterPressure
                && filterPrefs.DeadZonePermille == 173 && filterPrefs.RemapPressure, "pressure filter preferences");
            ResetInkSettings(this, null!);
            Check(!FilterPressure.IsOn && DeadZone.Value == 15 && !failed, "pressure filter reset");
            Log($"Top={TopStrip.ActualWidth} Host={Host.ActualWidth}x{Host.ActualHeight} Free={FreeStrip.ActualWidth}x{FreeStrip.ActualHeight}, position={FreePosition.X},{FreePosition.Y} overlay={string.Join(",",overlayBounds)}");
            var ink=FindWindowEx(WinRT.Interop.WindowNative.GetWindowHandle(this),0,null,"StoneNote Ink");
            Check(ink!=0,"ink hwnd");
            int Px(int v)=>(int)Math.Round(v*layout.Scale);
            bool Inside(int x,int y)
            {
                var rgn=CreateRectRgn(0,0,0,0);
                try { return GetWindowRgn(ink,rgn)>0 && PtInRegion(rgn,x,y); }finally{DeleteObject(rgn);}
            }
            SetOverlay(0, 10,10,100,30);
            await Task.Delay(125);
            Check(!Inside(Px(30),Px(25))&&Inside(Px(180),Px(100))&&!Inside(overlayBounds[4]+8,overlayBounds[5]+9),"two holes and gap");
            sn_suspend_input(session,1);
            SetOverlay(0,130,20,50,100);
            await Task.Delay(120);
            Check(!IsWindowVisible(ink),"modal");
            sn_suspend_input(session,0);
            await Task.Delay(125);
            Check(Inside(Px(30),Px(25))&&!Inside(Px(150),Px(42))&&!Inside(overlayBounds[4]+8,overlayBounds[5]+9),"latest after resume");
            SetOverlay(0,0,0,0,0);
            foreach(var dock in new[]{"Right","Left","Right","Top","Bottom","Right","Float"})
            {
                prefs.X=1; prefs.Y=1;
                prefs.Dock=dock;BuildToolbars();
                await Task.Delay(220);
                var pt=Host.TransformToVisual(Root).TransformPoint(default);
                Log($"{dock} {Host.ActualWidth}x{Host.ActualHeight} host={pt} layout={layout.X}/{layout.Y} toolbar={FreeStrip.ActualWidth}x{FreeStrip.ActualHeight} position={FreePosition.X},{FreePosition.Y}");
                var strip=FreeStrip.TransformToVisual(Host).TransformPoint(default);
                Check(Host.ActualWidth==CanvasArea.ActualWidth && Host.ActualHeight==CanvasArea.ActualHeight,"full canvas "+dock);
                Check(!Inside(Px((int)strip.X+8),Px((int)strip.Y+8)),"toolbar hit region "+dock);
                if(dock=="Right")
                {
                    Check(Math.Abs(strip.X+FreeStrip.ActualWidth-Host.ActualWidth)<1 && FreeStrip.ActualHeight>100,"right aligned");
                    Check(Inside(Px((int)Host.ActualWidth-8),Px(8)),"exposed right edge accepts ink");
                }
                Check(Math.Abs(pt.X*layout.Scale-layout.X)<1 && Math.Abs(pt.Y*layout.Scale-layout.Y)<1, "origin "+dock);
                Check(FreeStrip.ActualWidth>10 && FreeStrip.ActualHeight>10 && FreePosition.X+FreeStrip.ActualWidth<=CanvasArea.ActualWidth+1 && FreePosition.Y+FreeStrip.ActualHeight<=CanvasArea.ActualHeight+1,"bounds "+dock);
            }
            Invoke("Marker");SetWidthPreset(2);UseSwatch(2);Invoke("Pen");
            Check(!palette.Marker&&Math.Abs(ActiveWidth-12.6)<.01,"pen restored");
            Invoke("Marker");Check(ActiveWidth==24 && palette.Current.Rgb==prefs.MarkerColors[2],"marker restored");
            Invoke("Eraser");SetWidthPreset(2);Check(erasing&&ActiveWidth==40,"eraser");UseSwatch(3);Check(!erasing&&palette.Marker,"quick return");
            foreach(string k in new[]{"Pen","Marker","Eraser","Palette"})
            {
                if(k=="Palette")Invoke(k);else commands[k].Options!(Find(k));
                await WaitFor(() => popup is { IsOpen: true } && ((FrameworkElement)popup.Content).ActualWidth > 0, "flyout " + k);
                CloseToolPopup();
                await WaitFor(() => popup == null, "flyout closed " + k);
            }
            prefs.Folded=true;BuildToolbars();Invoke("Select");Check(selecting&&CurrentMode==2&&foldedTool=="Select","select folded");Invoke("Pen");Check(!selecting&&foldedTool=="Pen","pen folded");
            prefs.Folded=false;prefs.ShowStatus=true;BuildToolbars();
            void Mouse(uint msg,int x,int y)
            {
                if(!PostMessageW(ink,msg,msg==0x202?0:1,Px(x)|(Px(y)<<16))) throw new Exception("post failed");
            }
            // Directed mouse events exercise the queue, not physical pointer capture.
            Mouse(0x201,270,190);
            for(int x=272;x<=408;x+=2)Mouse(0x200,x,190);
            Mouse(0x202,408,190);
            await WaitFor(() => ToolEnabled("Undo"), "ink");
            StartSelection();
            Mouse(0x201,240,160);Mouse(0x200,435,160);Mouse(0x200,435,220);Mouse(0x200,240,220);Mouse(0x202,240,160);
            await WaitFor(() => selecting && (SelectionOptions>>7)==1 && EditBar.Visibility==Visibility.Visible,"lasso");
            int rgb=palette.Current.Rgb;
            UseSwatch(1);
            Check(palette.Current.Rgb==rgb && ToolEnabled("Copy"),"recolor preserves pen");
            Undo();await Task.Delay(80);Check(ToolEnabled("Redo")&&ToolEnabled("Undo"),"undo color only");
            Undo();await Task.Delay(80);Check(!ToolEnabled("Undo"),"undo stroke");SelectTool(false);
            prefs.ColorCount=4;prefs.Widths[0][1]=5.7;SaveToolbar();
            var stored=System.Text.Json.JsonSerializer.Deserialize<ToolbarPreferences>(File.ReadAllText(toolbarFile));
            Check(stored!.ColorCount==4 && stored.Widths[0][1]==5.7,"preferences");
            prefs=new ToolbarPreferences {ShowStatus=true};BuildToolbars();
            Invoke("Switch");await Task.Delay(200);Check(paged,"paged");Invoke("Paper");await Task.Delay(130);
            Check(FreeStrip.Visibility==Visibility.Collapsed,"paper hides toolbars");FinishPaper(3);await Task.Delay(150);
            Check(FreeStrip.Visibility==Visibility.Visible,"restored");Invoke("Switch");
            AppWindow.Resize(new Windows.Graphics.SizeInt32(540,500));await Task.Delay(550);
            Check(visibleTools<prefs.Top.Count&&Overflow.Visibility==Visibility.Visible,"overflow");
            AppWindow.Resize(new Windows.Graphics.SizeInt32(Px(1140),Px(780)));await Task.Delay(380);
            CustomizeToolbar();await Task.Delay(430);Check(dialogOpen,"customize");
            Check(!failed,"render end "+Warning.Text);
            Log("PASS");
        }
        catch(Exception e){Log(e.ToString());}
        finally {Application.Current.Exit();}
    }
}
