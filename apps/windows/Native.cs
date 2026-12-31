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
    [StructLayout(LayoutKind.Sequential)]
    internal struct PageInfo
    {
        internal int Index, Count;
        internal double WidthMm, HeightMm;
        internal ulong LayoutId;
    }
    internal enum Command
    {
        Frame, ZoomOut, ZoomIn, Reset, Clear, Cancel, Redraw, Wheel, Undo, Redo, ResetStats,
        Pen, StrokeEraser, AreaEraser, PenColor = 14, SwitchCanvas = 15,
        GoToPage = 16, InsertPage, RemovePage, MovePage, ResizePage, FitWidth, FitPage,
        SelectObject = 30, Raise, Lower, Rotate, RemoveObject,
        Pick, Rectangle, Lasso, Replace, AddSelection, Subtract, FilterInk, FilterImage, FilterPdf, Deselect,
        Group, Ungroup, Recolor, SetOpacity, ScaleWidth, SetWidth, ToggleWidth, ToggleSnap
    }
    [Flags]
    internal enum FrameFlags { Retry = 1, CanUndo = 2, CanRedo = 4, Paged = 8, PageViewChanged = 16, Modified = 32,
        Selecting = 64, Selected = 128, IncompleteMedia = 256 }
    [UnmanagedFunctionPointer(CallingConvention.Winapi)]
    internal delegate void Wake();

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int sn_paper(nint session, int op, int scope, [In,Out] double[] fields);
    private const string Library = "stonenote_ffi";
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int sn_context(nint session, out double x, out double y);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nint sn_clip_begin(nint session, int mode, double x, double y, [Out] ushort[] message);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl, CharSet = CharSet.Unicode, ExactSpelling = true)]
    internal static extern int sn_clip_prepare(nint job, string path, nuint length, [Out] ushort[] message);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int sn_clip_commit(nint session, nint job, [Out] ushort[] message);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void sn_clip_release(nint job);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint sn_document_format([Out] ushort[] name, [Out] ushort[] extension, [Out] ushort[] mime);

    internal sealed record DocumentFormat(string Name, string Suffix, string MimeType, uint Version);
    private static readonly Lazy<DocumentFormat> format = new(() =>
    {
        var name = new ushort[2048];
        var extension = new ushort[2048];
        var mime = new ushort[2048];
        uint version = sn_document_format(name, extension, mime);
        return new DocumentFormat(OutputText(name), "." + OutputText(extension), OutputText(mime), version);
    });
    internal static DocumentFormat NoteFormat => format.Value;
    internal static string OutputText(ushort[] buffer) =>
        MemoryMarshal.Cast<ushort, char>(buffer.AsSpan(0, Array.IndexOf(buffer, (ushort)0))).ToString();

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nint sn_open(nint parent, nint panel, in Layout layout, Wake wake, [Out] ushort[] message);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int sn_tick(nint session, Command command, in Layout layout, double x, double y, double steps, out double zoom, [Out] ushort[] message);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void sn_edit_info(nint session, [Out] double[] info);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void sn_overlay_regions(nint session, [In] int[] bounds);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int sn_configure(nint session, in InkSettings settings, [Out] ushort[] message);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int sn_pressure_filter(nint session, int perMille, int remap, [Out] ushort[] message);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void sn_page_info(nint session, out PageInfo info);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void sn_stats(nint session, [Out] ushort[] message);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void sn_suspend_input(nint session, int suspended);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void sn_close(nint session);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void sn_document_info(nint session, int paged, out DocumentInfo info);
    [StructLayout(LayoutKind.Sequential)]
    internal struct DocumentInfo
    {
        internal ulong State;
        internal double Gamma;
        internal int Pressure, Geometry, Modified;
    }
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nint sn_snapshot(nint session, int paged, [Out] ushort[] message);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl, CharSet = CharSet.Unicode, ExactSpelling = true)]
    internal static extern int sn_write(nint snapshot, string path, nuint length, [Out] ushort[] message);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void sn_finish_save(nint session, int paged, nint snapshot, int success);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl, CharSet = CharSet.Unicode, ExactSpelling = true)]
    internal static extern nint sn_read(string path, nuint length, out int paged, [Out] ushort[] message);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int sn_install(nint session, nint incoming, [Out] ushort[] message);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void sn_release_file(nint incoming);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl, CharSet = CharSet.Unicode, ExactSpelling = true)]
    internal static extern nint sn_media_read(string path, nuint length, out uint pages, [Out] ushort[] message);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl, CharSet = CharSet.Unicode, ExactSpelling = true)]
    internal static extern int sn_media_insert(nint session, nint file, ulong layout, int page, int mode,
        string pages, nuint length, [Out] ushort[] message);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void sn_media_release(nint file);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int sn_log_capture(nint session, int paged, out nint job, [Out] ushort[] message);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl, CharSet = CharSet.Unicode, ExactSpelling = true)]
    internal static extern int sn_log_write(nint job, string path, nuint length, [Out] ushort[] message);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl, CharSet = CharSet.Unicode, ExactSpelling = true)]
    internal static extern int sn_log_cleanup(string path, nuint length, int retire, [Out] ushort[] message);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void sn_log_finish(nint session, int paged, nint job);
    [DllImport(Library, CallingConvention = CallingConvention.Cdecl, CharSet = CharSet.Unicode, ExactSpelling = true)]
    internal static extern nint sn_recover(string path, nuint length, int paged, out int torn, [Out] ushort[] message);
}
