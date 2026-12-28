using System;
using System.Runtime.InteropServices;

namespace StoneNote;

internal static class Native
{
    [StructLayout(LayoutKind.Sequential)]
    internal struct Layout
    {
        internal int X, Y, Width, Height;
        internal double Scale;
    }
    [StructLayout(LayoutKind.Sequential)]
    internal struct InkSettings
    {
        internal int Brush, Pressure, Geometry, Antialias;
        internal double Minimum, Maximum, Fixed, Gamma;
    }
    internal enum Command
    {
        Frame, ZoomOut, ZoomIn, Reset, Clear, Cancel, Redraw, Wheel, Undo, Redo, ResetStats,
        Pen, StrokeEraser, AreaEraser, PenColor = 14
    }
    [Flags]
    internal enum FrameFlags { Retry = 1, CanUndo = 2, CanRedo = 4 }
    [UnmanagedFunctionPointer(CallingConvention.Winapi)]
    internal delegate void Wake();

    private const string Library = "stonenote_ffi";
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nint sn_open(nint parent, nint panel, in Layout layout, Wake wake, [Out] ushort[] message);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int sn_tick(nint session, Command command, in Layout layout, double x, double y, double steps, out double zoom, [Out] ushort[] message);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int sn_configure(nint session, in InkSettings settings, [Out] ushort[] message);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void sn_stats(nint session, [Out] ushort[] message);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void sn_close(nint session);
}
