using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Sanson.Core;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage;
using Windows.Storage.Pickers;
using Windows.System;
using WinRT.Interop;

namespace SansonPDF;

public sealed partial class MainWindow : Window
{
    private readonly App app;
    private readonly Preferences preferences;
    private readonly Dictionary<uint, WriteableBitmap> thumbnails = [];
    private readonly LinkedList<uint> thumbnailOrder = [];
    private readonly Dictionary<DependencyObject, RenderRequest> thumbnailRequests = [];
    private DocumentSession? session;
    private DocumentInfo? document;
    private PageCanvas? pageCanvas;
    private PdfEngine? engine;
    private ContentDialog? activeDialog;
    private XamlRoot? xamlRoot;
    private double rasterizationScale;
    private bool initializedView;
    private bool picking;
    private bool closed;
    private uint currentPage;

    public string? Source { get; private set; }
    public bool CanOpenInPlace => !closed && Source is null && session is null;
    public sealed record ThumbnailPage(uint Index)
    {
        public string Label => $"{Index + 1}";
        public override string ToString() => $"Page {Label}";
    }

    internal MainWindow(App app, Preferences preferences)
    {
        this.app = app;
        this.preferences = preferences;
        InitializeComponent();
        ExtendsContentIntoTitleBar = true;
        Title = "Sanson PDF";
        SystemBackdrop = new MicaBackdrop();
        Root.Loaded += (_, _) => { ApplyChromeTheme(); Root.ActualThemeChanged += (_, _) => ApplyChromeTheme(); };
        Closed += OnClosed;
        AppWindow.Closing += OnClosing;
        ZoomIn.KeyboardAccelerators.Add(new KeyboardAccelerator { Key = VirtualKey.Add, Modifiers = VirtualKeyModifiers.Control });
        ZoomOut.KeyboardAccelerators.Add(new KeyboardAccelerator { Key = VirtualKey.Subtract, Modifiers = VirtualKeyModifiers.Control });
        Root.Loaded += (_, _) =>
        {
            xamlRoot = Root.XamlRoot;
            rasterizationScale = xamlRoot.RasterizationScale;
            xamlRoot.Changed += OnXamlRootChanged;
        };
        Scroller.AddHandler(UIElement.PointerWheelChangedEvent,
            new PointerEventHandler(OnPointerWheel), true);
        Root.AddHandler(UIElement.KeyDownEvent, new KeyEventHandler(OnSignatureKey), true);
        Root.KeyDown += OnCancelAppearanceKey;
        Root.AddHandler(UIElement.KeyDownEvent, new KeyEventHandler(OnAppearanceKey), true);
        Root.AddHandler(UIElement.KeyDownEvent, new KeyEventHandler(OnFormKey), true);
        Root.KeyDown += OnEditKey;
        Root.KeyDown += OnZoomKey;
        RefreshRecentMenu();
        UpdateNavigation();
        UpdateEditCommands();
        ApplyViewerSettings();
    }

    internal void PickFilesOnLoad()
    {
        if (Root.IsLoaded) OnOpen(this, new RoutedEventArgs());
        else Root.Loaded += PickOnce;

        void PickOnce(object sender, RoutedEventArgs args)
        {
            Root.Loaded -= PickOnce;
            if (CanOpenInPlace) OnOpen(sender, args);
        }
    }

    internal async void OpenPdf(string path)
    {
        Source = path;
        Title = $"{Path.GetFileName(path)} — Sanson PDF";
        ChromeTitle.Text = Path.GetFileName(path);
        try
        {
            SetLoading(true);
            engine = await app.GetEngineAsync();
            string? password = null;
            while (!closed)
            {
                try
                {
                    var opened = await engine.OpenSession(path, password);
                    if (closed)
                    {
                        opened.Dispose();
                        return;
                    }
                    session = opened;
                    InstallState(opened.Info());
                    return;
                }
                catch (SansonException.PasswordRequired) when (!closed)
                {
                    SetLoading(false);
                    Status.Text = "This PDF is password protected.";
                    password = await AskPasswordAsync(password is not null);
                    if (closed) return;
                    if (password is null)
                    {
                        ShowOpenError("Opening the password-protected PDF was canceled.");
                        return;
                    }
                    SetLoading(true);
                }
            }
        }
        catch (Exception error)
        {
            if (!closed) ShowOpenError(ErrorMessage(error));
        }
    }

