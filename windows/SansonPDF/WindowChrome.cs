using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.System;

namespace SansonPDF;

public sealed partial class MainWindow
{
    private void ApplyChromeTheme()
    {
        bool dark = Root.ActualTheme == ElementTheme.Dark;
        ChromeTitle.Foreground = new SolidColorBrush(dark
            ? Microsoft.UI.ColorHelper.FromArgb(0xB0, 0xFF, 0xFF, 0xFF)
            : Microsoft.UI.ColorHelper.FromArgb(0xB0, 0x00, 0x00, 0x00));
        AppWindow.TitleBar.ButtonBackgroundColor = Microsoft.UI.Colors.Transparent;
        AppWindow.TitleBar.ButtonInactiveBackgroundColor = Microsoft.UI.Colors.Transparent;
        AppWindow.TitleBar.ButtonForegroundColor = dark ? Microsoft.UI.Colors.White : Microsoft.UI.Colors.Black;
        FloatingControls.Background = new SolidColorBrush(dark
            ? Microsoft.UI.ColorHelper.FromArgb(0xE6, 0x20, 0x20, 0x20)
            : Microsoft.UI.ColorHelper.FromArgb(0xF2, 0xFB, 0xFB, 0xFB));
        FloatingControls.BorderBrush = new SolidColorBrush(dark
            ? Microsoft.UI.ColorHelper.FromArgb(0x24, 0xFF, 0xFF, 0xFF)
            : Microsoft.UI.ColorHelper.FromArgb(0x1A, 0x00, 0x00, 0x00));
    }

    private void UpdateToolbar()
    {
        bool hasDocument = document is not null;
        SignatureButton.Visibility = PageActionsButton.Visibility =
            hasDocument ? Visibility.Visible : Visibility.Collapsed;
        SignatureButton.IsEnabled = PageActionsButton.IsEnabled = CanEdit;
        UnlockButton.Visibility = document?.Encrypted == true ? Visibility.Visible : Visibility.Collapsed;
        UnlockButton.IsEnabled = !busy;
        ToolbarProgress.IsActive = busy || Progress.IsActive;
        ToolbarProgress.Visibility = ToolbarProgress.IsActive ? Visibility.Visible : Visibility.Collapsed;
        AppearanceTool.IsEnabled = CanEdit;
        AppearanceTool.IsChecked = AppearancePane.Visibility == Visibility.Visible;
        if (document is { } info) DeleteToolItem.IsEnabled = CanEdit && SelectedPages().Length < info.PageCount;
        FloatingControls.Visibility = hasDocument ? Visibility.Visible : Visibility.Collapsed;
        UpdateFloatingControls();
    }

    private void UpdateFloatingControls()
    {
        bool placing = signaturePlacement is not null;
        bool previewing = layoutPreview is not null;
        NavigationControls.Visibility = placing || previewing ? Visibility.Collapsed : Visibility.Visible;
        TaskControls.Visibility = placing || previewing ? Visibility.Visible : Visibility.Collapsed;
        TaskLabel.Text = placing ? "Position signature" : $"Previewing {appearanceTabs?.SelectedItem?.ToString()?.ToLowerInvariant()}";
        ApplyTask.Content = placing ? "Place Signature" : "Apply";
        ApplyTask.IsEnabled = CanEdit;
    }

    private void OnCancelTask(object sender, RoutedEventArgs args)
    {
        if (signaturePlacement is not null) CancelSignature();
        else CloseAppearance();
    }

    private async void OnApplyTask(object sender, RoutedEventArgs args)
    {
        if (signaturePlacement is not null) await PlaceSignatureAsync();
        else await ApplyAppearanceAsync();
    }

    private async Task ApplyAppearanceAsync()
    {
        if (layoutPreview is not { } tool || !await RunDocumentAsync(active => active.ApplyLayoutTool(tool))) return;
        CloseAppearance();
        ToolNotice("Applied — Ctrl+Z to undo");
        var notification = noticeVersion;
        await Task.Delay(TimeSpan.FromSeconds(4));
        if (!closed && notification == noticeVersion) RenderError.IsOpen = false;
    }

    private void OnPageActionsOpening(object sender, object args) =>
        DeleteToolItem.IsEnabled = document is { } info && SelectedPages().Length < info.PageCount;

    private void OnThumbnailContextRequested(UIElement sender, ContextRequestedEventArgs args)
    {
        var target = args.OriginalSource as DependencyObject;
        while (target is not null && target is not ListViewItem && target != Thumbnails)
            target = VisualTreeHelper.GetParent(target);
        if (target is not ListViewItem { Content: ThumbnailPage page } container) return;

        if (!Thumbnails.SelectedItems.Contains(page))
        {
            Thumbnails.SelectedItems.Clear();
            Thumbnails.SelectedItems.Add(page);
        }
        var menu = new MenuFlyout();
        void Add(string label, RoutedEventHandler action, bool enabled = true)
        {
            var item = new MenuFlyoutItem { Text = label, IsEnabled = CanEdit && enabled };
            item.Click += action;
            menu.Items.Add(item);
        }
        Add("Rotate Left", OnRotateLeft);
        Add("Rotate Right", OnRotateRight);
        Add("Delete Pages", OnDeletePages, SelectedPages().Length < document?.PageCount);
        menu.Items.Add(new MenuFlyoutSeparator());
        Add("Extract Pages…", OnExtract);
        Add("Insert PDF…", OnInsert);
        Add("Split After This Page…", async (_, _) => await SplitAfterAsync(page.Index),
            page.Index + 1 < document?.PageCount);
        var options = new FlyoutShowOptions { ShowMode = FlyoutShowMode.Transient };
        if (args.TryGetPosition(container, out var position)) options.Position = position;
        menu.ShowAt(container, options);
        args.Handled = true;
    }

    private void OnCancelAppearanceKey(object sender, Microsoft.UI.Xaml.Input.KeyRoutedEventArgs args)
    {
        if (!args.Handled && args.Key == VirtualKey.Escape && AppearancePane.Visibility == Visibility.Visible)
        {
            CloseAppearance();
            args.Handled = true;
        }
    }
}


