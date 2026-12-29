using Microsoft.UI.Xaml;
using System;
using System.IO;
using System.Linq;

namespace StoneNote;

public partial class App : Application
{
    private MainWindow? window;
    private static readonly bool Testing = Environment.GetCommandLineArgs().Contains("--check");

    public App()
    {
        InitializeComponent();
        UnhandledException += (_, e) =>
        {
            if (Testing) File.AppendAllText("check.log", e.Exception.ToString());
        };
    }

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        if (!Testing)
        {
            window = new MainWindow();
            window.Activate();
            return;
        }
        Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread().TryEnqueue(async () =>
        {
            try
            {
                window = new MainWindow();
                await window.Verify();
                File.AppendAllText("check.log", "PASS\n");
            }
            catch (Exception ex)
            {
                File.AppendAllText("check.log", ex.ToString());
                Environment.ExitCode = 1;
            }
            Exit();
        });
    }
}
