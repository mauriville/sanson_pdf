using Microsoft.UI.Xaml;
using Sanson.Core;

namespace SansonPDF;

public partial class App : Application
{
    private readonly List<MainWindow> windows = [];
    private readonly Preferences preferences = new();
    private Task<PdfEngine>? engine;

    public App() => InitializeComponent();

    internal Task<PdfEngine> GetEngineAsync()
    {
        if (engine is null || engine.IsFaulted)
            engine = Task.Run(() => new PdfEngine(Path.Combine(AppContext.BaseDirectory, "pdfium.dll")));
        return engine;
    }

    protected override void OnLaunched(LaunchActivatedEventArgs args) =>
        OpenPaths(Environment.GetCommandLineArgs().Skip(1).ToArray());

    internal void OpenPaths(string[] paths)
    {
        if (paths.Length == 0)
        {
            var window = windows.LastOrDefault() ?? CreateWindow();
            window.Activate();
            window.PickFilesOnLoad();
            return;
        }

        var images = paths.Where(MainWindow.IsToolImage).ToArray();
        var pdfs = paths.Where(path => !MainWindow.IsToolImage(path)).ToArray();
        foreach (string path in pdfs) Open(path);
        if (images.Length != 0) CreateWindow().ImportImagesOnLoad(images);
    }

    internal void Open(string path, MainWindow? origin = null)
    {
        try
        {
            path = Path.GetFullPath(path);
        }
        catch (Exception error) when (error is ArgumentException or NotSupportedException or PathTooLongException)
        {
            (origin ?? CreateWindow()).ShowOpenError(error.Message);
            return;
        }

        var existing = windows.Find(window => window.Source is { } source && Preferences.SamePath(source, path));
        if (existing is not null)
        {
            existing.Activate();
            return;
        }

        var target = origin is { CanOpenInPlace: true } ? origin : CreateWindow();
        target.OpenPdf(path);
    }

    internal void RefreshRecentMenus()
    {
        foreach (var window in windows)
            window.RefreshRecentMenu();
    }

    private MainWindow CreateWindow()
    {
        var window = new MainWindow(this, preferences);
        windows.Add(window);
        window.Closed += (_, _) => windows.Remove(window);
        window.Activate();
        return window;
    }
}
