using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Sanson.Core;
using Windows.Storage.Pickers;
using Windows.System;
using WinRT.Interop;

namespace SansonPDF;

public sealed partial class MainWindow
{
    private static readonly string[] ImageTypes = [".png", ".jpg", ".jpeg", ".bmp", ".gif", ".tif", ".tiff", ".webp"];
    internal static bool IsToolImage(string path) =>
        ImageTypes.Contains(Path.GetExtension(path), StringComparer.OrdinalIgnoreCase);

    internal void ImportImagesOnLoad(string[] paths)
    {
        if (Root.IsLoaded) _ = CreatePdfAsync(paths);
        else Root.Loaded += OnLoaded;

        async void OnLoaded(object sender, RoutedEventArgs args)
        {
            Root.Loaded -= OnLoaded;
            if (!closed) await CreatePdfAsync(paths);
        }
    }
    private PdfTool? layoutPreview;
    private ComboBox? appearanceTabs;
    private Action? refreshAppearance;
    private bool toolRunning;
    private int noticeVersion;

    private static ComboBox Choice(string label, params object[] choices) => new()
    {
        Header = label, ItemsSource = choices.ToList(), SelectedIndex = 0, HorizontalAlignment = HorizontalAlignment.Stretch
    };
    private static NumberBox Number(string label, double value, double min, double max) => new()
    {
        Header = label, Value = value, Minimum = min, Maximum = max,
        SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Compact,
        ValidationMode = NumberBoxValidationMode.InvalidInputOverwritten
    };
    private static float ReadNumber(NumberBox box)
    {
        if (!double.IsFinite(box.Value)) throw new InvalidDataException($"Enter a value for {box.Header}.");
        return (float)box.Value;
    }
    private static StackPanel Fields(params UIElement[] controls)
    {
        var panel = new StackPanel { Spacing = 8 };
        foreach (var control in controls) panel.Children.Add(control);
        return panel;
    }

    private async void OnPageAppearance(object sender, RoutedEventArgs args)
    {
        if (AppearancePane.Visibility == Visibility.Visible) { CloseAppearance(); return; }
        if (!CanEdit || !await CommitFormEditsAsync())
        {
            UpdateToolbar();
            return;
        }
        CancelSignature();
        var tabs = Choice("Page Appearance", "Watermark", "Numbers", "Crop");
        appearanceTabs = tabs;
        var options = new ContentControl { HorizontalContentAlignment = HorizontalAlignment.Stretch };
        var export = new Button { Content = "Export Copy" };
        var warning = new TextBlock { TextWrapping = TextWrapping.Wrap };
        void Configure()
        {
            Func<PdfTool> read;
            StackPanel inputs;
            switch (tabs.SelectedIndex)
            {
                case 1:
                    var format = new TextBox { Header = "Format", Text = "{page} / {total}" };
                    var start = Number("Start at", 1, 0, int.MaxValue);
                    var size = Number("Font size", 10, 1, 500);
                    var margin = Number("Margin", 24, 0, 3000);
                    var position = Choice("Position", Enum.GetValues<NumberPosition>().Cast<object>().ToArray());
                    position.SelectedItem = NumberPosition.BottomRight;
                    inputs = Fields(format, start, size, margin, position);
                    read = () => new PdfTool.PageNumbers(Required(format), (uint)ReadNumber(start),
                        ReadNumber(size), ReadNumber(margin), (NumberPosition)position.SelectedItem);
                    break;
                case 2:
                    var left = Number("Left", 0, 0, 10000);
                    var top = Number("Top", 0, 0, 10000);
                    var right = Number("Right", 0, 0, 10000);
                    var bottom = Number("Bottom", 0, 0, 10000);
                    var scope = Choice("Pages", "All pages", "Current page");
                    inputs = Fields(left, top, right, bottom, scope);
                    read = () =>
                    {
                        float l = ReadNumber(left), t = ReadNumber(top), r = ReadNumber(right), b = ReadNumber(bottom);
                        IEnumerable<PageSize> sizes = scope.SelectedIndex == 0
                            ? document!.PageSizes : [document!.PageSizes[currentPage]];
                        if (sizes.Any(size => l + r >= size.WidthPt || t + b >= size.HeightPt))
                            throw new InvalidDataException("The margins must leave a visible page.");
                        return new PdfTool.Crop(l, t, r, b, scope.SelectedIndex == 0 ? null : currentPage);
                    };
                    break;
                default:
                    var text = new TextBox { Header = "Text", Text = "DRAFT" };
                    var font = Number("Font size", 64, 1, 500);
                    var opacity = Number("Opacity (%)", 22, 0, 100);
                    var angle = Number("Angle", -45, -360, 360);
                    inputs = Fields(text, font, opacity, angle);
                    read = () => new PdfTool.Watermark(Required(text), ReadNumber(font), ReadNumber(opacity) / 100, ReadNumber(angle));
                    break;
            }
            options.Content = inputs;
            refreshAppearance = () =>
            {
                try { layoutPreview = read(); warning.Text = ""; }
                catch (InvalidDataException error) { layoutPreview = null; warning.Text = error.Message; }
                export.IsEnabled = layoutPreview is not null;
                pageCanvas?.RefreshAppearance();
                UpdateFloatingControls();
            };
            foreach (var input in inputs.Children)
            {
                if (input is TextBox textBox) textBox.TextChanged += (_, _) => refreshAppearance?.Invoke();
                if (input is NumberBox numberBox) numberBox.ValueChanged += (_, _) => refreshAppearance?.Invoke();
                if (input is ComboBox comboBox) comboBox.SelectionChanged += (_, _) => refreshAppearance?.Invoke();
            }
            refreshAppearance();
        }
        tabs.SelectionChanged += (_, _) => Configure();
        export.Click += async (_, _) =>
        {
            if (layoutPreview is { } tool)
                await ExportToolAsync(tool, "PDF", ".pdf", null);
        };
        AppearanceContent.Children.Clear();
        foreach (var control in new UIElement[] { tabs, options, warning, export })
            AppearanceContent.Children.Add(control);
        AppearancePane.Visibility = Visibility.Visible;
        Configure();
        UpdateToolbar();
    }

