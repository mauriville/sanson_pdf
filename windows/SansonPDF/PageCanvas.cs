using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Sanson.Core;
using System.Runtime.InteropServices.WindowsRuntime;
using Windows.Foundation;

namespace SansonPDF;

internal sealed class PageCanvas : IDisposable
{
    private const float Gap = 16;
    private readonly ScrollViewer scroller;
    private readonly Canvas canvas;
    private readonly PdfEngine engine;
    private readonly DocumentInfo document;
    private readonly PageLayout layout;
    private readonly PageFrame[] frames;
    private readonly Action<string> showError;
    private readonly Dictionary<uint, PageVisual> pages = [];
    private readonly Func<uint, WriteableBitmap?> cachedThumbnail;
    public Func<uint, FrameworkElement?>? Overlay { get; set; }
    public Func<uint, FrameworkElement?>? Appearance { get; set; }

    private sealed class PageVisual(Border border, Image image)
    {
        public Border Border { get; } = border;
        public Image Image { get; } = image;
        public Grid Layer => (Grid)Border.Child;
        public Grid Preview => (Grid)Layer.Children[1];
        public RenderRequest? Request { get; set; }
        public uint Bucket { get; set; }
        public bool HasPageBitmap { get; set; }
    }

    public PageCanvas(ScrollViewer scroller, Canvas canvas, PdfEngine engine,
        DocumentInfo document, Func<uint, WriteableBitmap?> cachedThumbnail, Action<string> showError)
    {
        this.scroller = scroller;
        this.canvas = canvas;
        this.engine = engine;
        this.document = document;
        this.cachedThumbnail = cachedThumbnail;
        this.showError = showError;
        layout = new PageLayout(document.PageSizes, 1, Gap);
        frames = layout.Frames();
        canvas.Height = layout.Height();
    }

    public float Zoom => scroller.ZoomFactor;
    public bool HasViewport => scroller.ViewportWidth > Gap * 2 && scroller.ViewportHeight > Gap * 2;

    public uint CurrentPage
    {
        get
        {
            float top = (float)(scroller.VerticalOffset / Zoom);
            float height = (float)(scroller.ViewportHeight / Zoom);
            if (top <= 1) return 0;
            // Use the leading edge and skip the gap between pages.
            uint page = layout.VisiblePages(top + Math.Min(height, 1), 1).Start;
            return Math.Min(page, document.PageCount - 1);
        }
    }

    public void Fit(uint page, bool fitHeight)
    {
        var pageSize = document.PageSizes[page];
        var paddedSize = new PageSize(pageSize.WidthPt + Gap * 2, pageSize.HeightPt + Gap * 2);
        if (HasViewport)
        {
            var zoom = PdfWorkspace.FitZoom(paddedSize, (float)scroller.ViewportWidth,
                fitHeight ? (float)scroller.ViewportHeight : null);
            if (zoom.HasValue) GoTo(page, zoom.Value);
        }
    }

    public void GoTo(uint page, float? zoom = null)
    {
        float factor = zoom ?? Zoom;
        double horizontal = WidthAt(factor) * factor / 2 - scroller.ViewportWidth / 2;
        // A small trailing area keeps even the last (or a very short) page jumpable.
        SizeCanvas(factor);
        scroller.ChangeView(Math.Max(0, horizontal),
            Math.Max(0, (frames[page].Top - Gap) * factor), zoom, disableAnimation: true);
    }

    public void GoToField(FormField field)
    {
        double top = (frames[field.Id.PageIndex].Top + field.Bounds.Top - Gap) * Zoom;
        scroller.ChangeView(null, Math.Max(0, top), null, disableAnimation: true);
    }

    public bool FocusField(FieldId id)
    {
        if (!pages.TryGetValue(id.PageIndex, out var visual) || visual.Layer.Children.Count < 3 ||
            visual.Layer.Children[2] is not Grid overlay) return false;
        foreach (var layer in overlay.Children.OfType<Canvas>())
        {
            var control = layer.Children.OfType<Control>().FirstOrDefault(control => Equals(control.Tag, id));
            if (control is not null) return control.Focus(FocusState.Keyboard);
        }
        return false;
    }

    public void ZoomBy(float multiplier) => ZoomTo(Zoom * multiplier,
        scroller.ViewportWidth / 2, scroller.ViewportHeight / 2);

    public Point VisibleCenter(uint page)
    {
        var frame = frames[page];
        double left = (canvas.Width - frame.Width) / 2;
        return new Point(
            Math.Clamp((scroller.HorizontalOffset + scroller.ViewportWidth / 2) / Zoom - left, 0, frame.Width),
            Math.Clamp((scroller.VerticalOffset + scroller.ViewportHeight / 2) / Zoom - frame.Top, 0, frame.Height));
    }

    public void ZoomTo(float zoom, double anchorX, double anchorY)
    {
        float target = PdfWorkspace.ClampZoom(zoom);
        double ratio = target / Zoom;
        double centeredX = (scroller.HorizontalOffset + anchorX - canvas.Width * Zoom / 2) * ratio;
        double vertical = (scroller.VerticalOffset + anchorY) * ratio - anchorY;
        SizeCanvas(target);
        double horizontal = centeredX + canvas.Width * target / 2 - anchorX;
        scroller.ChangeView(Math.Max(0, horizontal), Math.Max(0, vertical), target, disableAnimation: true);
    }

