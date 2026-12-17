using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Sanson.Core;
using Windows.System;

namespace SansonPDF;

public sealed partial class MainWindow
{
    private readonly Dictionary<FieldId, Action> pendingText = [];
    private readonly Queue<(FieldId Id, FieldValue Value)> fieldEdits = [];
    private Task<bool>? formWork;
    private bool HasPendingFormEdits => pendingText.Count != 0 || formWork is not null;
    private bool highlightFields = true;
    private FieldId? fieldToFocus;

    private FrameworkElement? BuildPageOverlay(uint page)
    {
        var layer = new Grid();
        var forms = new Canvas();
        foreach (var field in state?.Fields.Where(field => field.Id.PageIndex == page) ?? [])
        {
            if (field.ReadOnly || state?.Document.Encrypted != false) continue;
            var control = CreateField(field);
            if (control is null) continue;
            var bounds = field.Bounds;
            double width = Math.Max(1, bounds.Right - bounds.Left);
            double height = Math.Max(1, bounds.Bottom - bounds.Top);
            bool toggle = field.Kind is FormFieldKind.RadioButton or FormFieldKind.Checkbox;
            // Check boxes and radios must fit inside their PDF widget box, which is
            // often smaller than a stock WinUI control.
            control.Width = toggle ? Math.Min(width, 16) : width;
            control.Height = toggle ? Math.Min(height, 16) : height;
            control.MinWidth = control.MinHeight = 0;
            control.Padding = toggle ? new Thickness(0) : new Thickness(4, 0, 4, 0);
            bool frame = field.Kind is FormFieldKind.Text or FormFieldKind.ComboBox or FormFieldKind.ListBox;
            control.BorderThickness = new Thickness(frame ? 1 : 0);
            if (frame)
                control.BorderBrush = highlightFields
                    ? new SolidColorBrush(Microsoft.UI.Colors.DodgerBlue)
                    : new SolidColorBrush(Microsoft.UI.ColorHelper.FromArgb(0x40, 0x20, 0x20, 0x20));
            // PDF pages are white, so render the field chrome light in dark windows.
            control.RequestedTheme = ElementTheme.Light;
            control.FontSize = Math.Clamp(height * 0.5, 9, 16);
            control.Tag = field.Id;
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(control, field.Name);
            Canvas.SetLeft(control, bounds.Left);
            Canvas.SetTop(control, bounds.Top);
            forms.Children.Add(control);
        }
        if (forms.Children.Count != 0) layer.Children.Add(forms);
        if (BuildSignaturePlacement(page) is { } signature) layer.Children.Add(signature);
        return layer.Children.Count == 0 ? null : layer;
    }

    private static readonly SolidColorBrush FieldPaper = new(Microsoft.UI.Colors.White);
    private static readonly SolidColorBrush FieldInk =
        new(Microsoft.UI.ColorHelper.FromArgb(0xFF, 0x1A, 0x1A, 0x1A));
    private static readonly SolidColorBrush FieldAccent =
        new(Microsoft.UI.ColorHelper.FromArgb(0xFF, 0x00, 0x67, 0xC0));
    private static readonly SolidColorBrush FieldOutline =
        new(Microsoft.UI.ColorHelper.FromArgb(0x8C, 0x40, 0x40, 0x40));

    private Control? CreateField(FormField field)
    {
        switch (field.Kind)
        {
            case FormFieldKind.Text when field.Password:
                var password = new PasswordBox
                {
                    Password = field.Value, Background = FieldPaper, Foreground = FieldInk,
                    BorderThickness = new Thickness(0), VerticalContentAlignment = VerticalAlignment.Center
                };
                TrackText(field, password, () => password.Password, callback => password.PasswordChanged += callback);
                return password;
            case FormFieldKind.Text:
                var text = new TextBox
                {
                    Text = field.Value, AcceptsReturn = field.Multiline,
                    Background = FieldPaper, Foreground = FieldInk,
                    VerticalContentAlignment = VerticalAlignment.Center
                };
                TrackText(field, text, () => text.Text, callback => text.TextChanged += (_, _) => callback(text, new RoutedEventArgs()));
                return text;
            case FormFieldKind.Checkbox:
            case FormFieldKind.RadioButton:
                return CreateToggle(field);
            case FormFieldKind.ComboBox:
            case FormFieldKind.ListBox:
                if (field.Options.Length == 0) return null;
                SelectorSetup(field, out var selector);
                return selector;
            default:
                return null;
        }
    }