    private void CloseAppearance()
    {
        refreshAppearance = null;
        layoutPreview = null;
        appearanceTabs = null;
        AppearancePane.Visibility = Visibility.Collapsed;
        AppearanceContent.Children.Clear();
        pageCanvas?.RefreshAppearance();
        UpdateToolbar();
    }

    private static string Required(TextBox box) => !string.IsNullOrWhiteSpace(box.Text)
        ? box.Text : throw new InvalidDataException($"Enter {box.Header?.ToString()?.ToLowerInvariant()}.");

    private FrameworkElement? BuildAppearancePreview(uint page)
    {
        var black = new SolidColorBrush(Colors.Black);
        switch (layoutPreview)
        {
            case PdfTool.Watermark mark:
                return new TextBlock
                {
                    Text = mark.Text, FontSize = mark.FontSize, Foreground = black, Opacity = mark.Opacity,
                    HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center,
                    RenderTransformOrigin = new Windows.Foundation.Point(0.5, 0.5),
                    RenderTransform = new RotateTransform { Angle = mark.Angle }, IsHitTestVisible = false
                };
            case PdfTool.PageNumbers numbers:
                string position = numbers.Position.ToString();
                return new TextBlock
                {
                    Text = numbers.Format.Replace("{page}", $"{(ulong)numbers.Start + page}")
                        .Replace("{total}", $"{document?.PageCount}"),
                    FontSize = numbers.FontSize, Foreground = black, Margin = new Thickness(numbers.Margin),
                    HorizontalAlignment = position.EndsWith("Left") ? HorizontalAlignment.Left :
                        position.EndsWith("Right") ? HorizontalAlignment.Right : HorizontalAlignment.Center,
                    VerticalAlignment = position.StartsWith("Top") ? VerticalAlignment.Top : VerticalAlignment.Bottom,
                    IsHitTestVisible = false
                };
            case PdfTool.Crop crop when crop.Page is null || crop.Page == page:
                return new Border
                {
                    BorderBrush = new SolidColorBrush(ColorHelper.FromArgb(95, 0, 0, 0)),
                    BorderThickness = new Thickness(crop.Left, crop.Top, crop.Right, crop.Bottom), IsHitTestVisible = false
                };
            default:
                return null;
        }
    }

    private void OnAppearanceKey(object sender, KeyRoutedEventArgs args)
    {
        if (appearanceTabs is null || !IsModifierDown(VirtualKey.Control)) return;
        int tab = (int)args.Key - (int)VirtualKey.Number1;
        if (tab is < 0 or > 2) return;
        appearanceTabs.SelectedIndex = tab;
        args.Handled = true;
    }