    public void Update(bool intermediate = false)
    {
        if (!HasViewport) return;

        SizeCanvas(Zoom);
        float top = (float)(scroller.VerticalOffset / Zoom);
        float height = (float)(scroller.ViewportHeight / Zoom);
        float start = Math.Max(0, top - height * 0.25f);
        var range = layout.VisiblePages(start, top + height * 1.25f - start);
        uint end = range.Start + range.Count;

        foreach (uint page in pages.Keys.ToArray())
        {
            if (page >= range.Start && page < end) continue;
            var visual = pages[page];
            visual.Request?.Cancel();
            canvas.Children.Remove(visual.Border);
            pages.Remove(page);
        }

        // Start in the viewport; defer overscan to the end of a scroll/zoom gesture.
        var visible = layout.VisiblePages(top, height);
        for (uint page = visible.Start; page < visible.Start + visible.Count; page++)
            UpdatePage(page, intermediate);
        if (intermediate) return;
        for (uint page = range.Start; page < end; page++)
        {
            if (page < visible.Start || page >= visible.Start + visible.Count)
                UpdatePage(page, intermediate: false);
        }
    }

    public void UseThumbnail(uint page, WriteableBitmap bitmap)
    {
        if (pages.TryGetValue(page, out var visual) && !visual.HasPageBitmap)
            visual.Image.Source = bitmap;
    }

    public void RefreshOverlay(uint page)
    {
        if (!pages.TryGetValue(page, out var visual)) return;
        if (visual.Layer.Children.Count > 2) visual.Layer.Children.RemoveAt(2);
        if (Overlay?.Invoke(page) is { } overlay) visual.Layer.Children.Add(overlay);
    }

    public void RefreshAppearance()
    {
        foreach (var (page, visual) in pages) UpdateAppearance(page, visual);
    }

    private void UpdateAppearance(uint page, PageVisual visual)
    {
        visual.Preview.Children.Clear();
        if (Appearance?.Invoke(page) is { } preview) visual.Preview.Children.Add(preview);
    }

    public void RefreshOverlays()
    {
        foreach (uint page in pages.Keys) RefreshOverlay(page);
    }

    public void InvalidatePage(uint page)
    {
        if (!pages.TryGetValue(page, out var visual)) return;
        visual.Request?.Cancel();
        visual.Bucket = 0;
        UpdatePage(page, false);
    }

    private double WidthAt(float zoom) => Math.Max(layout.Width(), scroller.ViewportWidth / zoom);

    private void SizeCanvas(float zoom)
    {
        canvas.Width = WidthAt(zoom);
        canvas.Height = Math.Max(layout.Height(), frames[^1].Top - Gap + scroller.ViewportHeight / zoom);
    }

    private void UpdatePage(uint page, bool intermediate)
    {
        var frame = frames[page];
        if (!pages.TryGetValue(page, out var visual))
        {
            var image = new Image { Stretch = Stretch.Fill, Source = cachedThumbnail(page), IsHitTestVisible = false };
            var layer = new Grid();
            layer.Children.Add(image);
            layer.Children.Add(new Grid { IsHitTestVisible = false });
            var border = new Border
            {
                Child = layer,
                Background = new SolidColorBrush(Microsoft.UI.Colors.White),
                Width = frame.Width,
                Height = frame.Height
            };
            Canvas.SetTop(border, frame.Top);
            canvas.Children.Add(border);
            visual = new PageVisual(border, image);
            pages.Add(page, visual);
            RefreshOverlay(page);
            UpdateAppearance(page, visual);
        }
        Canvas.SetLeft(visual.Border, (canvas.Width - frame.Width) / 2);
        if (intermediate && visual.Bucket != 0) return;

        float scale = PdfWorkspace.BoundedRenderScale(frame.Width, frame.Height, Zoom,
            (float)canvas.XamlRoot.RasterizationScale);
        uint bucket = PdfWorkspace.RenderBucket(scale);
        if (visual.Bucket == bucket) return;
        visual.Request?.Cancel();
        visual.Bucket = bucket;
        _ = RenderAsync(page, visual, scale);
    }

    private async Task RenderAsync(uint page, PageVisual visual, float scale)
    {
        using var request = engine.BeginRender(document.Id, page, new RenderOptions.Page(scale));
        visual.Request = request;
        try
        {
            var bitmap = await request.Render();
            if (bitmap is not null && IsCurrent(page, visual, request))
            {
                visual.Image.Source = CreateBitmap(bitmap);
                visual.HasPageBitmap = true;
            }
        }
        catch (Exception error)
        {
            if (IsCurrent(page, visual, request)) showError(error.Message);
        }
        finally
        {
            if (visual.Request == request) visual.Request = null;
        }
    }

    private bool IsCurrent(uint page, PageVisual visual, RenderRequest request) =>
        visual.Request == request && pages.TryGetValue(page, out var current) && visual == current;

    public static WriteableBitmap CreateBitmap(PageBitmap bitmap)
    {
        int width = checked((int)bitmap.Width);
        int height = checked((int)bitmap.Height);
        if (width <= 0 || height <= 0 || bitmap.Pixels.Length != checked(width * height * 4))
            throw new InvalidDataException("The PDF engine returned an invalid bitmap.");

        var image = new WriteableBitmap(width, height);
        using var dst = image.PixelBuffer.AsStream();
        dst.Write(bitmap.Pixels);
        image.Invalidate();
        return image;
    }

    public void Dispose()
    {
        foreach (var visual in pages.Values)
            visual.Request?.Cancel();
        pages.Clear();
        canvas.Children.Clear();
        layout.Dispose();
    }
}
