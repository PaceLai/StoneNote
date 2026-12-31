using Microsoft.UI.Xaml;
using System;
using System.IO;

namespace StoneNote;

public partial class App : Application
{
    internal static string UserFolder => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "StoneNote");
    private Window? window;
    public App()
    {
        InitializeComponent();
        UnhandledException += (_, args) =>
        {
            try { File.WriteAllText(Path.Combine(Path.GetTempPath(), "StoneNote-error.log"), args.Exception.ToString()); }
            catch (IOException) { }
        };
    }
    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        window = new MainWindow();
        window.Activate();
    }
}