    private void InstallDocument(DocumentInfo info)
    {
        if (info.PageCount == 0)
            throw new InvalidDataException("This PDF contains no pages.");

        document = info;
        pageCanvas = new PageCanvas(Scroller, Pages, engine!, info,
            page => thumbnails.GetValueOrDefault(page), ShowRenderError);
        pageCanvas.Overlay = BuildPageOverlay;
        pageCanvas.Appearance = BuildAppearancePreview;
        // WinUI's ItemsSource needs an object collection it can project through WinRT.
        Thumbnails.ItemsSource = Enumerable.Range(0, checked((int)info.PageCount))
            .Select(index => (object)new ThumbnailPage((uint)index)).ToList();
        if (info.Encrypted)
            Title = $"{Path.GetFileName(Source)} (read-only) — Sanson PDF";
        SetLoading(false);
        EmptyState.Visibility = Visibility.Collapsed;
        DocumentView.Visibility = Visibility.Visible;
        InitializeView();
    }

    private void InitializeView()
    {
        if (initializedView || pageCanvas is not { HasViewport: true } canvas || document is null)
            return;

        initializedView = true;
        canvas.Update();
        var position = preferences.PositionFor(Source!);
        if (position is { Zoom: > 0 } && float.IsFinite(position.Zoom) && position.Page < document.PageCount)
            canvas.GoTo(position.Page, PdfWorkspace.ClampZoom(position.Zoom));
        else if (preferences.Settings.FitWidth)
            canvas.Fit(0, fitHeight: false);
        else
            canvas.GoTo(0, 1);
        UpdateNavigation();
    }

    private async Task<string?> AskPasswordAsync(bool retry)
    {
        var password = new PasswordBox { Header = retry ? "Incorrect password. Try again." : "Password" };
        var dialog = new ContentDialog
        {
            Title = "Open protected PDF",
            Content = password,
            PrimaryButtonText = "Open",
            CloseButtonText = "Cancel",
            DefaultButton = ContentDialogButton.Primary
        };
        dialog.Opened += (_, _) => password.Focus(FocusState.Programmatic);
        return await ShowDialogAsync(dialog) == ContentDialogResult.Primary ? password.Password : null;
    }

    private async Task<ContentDialogResult> ShowDialogAsync(ContentDialog dialog)
    {
        if (closed || activeDialog is not null) return ContentDialogResult.None;
        activeDialog = dialog;
        dialog.XamlRoot = Root.XamlRoot;
        try
        {
            return await dialog.ShowAsync();
        }
        finally
        {
            activeDialog = null;
        }
    }

    internal void ShowOpenError(string message)
    {
        if (session is not null && state is not null)
        {
            ShowRenderError(message);
            return;
        }
        session?.Dispose();
        session = null;
        pageCanvas?.Dispose();
        pageCanvas = null;
        state = null;
        document = null;
        initializedView = false;
        currentPage = 0;
        foreach (var request in thumbnailRequests.Values) request.Cancel();
        thumbnailRequests.Clear();
        thumbnails.Clear();
        thumbnailOrder.Clear();
        Thumbnails.ItemsSource = null;
        DocumentView.Visibility = Visibility.Collapsed;
        EmptyState.Visibility = Visibility.Visible;
        SetLoading(false);
        Status.Text = message;
        Source = null;
        Title = "Sanson PDF";
        ChromeTitle.Text = Title;
        UpdateEditCommands();
        UpdateNavigation();
    }