    /// <summary>
    /// A small painted check box or radio button. Stock WinUI toggles clip at the
    /// compact sizes that PDF widgets use, so the mark is drawn with a border.
    /// </summary>
    private Control CreateToggle(FormField field)
    {
        bool radio = field.Kind == FormFieldKind.RadioButton;
        var mark = new TextBlock
        {
            Text = radio ? "\u25CF" : "\u2713",
            FontSize = 10,
            Foreground = new SolidColorBrush(Microsoft.UI.Colors.White),
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
            Visibility = field.Checked ? Visibility.Visible : Visibility.Collapsed
        };
        var box = new Border
        {
            Width = 15, Height = 15,
            CornerRadius = new CornerRadius(radio ? 7.5 : 3),
            BorderThickness = new Thickness(1),
            BorderBrush = FieldOutline,
            Background = FieldPaper,
            Child = mark,
            HorizontalAlignment = HorizontalAlignment.Left,
            VerticalAlignment = VerticalAlignment.Center
        };
        var button = new Button
        {
            Content = box,
            Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent),
            BorderThickness = new Thickness(0), Padding = new Thickness(0),
            MinWidth = 0, MinHeight = 0
        };
        void Show(bool on)
        {
            box.Background = on ? FieldAccent : FieldPaper;
            mark.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
        }
        Show(field.Checked);
        button.Click += (_, _) =>
        {
            bool on = radio || box.Background != FieldAccent;
            Show(on);
            QueueField(field.Id, new FieldValue.Checked(on));
        };
        return button;
    }
    private void SelectorSetup(FormField field, out Microsoft.UI.Xaml.Controls.Primitives.Selector selector)
    {
        // PDF list boxes can hold long lists on one page. A combo box keeps the
        // overlay compact and matches the other choice controls.
        var choice = (Microsoft.UI.Xaml.Controls.Primitives.Selector)new ComboBox
        {
            Background = FieldPaper,
            Foreground = FieldInk,
            VerticalContentAlignment = VerticalAlignment.Center
        };
        choice.ItemsSource = field.Options.Select(option => (object)option.Label).ToList();
        choice.SelectedIndex = Array.FindIndex(field.Options, option => option.Selected);
        choice.SelectionChanged += (_, _) =>
        {
            if (choice.SelectedIndex >= 0) QueueField(field.Id, new FieldValue.Selected((uint)choice.SelectedIndex));
        };
        selector = choice;
    }

    private void TrackText(FormField field, Control control, Func<string> read, Action<RoutedEventHandler> subscribe)
    {
        string last = field.Value;
        void Commit()
        {
            pendingText.Remove(field.Id);
            string value = read();
            if (value == last) return;
            last = value;
            QueueField(field.Id, new FieldValue.Text(value));
        }
        subscribe((_, _) => pendingText[field.Id] = Commit);
        control.LostFocus += (_, _) => Commit();
        control.Unloaded += (_, _) =>
        {
            if (pendingText.ContainsKey(field.Id) && !closed) Commit();
        };
    }

    private void QueueField(FieldId id, FieldValue value)
    {
        if (closed || state?.Document.Encrypted != false || (busy && formWork is null)) return;
        fieldEdits.Enqueue((id, value));
        formWork ??= DrainFormEditsAsync();
    }

    private async Task<bool> DrainFormEditsAsync()
    {
        await Task.Yield();
        bool success = true;
        try
        {
            while (fieldEdits.TryDequeue(out var edit) && !closed)
            {
                bool applied = await RunDocumentAsync(active => active.SetField(edit.Id, edit.Value), fromForm: true);
                if (!applied)
                {
                    success = false;
                    pageCanvas?.RefreshOverlay(edit.Id.PageIndex);
                }
            }
            return success;
        }
        finally { formWork = null; }
    }

    private async Task<bool> CommitFormEditsAsync()
    {
        foreach (var commit in pendingText.Values.ToArray()) commit();
        return formWork is not { } work || await work;
    }

    private void RefreshFormPages(SessionInfo previous, SessionInfo next)
    {
        if (previous.Revision == next.Revision) return;
        var before = previous.Fields.ToLookup(field => field.Id.PageIndex);
        var after = next.Fields.ToLookup(field => field.Id.PageIndex);
        foreach (uint page in before.Select(group => group.Key).Union(after.Select(group => group.Key)))
        {
            if (before[page].Select(FieldAppearance).SequenceEqual(after[page].Select(FieldAppearance))) continue;
            thumbnails.Remove(page);
            thumbnailOrder.Remove(page);
            if (Thumbnails.ContainerFromIndex((int)page) is ListViewItem container &&
                container.ContentTemplateRoot is StackPanel panel && panel.Children[0] is Image image)
                _ = LoadThumbnailAsync(container, image, page);
            pageCanvas?.InvalidatePage(page);
            // Avoid replacing the live control during a field edit. Undo and other
            // commands refresh it from the session snapshot.
            if (formWork is null) pageCanvas?.RefreshOverlay(page);
        }
    }

    private static (FieldId Id, string Value, bool Checked, string Choices) FieldAppearance(FormField field) =>
        (field.Id, field.Value, field.Checked, string.Concat(field.Options.Select(option => option.Selected ? '1' : '0')));

    private void OnFormKey(object sender, KeyRoutedEventArgs args)
    {
        if (args.Key != VirtualKey.Tab || IsModifierDown(VirtualKey.Control) || IsModifierDown(VirtualKey.Menu) ||
            state is not { Document.Encrypted: false } info || pageCanvas is null)
            return;
        var focused = FocusManager.GetFocusedElement(Root.XamlRoot) as DependencyObject;
        while (focused is not null && focused is not Control { Tag: FieldId } && focused != Root)
            focused = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetParent(focused);
        if (focused is not Control { Tag: FieldId id }) return;
        var fields = info.Fields.Where(field => !field.ReadOnly && (field.Kind is FormFieldKind.Text
            or FormFieldKind.Checkbox or FormFieldKind.RadioButton ||
            (field.Kind is FormFieldKind.ComboBox or FormFieldKind.ListBox && field.Options.Length > 0)))
            .OrderBy(field => field.Id.PageIndex).ThenBy(field => field.Bounds.Top).ThenBy(field => field.Bounds.Left)
            .ToArray();
        int index = Array.FindIndex(fields, field => field.Id == id);
        int next = index + (IsModifierDown(VirtualKey.Shift) ? -1 : 1);
        if (index < 0 || next < 0 || next >= fields.Length) return;
        args.Handled = true;
        var target = fields[next];
        if (pageCanvas.FocusField(target.Id)) return;
        fieldToFocus = target.Id;
        pageCanvas.GoToField(target);
    }

    private void FocusPendingField()
    {
        if (fieldToFocus is { } id && pageCanvas?.FocusField(id) == true)
            fieldToFocus = null;
    }

    private async void OnHighlightFields(object sender, RoutedEventArgs args)
    {
        if (!await CommitFormEditsAsync()) return;
        try
        {
            preferences.UpdateSettings(preferences.Settings with { HighlightFields = HighlightFieldsItem.IsChecked });
            ApplyViewerSettings();
        }
        catch (Exception error)
        {
            HighlightFieldsItem.IsChecked = highlightFields;
            ShowRenderError(ErrorMessage(error));
        }
    }

    private async void OnFlatten(object sender, RoutedEventArgs args)
    {
        if (!await ConfirmAsync("Flatten Form", "Make form fields part of the page? You can undo this change.", "Flatten"))
            return;
        await RunDocumentAsync(active => active.FlattenForms());
    }
}