    private async void OnExport(object sender, RoutedEventArgs args)
    {
        if (session is null) return;
        var format = Choice("Format", "PDF", "PNG", "JPEG", "Plain Text", "Markdown");
        var dpi = Number("Image DPI", 150, 36, 1200);
        dpi.Visibility = Visibility.Collapsed;
        format.SelectionChanged += (_, _) => dpi.Visibility = format.SelectedIndex is 1 or 2
            ? Visibility.Visible : Visibility.Collapsed;
        if (!await ConfirmAsync("Export As", Fields(format, dpi), "Continue")) return;
        try
        {
            switch (format.SelectedIndex)
            {
                case 1:
                case 2:
                    await ExportToolAsync(new PdfTool.ExportImages(ReadNumber(dpi), format.SelectedIndex == 2), "", null, null);
                    break;
                case 3: await ExportToolAsync(new PdfTool.ExportText(false), "Text", ".txt", null); break;
                case 4: await ExportToolAsync(new PdfTool.ExportText(true), "Markdown", ".md", null); break;
                default: await ExportToolAsync(new PdfTool.CopyPdf(), "PDF", ".pdf", null); break;
            }
        }
        catch (Exception error) { ShowRenderError(ErrorMessage(error)); }
    }

    private async void OnProtect(object sender, RoutedEventArgs args)
    {
        if (!CanEdit) return;
        var password = new PasswordBox { Header = "Password" };
        var owner = new PasswordBox { Header = "Owner password (optional)" };
        string[] labels = ["Print", "Copy", "Modify", "Annotate", "Fill forms", "Assemble"];
        var permissions = labels.Select(label => new CheckBox { Content = label, IsChecked = true }).ToArray();
        var controls = Fields(password, owner);
        foreach (var permission in permissions) controls.Children.Add(permission);
        if (!await ConfirmAsync("Password Protect", controls, "Continue")) return;
        if (password.Password.Length == 0) { ShowRenderError("Enter a password."); return; }
        bool Allowed(int index) => permissions[index].IsChecked == true;
        await ExportToolAsync(new PdfTool.Protect(password.Password, owner.Password.Length == 0 ? null : owner.Password,
            new Permissions(Allowed(0), Allowed(1), Allowed(2), Allowed(3), Allowed(4), Allowed(5))), "PDF", ".pdf", null);
    }

    private async void OnUnlock(object sender, RoutedEventArgs args) => await UnlockAsync(false);

    private async Task UnlockAsync(bool chooseSource)
    {
        string? source = chooseSource || Source is null ? await PickInputAsync(".pdf") : Source;
        if (source is null) return;
        var password = new PasswordBox { Header = "Current password" };
        if (await ConfirmAsync("Remove Password", password, "Continue"))
            await ExportToolAsync(new PdfTool.Unlock(password.Password), "PDF", ".pdf", source);
    }

    private async void OnRepair(object sender, RoutedEventArgs args) => await RepairAsync(false);

    private async Task RepairAsync(bool chooseSource)
    {
        string? source = chooseSource || session is null ? await PickInputAsync(".pdf") : null;
        if (source is null && (chooseSource || session is null)) return;
        await ExportToolAsync(new PdfTool.Repair(), "PDF", ".pdf", source);
    }

    private async void OnSplit(object sender, RoutedEventArgs args)
    {
        if (!CanEdit) return;
        var count = Number("Pages per file", 1, 1, document!.PageCount);
        var ranges = new TextBox { Header = "Ranges (optional, e.g. 1–3, 5)", PlaceholderText = "1-3, 5" };
        if (!await ConfirmAsync("Split Document", Fields(count, ranges), "Continue")) return;
        try
        {
            await ExportToolAsync(new PdfTool.Split((uint)ReadNumber(count),
                string.IsNullOrWhiteSpace(ranges.Text) ? null : ranges.Text), "", null, null);
        }
        catch (Exception error) { ShowRenderError(ErrorMessage(error)); }
    }

    private async Task SplitAfterAsync(uint page)
    {
        if (!CanEdit || document is not { } info || page + 1 >= info.PageCount) return;
        if (!await ConfirmAsync("Split Document", $"Export two PDFs, splitting after page {page + 1}?", "Continue")) return;
        await ExportToolAsync(new PdfTool.Split(1, $"1-{page + 1}, {page + 2}-{info.PageCount}"), "", null, null);
    }

    private async void OnCreatePdf(object sender, RoutedEventArgs args) => await CreatePdfAsync();