    private void ShowRenderError(string message)
    {
        noticeVersion++;
        RenderError.Title = "Sanson PDF";
        RenderError.Severity = InfoBarSeverity.Error;
        RenderError.ActionButton = null;
        RenderError.Content = null;
        RenderError.Message = message;
        RenderError.IsOpen = true;
    }

    private void SetLoading(bool loading)
    {
        Progress.IsActive = loading;
        UpdateToolbar();
        Progress.Visibility = loading ? Visibility.Visible : Visibility.Collapsed;
        if (loading) Status.Text = $"Opening {Path.GetFileName(Source)}…";
    }

    private async void OnOpen(object sender, RoutedEventArgs args)
    {
        if (picking || activeDialog is not null || closed) return;
        picking = true;
        try
        {
            var picker = new FileOpenPicker();
            InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));
            picker.FileTypeFilter.Add(".pdf");
            var files = await picker.PickMultipleFilesAsync();
            if (!closed)
                foreach (var file in files)
                    app.Open(file.Path, this);
        }
        catch (Exception error)
        {
            if (!closed) ShowOpenError(error.Message);
        }
        finally
        {
            picking = false;
        }
    }

    internal void RefreshRecentMenu()
    {
        RecentMenu.Items.Clear();
        foreach (var recent in preferences.Recent)
        {
            var item = new MenuFlyoutItem { Text = recent.Path };
            item.Click += (_, _) => app.Open(recent.Path, this);
            RecentMenu.Items.Add(item);
        }
        RecentMenu.IsEnabled = RecentMenu.Items.Count != 0;
    }

    internal void ApplyViewerSettings()
    {
        highlightFields = preferences.Settings.HighlightFields;
        HighlightFieldsItem.IsChecked = highlightFields;
        ApplySidebar(preferences.Settings.ShowSidebar);
        pageCanvas?.RefreshOverlays();
    }

    private void ApplySidebar(bool show)
    {
        SidebarItem.IsChecked = show;
        Thumbnails.Visibility = show ? Visibility.Visible : Visibility.Collapsed;
        ThumbnailColumn.Width = new GridLength(show ? preferences.Settings.ThumbnailWidth + 46 : 0);
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(SidebarButton,
            show ? "Hide sidebar" : "Show sidebar");
        ToolTipService.SetToolTip(SidebarButton,
            show ? "Hide sidebar (Ctrl+Shift+L)" : "Show sidebar (Ctrl+Shift+L)");
        pageCanvas?.Update();
    }

    private void OnToggleSidebar(object sender, RoutedEventArgs args)
    {
        bool show = !preferences.Settings.ShowSidebar;
        try
        {
            preferences.UpdateSettings(preferences.Settings with { ShowSidebar = show });
            ApplySidebar(show);
        }
        catch (Exception error)
        {
            ApplySidebar(!show);
            ShowRenderError(ErrorMessage(error));
        }
    }

    private async void OnSettings(object sender, RoutedEventArgs args)
    {
        var current = preferences.Settings;
        var zoom = Choice("Default zoom", "Fit Width", "Actual Size");
        zoom.SelectedIndex = current.FitWidth ? 0 : 1;
        var highlight = new CheckBox { Content = "Highlight form fields", IsChecked = current.HighlightFields };
        var thumbnails = Choice("Thumbnail size", "Small", "Medium", "Large");
        thumbnails.SelectedIndex = current.ThumbnailWidth < 100 ? 0 : current.ThumbnailWidth > 125 ? 2 : 1;
        var folder = new TextBox { Header = "Signature library folder", Text = current.SignatureFolder ?? "",
            PlaceholderText = DefaultSignatureFolder };
        var defaultStatus = new TextBlock { TextWrapping = TextWrapping.Wrap };
        var makeDefault = new Button { Content = "Make Default…" };
        makeDefault.Click += async (_, _) =>
        {
            try
            {
                if (!await DefaultPdfApp.OpenSettingsAsync())
                    defaultStatus.Text = "Couldn't open Windows Settings. Go to Settings → Apps → Default apps and search for .pdf.";
            }
            catch (Exception error)
            {
                defaultStatus.Text = $"Couldn't open Windows Settings: {ErrorMessage(error)}";
            }
        };

        void RefreshDefaultStatus()
        {
            bool isDefault = DefaultPdfApp.IsDefault();
            bool canSetDefault = !isDefault && DefaultPdfApp.IsRegistered();
            defaultStatus.Text = isDefault ? "Sanson PDF is your default PDF app."
                : canSetDefault ? "Choose Sanson PDF for .pdf in Windows Settings."
                : "Install Sanson PDF with Setup to make it your default PDF app.";
            makeDefault.Visibility = canSetDefault ? Visibility.Visible : Visibility.Collapsed;
        }

        void OnSettingsActivated(object sender, WindowActivatedEventArgs args)
        {
            if (args.WindowActivationState != WindowActivationState.Deactivated) RefreshDefaultStatus();
        }

        RefreshDefaultStatus();
        Activated += OnSettingsActivated;
        bool save;
        try
        {
            save = await ConfirmAsync("Settings", Fields(zoom, highlight, thumbnails, folder,
                new TextBlock { Text = "Default PDF app" }, defaultStatus, makeDefault), "Save");
        }
        finally { Activated -= OnSettingsActivated; }
        if (!save || !await CommitFormEditsAsync()) return;
        try
        {
            string? location = string.IsNullOrWhiteSpace(folder.Text) ? null : Path.GetFullPath(folder.Text.Trim());
            if (location is not null) Directory.CreateDirectory(location);
            preferences.UpdateSettings(new ViewerSettings(zoom.SelectedIndex == 0,
                highlight.IsChecked == true, current.ShowSidebar,
                80 + 30 * thumbnails.SelectedIndex, location));
            ApplyViewerSettings();
        }
        catch (Exception error) { ShowRenderError(ErrorMessage(error)); }
    }

    private void OnDragOver(object sender, DragEventArgs args)
    {
        if (args.DataView.Contains(StandardDataFormats.StorageItems))
            args.AcceptedOperation = DataPackageOperation.Copy;
    }

    private async void OnDrop(object sender, DragEventArgs args)
    {
        if (!args.DataView.Contains(StandardDataFormats.StorageItems)) return;
        try
        {
            var files = await args.DataView.GetStorageItemsAsync();
            if (closed) return;
            var pdfs = files.OfType<StorageFile>()
                .Where(file => file.FileType.Equals(".pdf", StringComparison.OrdinalIgnoreCase)).ToArray();
            foreach (var file in pdfs) app.Open(file.Path, this);
            var images = files.OfType<StorageFile>()
                .Where(file => ImageTypes.Contains(file.FileType, StringComparer.OrdinalIgnoreCase))
                .Select(file => file.Path).ToArray();
            if (images.Length != 0) await CreatePdfAsync(images);
            if (pdfs.Length == 0 && images.Length == 0) ShowOpenError("Drop a PDF or supported image.");
        }
        catch (Exception error)
        {
            if (!closed) ShowOpenError(error.Message);
        }
    }

    private void OnThumbnailContainer(ListViewBase sender, ContainerContentChangingEventArgs args)
    {
        var container = args.ItemContainer;
        if (thumbnailRequests.Remove(container, out var previous)) previous.Cancel();
        if (container.ContentTemplateRoot is not StackPanel panel ||
            panel.Children[0] is not Image image || panel.Children[1] is not TextBlock label)
        {
            if (!args.InRecycleQueue) args.RegisterUpdateCallback(OnThumbnailContainer);
            return;
        }

        var item = args.InRecycleQueue ? null : args.Item as ThumbnailPage;
        label.Text = item?.Label ?? "";
        if (closed || item is null || engine is null || document is null)
        {
            image.Source = null;
            return;
        }
        _ = LoadThumbnailAsync(container, image, item.Index);
    }

    private async Task LoadThumbnailAsync(DependencyObject container, Image image, uint page)
    {
        if (closed || engine is null || document is null) return;
        image.Source = null;
        image.MaxWidth = preferences.Settings.ThumbnailWidth;
        if (thumbnailRequests.Remove(container, out var previous)) previous.Cancel();
        if (thumbnails.TryGetValue(page, out var cached))
        {
            image.Source = cached;
            return;
        }

        using var request = engine.BeginRender(document.Id, page, new RenderOptions.Thumbnail(192));
        thumbnailRequests[container] = request;
        try
        {
            var bitmap = await request.Render();
            if (bitmap is null || closed || thumbnailRequests.GetValueOrDefault(container) != request)
                return;

            var thumbnail = PageCanvas.CreateBitmap(bitmap);
            image.Source = thumbnail;
            thumbnails[page] = thumbnail;
            thumbnailOrder.Remove(page);
            thumbnailOrder.AddLast(page);
            if (thumbnailOrder.Count > 72)
            {
                thumbnails.Remove(thumbnailOrder.First!.Value);
                thumbnailOrder.RemoveFirst();
            }
            pageCanvas?.UseThumbnail(page, thumbnail);
        }
        catch (Exception error)
        {
            if (!closed && thumbnailRequests.GetValueOrDefault(container) == request)
                ShowRenderError(ErrorMessage(error));
        }
        finally
        {
            if (thumbnailRequests.GetValueOrDefault(container) == request)
                thumbnailRequests.Remove(container);
        }
    }

    private void OnViewChanged(object sender, ScrollViewerViewChangedEventArgs args)
    {
        if (!initializedView || closed) return;
        pageCanvas?.Update(args.IsIntermediate);
        UpdateNavigation(revealThumbnail: !args.IsIntermediate);
        if (!args.IsIntermediate) FocusPendingField();
    }

    private void OnViewportSizeChanged(object sender, SizeChangedEventArgs args)
    {
        if (closed) return;
        if (initializedView) pageCanvas?.Update();
        else InitializeView();
    }

    private void OnXamlRootChanged(XamlRoot sender, XamlRootChangedEventArgs args)
    {
        if (rasterizationScale == sender.RasterizationScale) return;
        rasterizationScale = sender.RasterizationScale;
        pageCanvas?.Update();
    }

    private void UpdateNavigation(bool revealThumbnail = true)
    {
        uint count = document?.PageCount ?? 0;
        uint previous = currentPage;
        currentPage = pageCanvas?.CurrentPage ?? 0;
        if (previous != currentPage && layoutPreview is PdfTool.Crop { Page: not null })
            refreshAppearance?.Invoke();
        string label = count == 0 ? "Go to Page" : $"{currentPage + 1} / {count}";
        if (!Equals(PageIndicator.Content, label))
        {
            PageIndicator.Content = label;
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(PageIndicator, count == 0
                ? "Go to Page" : $"Page {currentPage + 1} of {count}, go to page");
        }
        PageIndicator.IsEnabled = count != 0;
        Previous.IsEnabled = count != 0 && currentPage > 0;
        Next.IsEnabled = count != 0 && currentPage + 1 < count;
        float zoom = pageCanvas?.Zoom ?? 1;
        string zoomLabel = $"{zoom:P0}";
        if (!Equals(ZoomLevel.Content, zoomLabel)) ZoomLevel.Content = zoomLabel;
        ZoomIn.IsEnabled = count != 0 && zoom < 4;
        ZoomOut.IsEnabled = count != 0 && zoom > 0.25f;
        if (count == 0 || !revealThumbnail || Thumbnails.SelectedItems.Count > 0) return;
        if (Thumbnails.Items[(int)currentPage] is ThumbnailPage item)
            Thumbnails.ScrollIntoView(item);
    }

    private void OnPointerWheel(object sender, PointerRoutedEventArgs args)
    {
        if (pageCanvas is null || !args.KeyModifiers.HasFlag(VirtualKeyModifiers.Control)) return;
        var point = args.GetCurrentPoint(Scroller);
        int delta = point.Properties.MouseWheelDelta;
        if (delta == 0 || point.Properties.IsHorizontalMouseWheel) return;
        args.Handled = true;
        pageCanvas.ZoomTo(pageCanvas.Zoom * MathF.Pow(1.2f, delta / 120f), point.Position.X, point.Position.Y);
    }

    private void OnThumbnailClick(object sender, ItemClickEventArgs args)
    {
        if (args.ClickedItem is ThumbnailPage item &&
            !IsModifierDown(VirtualKey.Control) && !IsModifierDown(VirtualKey.Shift))
            pageCanvas?.GoTo(item.Index);
    }

    private async void OnGoToPage(object sender, RoutedEventArgs args)
    {
        if (document is null || pageCanvas is null) return;
        var input = new TextBox { Header = $"Page (1–{document.PageCount})", Text = $"{currentPage + 1}" };
        var dialog = new ContentDialog
        {
            Title = "Go to Page",
            Content = input,
            PrimaryButtonText = "Go",
            CloseButtonText = "Cancel",
            DefaultButton = ContentDialogButton.Primary
        };
        uint page = currentPage + 1;
        input.TextChanged += (_, _) =>
            dialog.IsPrimaryButtonEnabled = uint.TryParse(input.Text, out page) &&
                page >= 1 && page <= document.PageCount;
        dialog.Opened += (_, _) =>
        {
            input.Focus(FocusState.Programmatic);
            input.SelectAll();
        };
        if (await ShowDialogAsync(dialog) == ContentDialogResult.Primary && !closed)
            pageCanvas.GoTo(page - 1);
    }

    private void OnPrevious(object sender, RoutedEventArgs args)
    {
        if (currentPage > 0) pageCanvas?.GoTo(currentPage - 1);
    }

    private void OnNext(object sender, RoutedEventArgs args)
    {
        if (document is not null && currentPage + 1 < document.PageCount)
            pageCanvas?.GoTo(currentPage + 1);
    }

    private void OnZoomIn(object sender, RoutedEventArgs args) => pageCanvas?.ZoomBy(1.2f);
    private void OnZoomOut(object sender, RoutedEventArgs args) => pageCanvas?.ZoomBy(1 / 1.2f);
    private void OnActualSize(object sender, RoutedEventArgs args) => pageCanvas?.GoTo(currentPage, 1);
    private void OnFitWidth(object sender, RoutedEventArgs args) => pageCanvas?.Fit(currentPage, fitHeight: false);
    private void OnFitPage(object sender, RoutedEventArgs args) => pageCanvas?.Fit(currentPage, fitHeight: true);
    private void OnClose(object sender, RoutedEventArgs args) => Close();

    private void OnClosed(object sender, WindowEventArgs args)
    {
        closed = true;
        activeDialog?.Hide();
        if (xamlRoot is not null) xamlRoot.Changed -= OnXamlRootChanged;
        if (pageCanvas is not null && Source is not null)
        {
            preferences.Remember(Source, new ReadingPosition(currentPage, pageCanvas.Zoom));
            app.RefreshRecentMenus();
        }
        foreach (var request in thumbnailRequests.Values) request.Cancel();
        thumbnailRequests.Clear();
        pageCanvas?.Dispose();
        session?.Dispose();
    }

    private static string ErrorMessage(Exception error) =>
        error is SansonException.OperationFailed operation ? operation.message : error.Message;
}
