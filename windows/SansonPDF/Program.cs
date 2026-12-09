using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.Windows.AppLifecycle;
using System.Runtime.InteropServices;
using Windows.ApplicationModel.Activation;

namespace SansonPDF;

internal static partial class Program
{
    [STAThread]
    private static void Main()
    {
        WinRT.ComWrappersSupport.InitializeComWrappers();
        var current = AppInstance.GetCurrent();
        var primary = AppInstance.FindOrRegisterForKey("SansonPDF.WinUI");
        if (!primary.IsCurrent)
        {
            var activation = current.GetActivatedEventArgs();
            Task.Run(async () => await primary.RedirectActivationToAsync(activation)).GetAwaiter().GetResult();
            return;
        }
        Application.Start(_ =>
        {
            var dispatcher = DispatcherQueue.GetForCurrentThread();
            SynchronizationContext.SetSynchronizationContext(new DispatcherQueueSynchronizationContext(dispatcher));
            var app = new App();
            primary.Activated += (_, args) =>
            {
                string[] paths = args.Data is ILaunchActivatedEventArgs launch ? ReadPaths(launch.Arguments) : [];
                dispatcher.TryEnqueue(() => app.OpenPaths(paths));
            };
        });
    }

    private static string[] ReadPaths(string arguments)
    {
        // Prepend a synthetic program name so Windows parses every supplied path
        // with its standard argument-quoting rules.
        if (string.IsNullOrWhiteSpace(arguments)) return [];
        nint argv = CommandLineToArgvW("sanson " + arguments, out int count);
        if (argv == 0) return [];
        try
        {
            var paths = new List<string>();
            for (int index = 1; index < count; index++)
            {
                string? path = Marshal.PtrToStringUni(Marshal.ReadIntPtr(argv, index * IntPtr.Size));
                if (!string.IsNullOrEmpty(path) &&
                    !(index == 1 && string.Equals(Path.GetFileName(path), "sanson-pdf.exe", StringComparison.OrdinalIgnoreCase)))
                    paths.Add(path);
            }
            return paths.ToArray();
        }
        finally { LocalFree(argv); }
    }

    [DllImport("shell32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
    private static extern nint CommandLineToArgvW(string commandLine, out int count);

    [DllImport("kernel32.dll")]
    private static extern nint LocalFree(nint memory);
}
