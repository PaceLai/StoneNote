using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Windows.Forms;

class MouseBench : Form {
    [StructLayout(LayoutKind.Sequential)]
    struct Device { public ushort page, usage; public uint flags; public IntPtr target; }
    [StructLayout(LayoutKind.Sequential)]
    struct Header { public uint type, length; public IntPtr device, param; }
    [StructLayout(LayoutKind.Sequential)]
    struct Packet {
        public Header header;
        public ushort flags, padding, buttons, data;
        public uint rawButtons;
        public int dx, dy;
        public uint extra;
    }
    [DllImport("user32.dll", SetLastError=true)]
    static extern bool RegisterRawInputDevices(ref Device d, uint n, uint size);
    [DllImport("user32.dll")]
    static extern uint GetRawInputData(IntPtr handle, uint cmd, out Packet p, ref uint size, uint header);
    [DllImport("user32.dll")]
    static extern bool SystemParametersInfo(uint action, uint n, [Out] int[] data, uint flags);
    [DllImport("user32.dll")]
    static extern bool SetProcessDpiAwarenessContext(IntPtr context);

    struct Sample {
        public long tick;
        public int x,y;
        public Sample(long t,int a,int b){ tick=t; x=a; y=b; }
    }
    class Stroke {
        public List<Sample> cursor=new List<Sample>(), raw=new List<Sample>();
        public IntPtr? source;
        public int errors;
        public string phase="test";
        public int speed, accel;
        public double gain, drift, fitted, hz;
        public PointF[][] paths = new PointF[3][];
        public void Analyze() {
            paths[0]=cursor.Select(p=>new PointF(p.x,p.y)).ToArray();
            var start=cursor.First(); var end=cursor.Last();
            double x=0,y=0,dist=0;
            var lengths=new double[raw.Count+1];
            var b=paths[1]=new PointF[raw.Count+1];
            b[0]=paths[0][0];
            for(int i=0;i<raw.Count;i++){
                var r=raw[i]; x+=r.x; y+=r.y;
                dist+=Math.Sqrt((double)r.x*r.x+(double)r.y*r.y);
                lengths[i+1]=dist;
                b[i+1]=new PointF((float)(start.x+gain*x),(float)(start.y+gain*y));
            }
            var ex=end.x-b.Last().X; var ey=end.y-b.Last().Y;
            drift=Math.Sqrt(ex*ex+ey*ey);
            fitted=x*x+y*y>=10000 ? ((end.x-start.x)*x+(end.y-start.y)*y)/(x*x+y*y) : double.NaN;
            var c=paths[2]=new PointF[b.Length];
            for(int i=0;i<b.Length;i++){
                double t=dist>0 ? lengths[i]/dist : 0;
                c[i]=new PointF((float)(b[i].X+t*ex),(float)(b[i].Y+t*ey));
            }
            hz=0;
            if(raw.Count>1 && raw.Last().tick>raw.First().tick)
                hz=(raw.Count-1)*(double)Stopwatch.Frequency/(raw.Last().tick-raw.First().tick);
        }
        public void Save(string file){
            using(var w=new StreamWriter(new FileStream(file,FileMode.CreateNew))){
                w.WriteLine("stream,elapsed_us,x_or_dx,y_or_dy,mapped_x,mapped_y,corrected_x,corrected_y,speed,acceleration,gain,errors,phase");
                for(int k=0;k<2;k++){
                    var points=k==0?cursor:raw;
                    for(int i=0;i<points.Count;i++){
                        var p=points[i]; int j=k==0?i:i+1;
                        var b=paths[k][j]; var c=k==0?b:paths[2][j];
                        w.WriteLine("{0},{1:F3},{2},{3},{4:R},{5:R},{6:R},{7:R},{8},{9},{10},{11},{12}",
                            k==0?"cursor":"raw",(p.tick-cursor[0].tick)*1e6/Stopwatch.Frequency,
                            p.x,p.y,b.X,b.Y,c.X,c.Y,speed,accel,gain,errors,phase);
                    }
                }
            }
        }
    }
    const double ReplayGain=1.3125; // Local empirical estimate, not a Windows default.
    double calibrated;
    int lastSpeed;
    void Finish(Stroke stroke){
        if(lastSpeed!=stroke.speed || stroke.accel!=0) calibrated=0;
        lastSpeed=stroke.speed;
        stroke.gain=stroke.speed==8 ? ReplayGain : calibrated;
        stroke.Analyze();
        if(stroke.accel!=0 || stroke.errors!=0 || stroke.raw.Count==0){
            stroke.phase="invalid";
            return;
        }
        if(stroke.gain>0)return;
        var start=stroke.cursor.First();var end=stroke.cursor.Last();
        var dx=end.x-start.x;var dy=end.y-start.y;
        if(Math.Abs(dx)<500 || Math.Abs(dy)>100 || !(stroke.fitted>0)){
            stroke.phase="retry";
            return;
        }
        stroke.phase="calibration";
        calibrated=stroke.gain=stroke.fitted;
        stroke.Analyze();
    }
    Stroke s;
    bool active;
    string status="等待第一笔";
    int zoom=6;
    readonly int packetSize=Marshal.SizeOf(typeof(Packet));
    readonly uint headerSize=(uint)Marshal.SizeOf(typeof(Header));
    readonly Font label=new Font("Microsoft YaHei UI",14,GraphicsUnit.Pixel);
    readonly Font title=new Font("Microsoft YaHei UI",19,FontStyle.Bold,GraphicsUnit.Pixel);
    Rectangle Area {get{return new Rectangle(24,82,ClientSize.Width-48,(ClientSize.Height-168)/3);}}
    MouseBench(){
        Text="StoneNote   /   Mouse Bench";
        DoubleBuffered=true; BackColor=Color.FromArgb(242,245,249);
        MinimumSize=new Size(820,570); ClientSize=new Size(1120,780);
        StartPosition=FormStartPosition.CenterScreen;
        var d=new Device{page=1,usage=2,target=Handle};
        if(!RegisterRawInputDevices(ref d,1,(uint)Marshal.SizeOf(typeof(Device))))
            throw new System.ComponentModel.Win32Exception();
    }
    protected override void WndProc(ref Message m){
        if(m.Msg==0xff && active){
            long tick=Stopwatch.GetTimestamp();
            uint size=(uint)packetSize; Packet p;
            if(GetRawInputData(m.LParam,0x10000003,out p,ref size,headerSize)!=packetSize ||
                p.header.type!=0 || (p.flags&1)!=0) s.errors++;
            else if(p.dx!=0 || p.dy!=0){
                if(!s.source.HasValue) s.source=p.header.device;
                if(s.source.Value!=p.header.device) s.errors++;
                else s.raw.Add(new Sample(tick,p.dx,p.dy));
            }
        }
        base.WndProc(ref m);
    }
    protected override void OnMouseDown(MouseEventArgs e){
        if(active || e.Button!=MouseButtons.Left || !Area.Contains(e.Location))return;
        long tick=Stopwatch.GetTimestamp();
        var speed=new int[1]; var mouse=new int[3];
        if(!SystemParametersInfo(0x70,0,speed,0)||!SystemParametersInfo(3,0,mouse,0)){
            status="无法读取鼠标设置";Invalidate();return;
        }
        s=new Stroke{speed=speed[0],accel=mouse[2]};
        s.cursor.Add(new Sample(tick,e.X,e.Y)); active=true; Capture=true;
        status="采集中";Invalidate();
    }
    long painted;
    protected override void OnMouseMove(MouseEventArgs e){
        if(!active)return;
        long t=Stopwatch.GetTimestamp();
        s.cursor.Add(new Sample(t,e.X,e.Y));
        if(t-painted>Stopwatch.Frequency/40){painted=t; Invalidate(Area);}
    }
    protected override void OnMouseCaptureChanged(EventArgs e){
        // WinForms can release capture during WM_LBUTTONUP. Let OnMouseUp finish first.
        if(active && !Capture){
            var interrupted=s;
            BeginInvoke((Action)delegate{
                if(active && s==interrupted && !Capture){
                    active=false;s=null;status="鼠标捕获中断，已取消";Invalidate();
                }
            });
        }
        base.OnMouseCaptureChanged(e);
    }
    protected override void OnDeactivate(EventArgs e){
        if(active){active=false;s=null;status="失去焦点，已取消";Capture=false;Invalidate();}
        base.OnDeactivate(e);
    }
    protected override void OnMouseUp(MouseEventArgs e){
        if(!active || e.Button!=MouseButtons.Left)return;
        s.cursor.Add(new Sample(Stopwatch.GetTimestamp(),e.X,e.Y));
        active=false; Capture=false; Finish(s);
        try{
            string dir=Path.Combine(AppDomain.CurrentDomain.BaseDirectory,"records");
            Directory.CreateDirectory(dir);
            string name=DateTime.Now.ToString("yyyyMMdd-HHmmss-fffffff")+".csv";
            s.Save(Path.Combine(dir,name));
            status="已保存 records/"+name;
        }catch(Exception ex){status="写入失败 "+ex.Message;}
        Invalidate();
    }
    protected override void OnMouseWheel(MouseEventArgs e){
        if(!active){zoom=Math.Max(1,Math.Min(24,zoom+Math.Sign(e.Delta)));Invalidate();}
    }
    static void TraceLine(Graphics g,PointF[] pts,Color color,int scale){
        if(pts.Length<2)return;
        using(var pen=new Pen(color,4*scale)){
            pen.LineJoin=LineJoin.Round;pen.StartCap=pen.EndCap=LineCap.Round;
            g.DrawLines(pen,pts);
        }
    }
    protected override void OnResize(EventArgs e){
        base.OnResize(e);Invalidate();
    }
    protected override void OnPaint(PaintEventArgs e){
        var g=e.Graphics;g.SmoothingMode=SmoothingMode.AntiAlias;
        var area=Area;
        var ink=Color.FromArgb(29,44,68);
        g.DrawString("鼠标轨迹实验     /     同一笔，三种坐标",title,Brushes.MidnightBlue,24,12);
        g.DrawString("速度 1/20 时，首笔在白框内水平拖动至少 500 px 校准。之后画浅斜线，滚轮调整倍率。",label,Brushes.SlateGray,24,48);
        g.FillRectangle(Brushes.White,area);
        g.SetClip(area);
        if(s!=null) TraceLine(g,active?s.cursor.Select(p=>new PointF(p.x,p.y)).ToArray():s.paths[0],ink,1);
        g.ResetClip();
        int h=(ClientSize.Height-area.Bottom-92)/3;
        string[] names={"A   系统光标","B   原始位移","C   离线校正"};
        Color[] colors={ink,Color.FromArgb(22,106,193),Color.FromArgb(0,133,112)};
        for(int k=0;k<3;k++){
            int top=area.Bottom+12+k*(h+6);
            var rect=new Rectangle(158,top,ClientSize.Width-182,h);
            g.FillRectangle(Brushes.White,rect);
            g.DrawString(names[k],label,Brushes.DarkSlateGray,24,top+h/2-12);
            if(active || s==null || (k>0 && (s.raw.Count==0 || s.gain==0)))continue;
            var a=s.paths[0];
            var mid=new PointF((a[0].X+a.Last().X)/2,(a[0].Y+a.Last().Y)/2);
            var center=a.OrderBy(p=>Math.Pow(p.X-mid.X,2)+Math.Pow(p.Y-mid.Y,2)).First();
            g.SetClip(rect);
            TraceLine(g,s.paths[k].Select(p=>new PointF(rect.Left+rect.Width/2+(p.X-center.X)*zoom,
                top+h/2+(p.Y-center.Y)*zoom)).ToArray(),colors[k],zoom);
            g.ResetClip();
        }
        int y=ClientSize.Height-58;
        if(s!=null && !active){
            string msg=String.Format("放大 {0}×    A {1} 点    B {2} 包   {3:F0} 包/秒    B 终点偏差 {4:F2} px    估算 {5:F4} px/count    异常 {6}",
                zoom,s.cursor.Count,s.raw.Count,s.hz,s.drift,s.fitted,s.errors);
            if(s.phase=="retry")msg="请重新校准，横向至少 500 px，上下偏移不超过 100 px。";
            if(s.phase=="calibration")msg="已校准，后续各笔固定使用 "+s.gain.ToString("F6")+" px/count。现在可以画测试线。";
            if(s.raw.Count==0)msg="没有相对移动数据，请用实体鼠标在白框内拖动。";
            g.DrawString(msg,label,Brushes.MidnightBlue,24,y);
        }
        bool warn=s!=null && (s.accel!=0 || s.errors>0);
        g.DrawString((warn?"设置不匹配或数据异常，请勿用于比较    ": (s==null || s.gain==0 ? "" : "速度 "+s.speed+"/20    B "+s.gain.ToString("F6")+" px/count    "))+status,label,
            warn?Brushes.Firebrick:Brushes.SlateGray,24,y+26);
    }
    void Check(string file){
        if(!IsHandleCreated || packetSize!=48 || headerSize!=24 || Marshal.OffsetOf(typeof(Packet),"dx").ToInt32()!=36)
            throw new Exception("RAWINPUT layout");
        s=new Stroke{gain=.75,speed=8};
        s.cursor.Add(new Sample(0,100,100));
        s.cursor.Add(new Sample(1000,400,175));
        for(int i=1;i<=400;i++)s.raw.Add(new Sample(i,1,i%4==0?1:0));
        s.Analyze();
        if(s.drift!=0 || s.fitted!=.75 || s.paths[1][1].X!=100.75)throw new Exception("scale");
        s.cursor[1]=new Sample(1000,403,179);s.Analyze();
        if(s.drift!=5 || s.paths[2].Last()!=new PointF(403,179) || s.paths[2][0]!=new PointF(100,100))
            throw new Exception("correction");
        s.Save(file);
        if(File.ReadAllLines(file).Length!=403)throw new Exception("export");
        using(var bmp=new Bitmap(ClientSize.Width,ClientSize.Height))
        using(var g=Graphics.FromImage(bmp))OnPaint(new PaintEventArgs(g,ClientRectangle));
        s.gain=ReplayGain;s.Analyze();
        if(s.paths[1].Last()!=new PointF(625,231.25f))throw new Exception("replay gain");
        var trial=new Stroke{speed=1};
        trial.cursor.Add(new Sample(0,100,100));
        trial.cursor.Add(new Sample(1,120,100));
        trial.raw.Add(new Sample(1,12000,0));
        Finish(trial);
        if(trial.phase!="retry" || calibrated!=0)throw new Exception("reject short");
        trial.cursor[1]=new Sample(1,700,100);Finish(trial);
        if(trial.phase!="calibration" || calibrated!=.05)throw new Exception("calibration");
        var test=new Stroke{speed=1,cursor=trial.cursor,raw=trial.raw};
        test.cursor[1]=new Sample(1,703,100);Finish(test);
        if(test.gain!=.05 || test.drift!=3 || test.phase!="test")throw new Exception("locked gain");
        s.raw.Clear();s.Analyze();
        if(s.hz!=0 || !double.IsNaN(s.fitted))throw new Exception("empty");
    }
    [STAThread] static int Main(string[] args){
        CultureInfo.CurrentCulture=CultureInfo.InvariantCulture;
        SetProcessDpiAwarenessContext(new IntPtr(-4));
        Application.EnableVisualStyles();
        try{
            using(var app=new MouseBench()){
                if(args.Length==2 && args[0]=="--check")app.Check(args[1]);
                else Application.Run(app);
            }
            return 0;
        }catch(Exception err){
            if(args.Length==2 && args[0]=="--check")File.WriteAllText(args[1]+".error",err.ToString());
            else MessageBox.Show(err.Message);
            return 1;
        }
    }
}