    private async Task CreatePdfAsync(string[]? images = null)
    {
        try
        {
            if (images is null)
            {
                var picker = new FileOpenPicker();
                InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));
                foreach (string type in ImageTypes) picker.FileTypeFilter.Add(type);
                images = (await picker.PickMultipleFilesAsync()).Select(file => file.Path).ToArray();
            }
            if (images.Length == 0) return;
            var fit = Choice("Page size", "A4", "Letter", "Image size");
            var dpi = Number("Image DPI", 150, 36, 1200);
            if (!await ConfirmAsync("New from Images", Fields(fit, dpi), "Continue")) return;
            var size = fit.SelectedIndex switch { 1 => ImagePageFit.Letter, 2 => ImagePageFit.ImageSize, _ => ImagePageFit.A4 };
            await ExportToolAsync(new PdfTool.CreatePdf(images, ReadNumber(dpi), size), "PDF", ".pdf", null);
        }
        catch (Exception error) { ShowRenderError(ErrorMessage(error)); }
    }

    private async void OnStandaloneTools(object sender, RoutedEventArgs args)
    {
        var tool = Choice("Tool", "New from Images", "Remove Password", "Repair PDF");
        if (!await ConfirmAsync("Standalone Tools", tool, "Continue")) return;
        switch (tool.SelectedIndex)
        {
            case 0: await CreatePdfAsync(); break;
            case 1: await UnlockAsync(true); break;
            case 2: await RepairAsync(true); break;
        }
    }

    private async Task ExportToolAsync(PdfTool tool, string type, string? extension, string? external)
    {
        if (toolRunning || busy || !await CommitFormEditsAsync()) return;
        toolRunning = true;
        try
        {
            string? output;
            if (extension is null)
            {
                var picker = new FolderPicker();
                InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));
                picker.FileTypeFilter.Add("*");
                output = (await picker.PickSingleFolderAsync())?.Path;
            }
            else
            {
                string label = Path.GetFileNameWithoutExtension(external ?? Source) ?? "Document";
                output = await PickOutputAsync($"{label} - Export", type, extension);
            }
            if (closed || output is null || !CheckOutput(output)) return;
            if (!await CommitFormEditsAsync() || busy) return;
            var toolEngine = await app.GetEngineAsync();
            var active = external is null && tool is not PdfTool.CreatePdf ? session : null;
            string? source = external ?? Source;
            busy = true;
            UpdateEditCommands();
            try
            {
                var result = await Task.Run(() => toolEngine.RunTool(tool, active, source, output));
                if (!closed) ToolNotice(result.Summary, result.Paths.FirstOrDefault());
            }
            finally { busy = false; UpdateEditCommands(); }
        }
        catch (Exception error) { if (!closed) ShowRenderError(ErrorMessage(error)); }
        finally { toolRunning = false; }
    }

    private void ToolNotice(string message, string? output = null)
    {
        noticeVersion++;
        RenderError.Title = "Sanson PDF";
        RenderError.Severity = InfoBarSeverity.Informational;
        RenderError.Message = message;
        RenderError.ActionButton = null;
        if (output is not null)
        {
            var action = new Button { Content = Directory.Exists(output) ? "Open folder" : "Open" };
            action.Click += async (_, _) =>
            {
                try
                {
                    if (Directory.Exists(output))
                        await Launcher.LaunchFolderAsync(await Windows.Storage.StorageFolder.GetFolderFromPathAsync(output));
                    else
                        await Launcher.LaunchFileAsync(await Windows.Storage.StorageFile.GetFileFromPathAsync(output));
                }
                catch (Exception error) { ShowRenderError(ErrorMessage(error)); }
            };
            RenderError.ActionButton = action;
            if (!Directory.Exists(output))
            {
                var show = new Button { Content = "Show in folder" };
                show.Click += async (_, _) =>
                {
                    try
                    {
                        var file = await Windows.Storage.StorageFile.GetFileFromPathAsync(output);
                        var folder = await file.GetParentAsync();
                        if (folder is null) return;
                        var options = new Windows.System.FolderLauncherOptions();
                        options.ItemsToSelect.Add(file);
                        await Launcher.LaunchFolderAsync(folder, options);
                    }
                    catch (Exception error) { ShowRenderError(ErrorMessage(error)); }
                };
                RenderError.Content = show;
            }
        }
        else RenderError.Content = null;
        RenderError.IsOpen = true;
    }
}
