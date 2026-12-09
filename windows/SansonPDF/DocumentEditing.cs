using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Sanson.Core;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage.Pickers;
using Windows.System;
using WinRT.Interop;

namespace SansonPDF;

public sealed partial class MainWindow
{
    private SessionInfo? state;
    private bool busy;
    private bool allowClose;
    private bool closePending;
    private uint[]? draggedPages;
    private bool CanEdit => !closed && !busy && state?.Document.Encrypted == false;

    private static bool IsModifierDown(VirtualKey key) =>
        Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(key)
            .HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down);

    private void InstallState(SessionInfo next)
    {
        var previous = state;
        if (previous is null)
        {
            InstallDocument(next.Document);
        }
        else if (previous.Document.Id != next.Document.Id || previous.PageRevision != next.PageRevision)
        {
            signaturePlacement = null;
            var position = new ReadingPosition(Math.Min(currentPage, next.Document.PageCount - 1), pageCanvas!.Zoom);
            foreach (var request in thumbnailRequests.Values) request.Cancel();
            thumbnailRequests.Clear();
            thumbnails.Clear();
            thumbnailOrder.Clear();
            pageCanvas.Dispose();
            Thumbnails.ItemsSource = null;
            initializedView = false;
            if (Source is not null) preferences.Remember(Source, position);
            InstallDocument(next.Document);
        }
        else
        {
            document = next.Document;
            RefreshFormPages(previous, next);
        }

        state = next;
        Title = $"{Path.GetFileName(Source)}{(next.Document.Encrypted ? " (read-only)" : "")}" +
            $"{(next.Document.Dirty ? " •" : "")} — Sanson PDF";
        ChromeTitle.Text = $"{Path.GetFileName(Source)}{(next.Document.Dirty ? " •" : "")}";
        UpdateEditCommands();
        if (Source is { } source)
        {
            preferences.Remember(source, preferences.PositionFor(source) ?? new ReadingPosition(0, 0));
            app.RefreshRecentMenus();
        }
    }

    private void UpdateEditCommands()
    {
        SaveItem.IsEnabled = SaveAsItem.IsEnabled = PageMenu.IsEnabled = CanEdit;
        RevertItem.IsEnabled = CanEdit && state?.Document.Dirty == true;
        UndoItem.IsEnabled = CanEdit && state?.UndoLabel is not null;
        RedoItem.IsEnabled = CanEdit && state?.RedoLabel is not null;
        UndoItem.Text = state?.UndoLabel is { } undo ? $"Undo {undo}" : "Undo";
        RedoItem.Text = state?.RedoLabel is { } redo ? $"Redo {redo}" : "Redo";
        FlattenItem.IsEnabled = CanEdit && state?.Fields.Length > 0;
        SignaturesItem.IsEnabled = CanEdit;
        UpdateToolbar();
    }

    private async Task<bool> RunDocumentAsync(Func<DocumentSession, SessionInfo?> operation, bool fromForm = false)
    {
        if ((!fromForm && !await CommitFormEditsAsync()) || !CanEdit || session is not { } active)
            return false;
        busy = true;
        UpdateEditCommands();
        try
        {
            var result = await Task.Run(() => operation(active));
            if (!closed && result is not null) InstallState(result);
            return true;
        }
        catch (Exception error)
        {
            if (!closed) ShowRenderError(ErrorMessage(error));
            return false;
        }
        finally
        {
            busy = false;
            if (!closed) UpdateEditCommands();
        }
    }

    private uint[] SelectedPages() => Thumbnails.SelectedItems.Count == 0
        ? [currentPage]
        : Thumbnails.SelectedItems.Cast<ThumbnailPage>().Select(item => item.Index).Order().ToArray();

    private async void OnRotateLeft(object sender, RoutedEventArgs args) =>
        await ApplyAsync(new PageEdit.Rotate(SelectedPages(), -90));
    private async void OnRotateRight(object sender, RoutedEventArgs args) =>
        await ApplyAsync(new PageEdit.Rotate(SelectedPages(), 90));
    private async void OnDeletePages(object sender, RoutedEventArgs args)
    {
        var pages = SelectedPages();
        if (pages.Length >= document?.PageCount)
        {
            ShowRenderError("Keep at least one page in the document.");
            return;
        }
        await ApplyAsync(new PageEdit.Delete(pages));
    }
    private Task<bool> ApplyAsync(PageEdit edit) => RunDocumentAsync(active => active.Apply(edit));
    private async void OnUndo(object sender, RoutedEventArgs args) => await RunDocumentAsync(active => active.Undo());
    private async void OnRedo(object sender, RoutedEventArgs args) => await RunDocumentAsync(active => active.Redo());

    private void OnZoomKey(object sender, KeyRoutedEventArgs args)
    {
        const VirtualKey oemPlus = (VirtualKey)0xBB;
        const VirtualKey oemMinus = (VirtualKey)0xBD;
        if (args.Handled || pageCanvas is null || !IsModifierDown(VirtualKey.Control) ||
            args.Key is not (oemPlus or oemMinus)) return;
        args.Handled = true;
        pageCanvas.ZoomBy(args.Key == oemPlus ? 1.2f : 1 / 1.2f);
    }

    private async void OnEditKey(object sender, KeyRoutedEventArgs args)
    {
        if (args.Handled || !CanEdit || !IsModifierDown(VirtualKey.Control)) return;
        bool redo = args.Key == VirtualKey.Y || (args.Key == VirtualKey.Z && IsModifierDown(VirtualKey.Shift));
        if (args.Key is not (VirtualKey.Z or VirtualKey.Y) ||
            (redo ? state?.RedoLabel : state?.UndoLabel) is null) return;
        args.Handled = true;
        await RunDocumentAsync(active => redo ? active.Redo() : active.Undo());
    }

    private async void OnExtract(object sender, RoutedEventArgs args)
    {
        if (!CanEdit) return;
        var selected = SelectedPages();
        var input = new TextBox { Header = "Page range", Text = string.Join(", ", selected.Select(page => page + 1)) };
        if (!await ConfirmAsync("Extract Pages", input, "Continue")) return;
        try
        {
            var pages = PdfWorkspace.ParsePageRange(input.Text, document!.PageCount);
            string? path = await PickOutputAsync("Extracted Pages", "PDF", ".pdf");
            if (path is null || !CheckOutput(path)) return;
            await RunDocumentAsync(active => { active.Extract(pages, path); return null; });
        }
        catch (Exception error) { ShowRenderError(ErrorMessage(error)); }
    }

    private async void OnInsert(object sender, RoutedEventArgs args)
    {
        if (!CanEdit) return;
        uint index = currentPage + 1;
        string? path = await PickInputAsync(".pdf");
        if (path is not null) await ApplyAsync(new PageEdit.Merge(path, index));
    }

    private async Task<string?> PickInputAsync(params string[] extensions)
    {
        try
        {
            var picker = new FileOpenPicker();
            InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));
            foreach (string extension in extensions) picker.FileTypeFilter.Add(extension);
            return (await picker.PickSingleFileAsync())?.Path;
        }
        catch (Exception error) { ShowRenderError(ErrorMessage(error)); return null; }
    }

    private async Task<string?> PickOutputAsync(string name, string type, string extension)
    {
        try
        {
            var picker = new FileSavePicker { SuggestedFileName = name };
            InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));
            picker.FileTypeChoices.Add(type, [extension]);
            return (await picker.PickSaveFileAsync())?.Path;
        }
        catch (Exception error) { ShowRenderError(ErrorMessage(error)); return null; }
    }

    private async Task<bool> ConfirmAsync(string title, object content, string action) =>
        await ShowDialogAsync(new ContentDialog
        {
            Title = title, Content = content, PrimaryButtonText = action, CloseButtonText = "Cancel"
        }) == ContentDialogResult.Primary;

    private bool CheckOutput(string path)
    {
        if (Source is null || !Preferences.SamePath(path, Source)) return true;
        ShowRenderError("Choose an output file other than the open PDF.");
        return false;
    }

    private async Task<bool> SaveAsync(bool saveAs)
    {
        if (!CanEdit || Source is not { } source) return false;
        string? path = saveAs ? await PickOutputAsync(Path.GetFileNameWithoutExtension(source), "PDF", ".pdf") : source;
        if (path is null) return false;
        bool saved = await RunDocumentAsync(active => active.Save(path));
        if (!saved) return false;
        Source = path;
        InstallState(state!);
        if (saveAs)
        {
            preferences.Remember(path, new ReadingPosition(currentPage, pageCanvas!.Zoom));
            app.RefreshRecentMenus();
        }
        return true;
    }

    private async void OnSave(object sender, RoutedEventArgs args) => await SaveAsync(false);
    private async void OnSaveAs(object sender, RoutedEventArgs args) => await SaveAsync(true);

    private async void OnRevert(object sender, RoutedEventArgs args)
    {
        if (!await CommitFormEditsAsync() || !CanEdit || Source is not { } source ||
            !await ConfirmAsync("Revert to Saved", "Discard unsaved edits and undo history?", "Revert") || !CanEdit)
            return;
        busy = true;
        UpdateEditCommands();
        try
        {
            var replacement = await engine!.OpenSession(source, null);
            var previous = session;
            session = replacement;
            InstallState(replacement.Info());
            previous?.Dispose();
        }
        catch (Exception error) { ShowRenderError(ErrorMessage(error)); }
        finally { busy = false; UpdateEditCommands(); }
    }

    private async void OnClosing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        if (allowClose) return;
        if (!busy && state?.Document.Dirty != true && !HasPendingFormEdits) return;
        args.Cancel = true;
        if (closePending || (busy && !HasPendingFormEdits)) return;
        closePending = true;
        try
        {
            await Task.Yield();
            if (!await CommitFormEditsAsync()) return;
            if (state?.Document.Dirty == true)
            {
                var choice = await ShowDialogAsync(new ContentDialog
                {
                    Title = "Save changes?", Content = Path.GetFileName(Source),
                    PrimaryButtonText = "Save", SecondaryButtonText = "Don't Save", CloseButtonText = "Cancel"
                });
                if (choice == ContentDialogResult.None ||
                    (choice == ContentDialogResult.Primary && !await SaveAsync(false))) return;
            }
            allowClose = true;
            Close();
        }
        finally { closePending = false; }
    }

    private void OnDragPages(object sender, DragItemsStartingEventArgs args)
    {
        args.Cancel = !CanEdit;
        if (args.Cancel) return;
        draggedPages = args.Items.Cast<ThumbnailPage>().Select(item => item.Index).ToArray();
        args.Data.SetData("SansonPageOrder", "pages");
        args.Data.RequestedOperation = DataPackageOperation.Move;
    }

    private void OnPageDragOver(object sender, DragEventArgs args)
    {
        if (CanEdit && draggedPages is not null && args.DataView.Contains("SansonPageOrder"))
        {
            args.AcceptedOperation = DataPackageOperation.Move;
            args.Handled = true;
        }
    }

    private void OnDragPagesCompleted(ListViewBase sender, DragItemsCompletedEventArgs args) => draggedPages = null;

    private async void OnPageDrop(object sender, DragEventArgs args)
    {
        if (!CanEdit || draggedPages is not { } pages || !args.DataView.Contains("SansonPageOrder")) return;
        args.Handled = true;
        draggedPages = null;
        var target = args.OriginalSource as DependencyObject;
        while (target is not null && target is not ListViewItem && target != Thumbnails)
            target = VisualTreeHelper.GetParent(target);
        uint index = (target as ListViewItem)?.Content is ThumbnailPage item
            ? item.Index + (args.GetPosition((ListViewItem)target).Y > ((ListViewItem)target).ActualHeight / 2 ? 1u : 0u)
            : document!.PageCount;
        var order = PdfWorkspace.PageOrderAfterDrop(document!.PageCount, pages, index);
        if (order is not null) await ApplyAsync(new PageEdit.Reorder(order));
    }
}
