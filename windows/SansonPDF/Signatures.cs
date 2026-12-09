using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Polyline = Microsoft.UI.Xaml.Shapes.Polyline;
using Sanson.Core;
using Windows.Foundation;
using Windows.Graphics.Imaging;
using Windows.Storage.Streams;
using Windows.System;
using System.Runtime.InteropServices.WindowsRuntime;

namespace SansonPDF;

public sealed partial class MainWindow
{
    private static readonly string DefaultSignatureFolder = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "SansonPDF", "signatures");
    private string SignatureFolder => preferences.Settings.SignatureFolder ?? DefaultSignatureFolder;
    private StampPlacement? signaturePlacement;

    private sealed class StampPlacement(uint page, byte[] png, BitmapImage image, Rect bounds)
    {
        public uint Page { get; } = page;
        public byte[] Png { get; } = png;
        public BitmapImage Image { get; } = image;
        public Rect Bounds { get; set; } = bounds;
    }

    private async void OnSignatures(object sender, RoutedEventArgs args)
    {
        if (!CanEdit || !await CommitFormEditsAsync()) return;
        try
        {
            Directory.CreateDirectory(SignatureFolder);
            string[] files = Directory.GetFiles(SignatureFolder, "*.png").Order().ToArray();
            var list = new ListView { ItemsSource = files.Select(SignatureName).ToArray(), MaxHeight = 240 };
            var import = new Button { Content = "Import image…" };
            var draw = new Button { Content = "Draw signature…" };
            var rename = new Button { Content = "Rename…", IsEnabled = false };
            var delete = new Button { Content = "Delete…", IsEnabled = false };
            var cleanup = new CheckBox { Content = "Remove white background on import" };
            var content = new StackPanel { Spacing = 8, Children = { list, cleanup, import, draw, rename, delete } };
            var dialog = new ContentDialog
            {
                Title = "Visual Signatures", Content = content, PrimaryButtonText = "Place",
                CloseButtonText = "Cancel", IsPrimaryButtonEnabled = false
            };
            list.SelectionChanged += (_, _) =>
                dialog.IsPrimaryButtonEnabled = rename.IsEnabled = delete.IsEnabled = list.SelectedIndex >= 0;
            bool importing = false;
            bool drawing = false;
            bool renaming = false;
            bool deleting = false;
            import.Click += (_, _) => { importing = true; dialog.Hide(); };
            draw.Click += (_, _) => { drawing = true; dialog.Hide(); };
            rename.Click += (_, _) => { renaming = true; dialog.Hide(); };
            delete.Click += (_, _) => { deleting = true; dialog.Hide(); };
            var choice = await ShowDialogAsync(dialog);
            if ((renaming || deleting) && list.SelectedIndex >= 0)
            {
                string file = files[list.SelectedIndex];
                if (renaming)
                {
                    var name = new TextBox { Header = "Name", Text = SignatureName(file) };
                    if (await ConfirmAsync("Rename Signature", name, "Rename"))
                    {
                        string text = name.Text.Trim();
                        if (text.Length == 0 || text.Length > 100 || text.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0)
                            throw new InvalidDataException("Enter a signature name of 1–100 characters without filename separators.");
                        File.Move(file, Path.Combine(Path.GetDirectoryName(file)!, $"{text}-{Guid.NewGuid():N}.png"));
                    }
                }
                else if (await ConfirmAsync("Delete Signature", $"Delete “{SignatureName(file)}” from this library?", "Delete"))
                    File.Delete(file);
                return;
            }
            byte[]? png = null;
            if (importing)
            {
                string? path = await PickInputAsync(".png", ".jpg", ".jpeg");
                if (path is null) return;
                byte[] bytes = await File.ReadAllBytesAsync(path);
                png = cleanup.IsChecked == true
                    ? await Task.Run(() => PdfWorkspace.CleanSignature(bytes))
                    : await NormalizePngAsync(bytes);
                await SaveSignatureAsync(Path.GetFileNameWithoutExtension(path), png);
            }
            else if (drawing)
            {
                png = await DrawSignatureAsync();
                if (png is not null) await SaveSignatureAsync("Drawn signature", png);
            }
            else if (choice == ContentDialogResult.Primary && list.SelectedIndex >= 0)
                png = await File.ReadAllBytesAsync(files[list.SelectedIndex]);
            if (png is not null && CanEdit) await BeginSignatureAsync(png);
        }
        catch (Exception error) { ShowRenderError(ErrorMessage(error)); }
    }

    private static string SignatureName(string path)
    {
        string name = Path.GetFileNameWithoutExtension(path);
        int separator = name.LastIndexOf('-');
        return separator > 0 && Guid.TryParseExact(name[(separator + 1)..], "N", out _) ? name[..separator] : name;
    }

    private Task SaveSignatureAsync(string name, byte[] png) =>
        File.WriteAllBytesAsync(Path.Combine(SignatureFolder, $"{name}-{Guid.NewGuid():N}.png"), png);

    private async Task<byte[]?> DrawSignatureAsync()
    {
        var ink = new Canvas { Width = 330, Height = 150, Background = new SolidColorBrush(Colors.White) };
        var clear = new Button { Content = "Clear" };
        var panel = new StackPanel { Spacing = 8, Children = { ink, clear } };
        var dialog = new ContentDialog
        {
            Title = "Draw Signature", Content = panel, PrimaryButtonText = "Use Signature",
            CloseButtonText = "Cancel", IsPrimaryButtonEnabled = false
        };
        Polyline? stroke = null;
        ink.PointerPressed += (_, args) =>
        {
            if (!ink.CapturePointer(args.Pointer)) return;
            var origin = args.GetCurrentPoint(ink).Position;
            stroke = new Polyline
            {
                Stroke = new SolidColorBrush(Colors.Black), StrokeThickness = 3,
                StrokeStartLineCap = PenLineCap.Round, StrokeEndLineCap = PenLineCap.Round,
                Points = { origin, new Point(origin.X + 0.1, origin.Y) }
            };
            ink.Children.Add(stroke);
            dialog.IsPrimaryButtonEnabled = true;
        };
        ink.PointerMoved += (_, args) => stroke?.Points.Add(args.GetCurrentPoint(ink).Position);
        ink.PointerReleased += (_, args) => ink.ReleasePointerCapture(args.Pointer);
        ink.PointerCaptureLost += (_, _) => stroke = null;
        clear.Click += (_, _) => { ink.Children.Clear(); dialog.IsPrimaryButtonEnabled = false; };
        byte[]? result = null;
        dialog.PrimaryButtonClick += async (_, args) =>
        {
            var deferral = args.GetDeferral();
            try
            {
                var rendered = new RenderTargetBitmap();
                await rendered.RenderAsync(ink);
                byte[] pixels = (await rendered.GetPixelsAsync()).ToArray();
                using var output = new InMemoryRandomAccessStream();
                var encoder = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, output);
                encoder.SetPixelData(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied,
                    (uint)rendered.PixelWidth, (uint)rendered.PixelHeight, 96, 96, pixels);
                await encoder.FlushAsync();
                result = PdfWorkspace.CleanSignature(await ReadStreamAsync(output));
            }
            catch (Exception error) { args.Cancel = true; ShowRenderError(ErrorMessage(error)); }
            finally { deferral.Complete(); }
        };
        return await ShowDialogAsync(dialog) == ContentDialogResult.Primary ? result : null;
    }

    private static async Task<byte[]> NormalizePngAsync(byte[] bytes)
    {
        using var source = new MemoryStream(bytes);
        using var input = source.AsRandomAccessStream();
        var decoder = await BitmapDecoder.CreateAsync(input);
        using var bitmap = await decoder.GetSoftwareBitmapAsync();
        using var output = new InMemoryRandomAccessStream();
        var encoder = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, output);
        encoder.SetSoftwareBitmap(bitmap);
        await encoder.FlushAsync();
        return await ReadStreamAsync(output);
    }

    private static async Task<byte[]> ReadStreamAsync(IRandomAccessStream stream)
    {
        stream.Seek(0);
        using var buffer = new MemoryStream();
        await stream.AsStreamForRead().CopyToAsync(buffer);
        return buffer.ToArray();
    }

    private async Task BeginSignatureAsync(byte[] png)
    {
        var bitmap = new BitmapImage();
        using var buffer = new MemoryStream(png);
        using var stream = buffer.AsRandomAccessStream();
        await bitmap.SetSourceAsync(stream);
        if (!CanEdit || document is null || bitmap.PixelHeight == 0) return;
        var size = document.PageSizes[currentPage];
        double aspect = bitmap.PixelWidth / (double)bitmap.PixelHeight;
        double width = Math.Min(180, Math.Min(size.WidthPt * 0.55, size.HeightPt * 0.25 * aspect));
        double height = width / aspect;
        CancelSignature();
        var center = pageCanvas!.VisibleCenter(currentPage);
        signaturePlacement = new StampPlacement(currentPage, png, bitmap,
            new Rect(Math.Clamp(center.X - width / 2, 0, size.WidthPt - width),
                Math.Clamp(center.Y - height / 2, 0, size.HeightPt - height), width, height));
        pageCanvas.RefreshOverlay(currentPage);
        Scroller.Focus(FocusState.Programmatic);
        ToolNotice("Drag the signature or its corner to resize. Press Enter to place it or Esc to cancel.");
        var place = new Button { Content = "Place signature" };
        place.Click += async (_, _) => await PlaceSignatureAsync();
        RenderError.ActionButton = place;
    }

    private FrameworkElement? BuildSignaturePlacement(uint page)
    {
        if (signaturePlacement is not { } placement || placement.Page != page || document is null) return null;
        var size = document.PageSizes[page];
        var layer = new Canvas();
        var stamp = new Border
        {
            Child = new Image { Source = placement.Image, Stretch = Stretch.Fill },
            BorderThickness = new Thickness(1), BorderBrush = new SolidColorBrush(Colors.DodgerBlue)
        };
        var handle = new Border { Width = 12, Height = 12, Background = new SolidColorBrush(Colors.DodgerBlue) };
        layer.Children.Add(stamp);
        layer.Children.Add(handle);
        void Position()
        {
            var rect = placement.Bounds;
            stamp.Width = rect.Width;
            stamp.Height = rect.Height;
            Canvas.SetLeft(stamp, rect.X);
            Canvas.SetTop(stamp, rect.Y);
            Canvas.SetLeft(handle, rect.Right - handle.Width);
            Canvas.SetTop(handle, rect.Bottom - handle.Height);
        }
        void Attach(FrameworkElement target, bool resize)
        {
            Point start = default;
            Rect original = default;
            bool dragging = false;
            target.PointerPressed += (_, args) =>
            {
                dragging = target.CapturePointer(args.Pointer);
                start = args.GetCurrentPoint(layer).Position;
                original = placement.Bounds;
                args.Handled = dragging;
            };
            target.PointerMoved += (_, args) =>
            {
                if (!dragging) return;
                var point = args.GetCurrentPoint(layer).Position;
                double dx = point.X - start.X, dy = point.Y - start.Y;
                double aspect = original.Width / original.Height;
                double maximum = Math.Min(size.WidthPt - original.X, (size.HeightPt - original.Y) * aspect);
                double width = Math.Clamp(original.Width + (Math.Abs(dx) >= Math.Abs(dy) ? dx : dy * aspect),
                    Math.Min(12, maximum), maximum);
                placement.Bounds = resize ? new Rect(original.X, original.Y, width, width / aspect)
                    : new Rect(Math.Clamp(original.X + dx, 0, size.WidthPt - original.Width),
                        Math.Clamp(original.Y + dy, 0, size.HeightPt - original.Height), original.Width, original.Height);
                Position();
                args.Handled = true;
            };
            target.PointerReleased += (_, args) => target.ReleasePointerCapture(args.Pointer);
            target.PointerCaptureLost += (_, _) => dragging = false;
        }
        Attach(stamp, false);
        Attach(handle, true);
        Position();
        return layer;
    }

    private void CancelSignature()
    {
        if (signaturePlacement is not { } placement) return;
        signaturePlacement = null;
        pageCanvas?.RefreshOverlay(placement.Page);
        RenderError.IsOpen = false;
    }

    private async void OnSignatureKey(object sender, KeyRoutedEventArgs args)
    {
        if (signaturePlacement is null || args.Key is not (VirtualKey.Enter or VirtualKey.Escape)) return;
        args.Handled = true;
        if (args.Key == VirtualKey.Escape) CancelSignature();
        else await PlaceSignatureAsync();
    }

    private async Task PlaceSignatureAsync()
    {
        if (signaturePlacement is not { } placement || !CanEdit) return;
        CancelSignature();
        var rect = placement.Bounds;
        await RunDocumentAsync(active => active.PlaceSignature(placement.Page, placement.Png,
            new FieldBounds((float)rect.Left, (float)rect.Top, (float)rect.Right, (float)rect.Bottom)));
    }
}
