using System.Globalization;
using System.Text.Json;
using Microsoft.UI;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.System;

namespace TrayLink.Fluent;

internal sealed partial class SurfaceWindow
{
    private ContentDialog? settingsEditor;
    private JsonElement editorDefinition;
    private bool reorderingFavorites;

    internal bool Edits(string surface) => settingsEditor is not null && editorDefinition.String("id") == surface;

    internal void ShowSettingsEditor(JsonElement model)
    {
        if (settingsEditor is not null && !Edits(model.String("id"))) return;
        bool firstPresentation = settingsEditor is null;
        if (firstPresentation)
        {
            if (settingsNavigation?.XamlRoot is not { } root) return;
            settingsEditor = new ContentDialog { XamlRoot = root };
            settingsEditor.PrimaryButtonClick += (_, args) =>
            {
                args.Cancel = true;
                Perform(editorDefinition.Property("primary").Property("action"));
            };
            settingsEditor.Closing += (_, args) =>
            {
                if (settingsEditor is null) return;
                args.Cancel = true;
                Perform(editorDefinition.Property("close"));
            };
        }

        editorDefinition = model;
        notice = null;
        var dialog = settingsEditor!;
        dialog.Title = model.String("title");
        dialog.PrimaryButtonText = model.Property("primary").String("label");
        dialog.IsPrimaryButtonEnabled = !model.Property("primary").Flag("disabled");
        dialog.CloseButtonText = model.Property("cancel").String("label");
        dialog.DefaultButton = dialog.PrimaryButtonText.Length == 0 ? ContentDialogButton.Close : ContentDialogButton.Primary;
        var content = BuildPage(model.Items("nodes"), 0, inlineNotice: false);
        scroll = null;
        var body = new Grid { MinWidth = 340, MaxHeight = 470 };
        body.RowDefinitions.Add(new RowDefinition());
        body.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        AddRow(body, content, 0);
        if (notice is not null) AddRow(body, notice, 1);
        dialog.Content = body;
        if (firstPresentation) _ = dialog.ShowAsync();
    }

    internal void CloseSettingsEditor(string surface)
    {
        if (!Edits(surface)) return;
        var dialog = settingsEditor;
        settingsEditor = null;
        dialog!.Hide();
        notice = null;
        UpdateSettingsNavigation(definition.Items("nodes"));
    }

    private Grid BuildFavorites(JsonElement model)
    {
        notice = new InfoBar
        {
            IsOpen = notice?.IsOpen ?? false, Message = notice?.Message ?? "",
            Severity = notice?.Severity ?? InfoBarSeverity.Informational, IsClosable = true
        };
        scroll = null;
        fields = new();
        var grid = new Grid { Padding = new Thickness(24), RowSpacing = 10 };
        grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

        var items = model.Items("items");
        var heading = new StackPanel { Spacing = 6 };
        var title = new TextBlock { Text = model.String("label"), FontSize = 27, FontWeight = FontWeights.SemiBold };
        AutomationProperties.SetHeadingLevel(title, AutomationHeadingLevel.Level1);
        heading.Children.Add(title);
        if (items.Length > 1)
            heading.Children.Add(new TextBlock { Text = model.String("hint"), TextWrapping = TextWrapping.Wrap });
        AddRow(grid, heading, 0);

        if (items.Length == 0)
        {
            AddRow(grid, new TextBlock { Text = model.String("empty"), TextWrapping = TextWrapping.Wrap }, 1);
        }
        else
        {
            var list = new ListView
            {
                SelectionMode = ListViewSelectionMode.None
            };
            ListViewItem? source = null;
            ListViewItem? target = null;
            bool afterTarget = false;
            double startY = 0;
            AutomationProperties.SetName(list, model.String("label"));
            for (int index = 0; index < items.Length; index++)
            {
                var data = items[index];
                var itemId = data.String("id");
                var remove = ActionButton(model.String("remove"), "favoriteRemove", new { id = itemId });
                remove.Content = new FontIcon { Glyph = "\uE735", FontSize = 14 };
                ToolTipService.SetToolTip(remove, model.String("remove"));

                var content = SettingRow(data.String("name"), data.String("path"), [remove], items.Length > 1);
                var row = new ListViewItem
                {
                    Tag = itemId,
                    Content = content,
                    HorizontalContentAlignment = HorizontalAlignment.Stretch,
                };
                var dragArea = (FrameworkElement)content.Children[0];
                if (items.Length > 1)
                {
                    dragArea.PointerPressed += (_, args) =>
                    {
                        var pointer = args.GetCurrentPoint(list);
                        if (source is not null || !pointer.Properties.IsLeftButtonPressed ||
                            !dragArea.CapturePointer(args.Pointer)) return;
                        source = row;
                        startY = pointer.Position.Y;
                        reorderingFavorites = true;
                        args.Handled = true;
                    };
                    void ShowDestination(double y)
                    {
                        if (target is not null) target.BorderThickness = new Thickness(0);
                        target = null;
                        if (Math.Abs(y - startY) < 5) return;
                        foreach (ListViewItem other in list.Items)
                        {
                            if (other == source || other.ActualHeight == 0) continue;
                            double top = other.TransformToVisual(list).TransformPoint(new Windows.Foundation.Point()).Y;
                            if (y < top || y > top + other.ActualHeight) continue;
                            target = other;
                            afterTarget = y >= top + other.ActualHeight / 2;
                            if (Application.Current.Resources.TryGetValue("AccentFillColorDefaultBrush", out var accent))
                                target.BorderBrush = accent as Brush;
                            target.BorderThickness = afterTarget ? new Thickness(0, 0, 0, 2) : new Thickness(0, 2, 0, 0);
                            break;
                        }
                    }
                    dragArea.PointerMoved += (_, args) =>
                    {
                        var pointer = args.GetCurrentPoint(list);
                        if (source != row || !pointer.Properties.IsLeftButtonPressed) return;
                        ShowDestination(pointer.Position.Y);
                        args.Handled = true;
                    };
                    void ClearDrag()
                    {
                        if (source != row) return;
                        if (target is not null) target.BorderThickness = new Thickness(0);
                        source = target = null;
                        reorderingFavorites = false;
                        UpdateSettingsNavigation(definition.Items("nodes"));
                    }
                    dragArea.PointerReleased += (_, args) =>
                    {
                        if (source != row) return;
                        ShowDestination(args.GetCurrentPoint(list).Position.Y);
                        var destination = target;
                        ClearDrag();
                        dragArea.ReleasePointerCapture(args.Pointer);
                        args.Handled = true;
                        if (destination is null) return;
                        var order = items.Select(item => item.String("id")).ToList();
                        order.Remove(itemId);
                        int targetIndex = order.IndexOf((string)destination.Tag);
                        order.Insert(targetIndex + (afterTarget ? 1 : 0), itemId);
                        Perform(Action("favoriteReorder", order));
                    };
                    dragArea.PointerCaptureLost += (_, _) => ClearDrag();
                    dragArea.PointerCanceled += (_, _) => ClearDrag();
                }
                AutomationProperties.SetName(row, data.String("name"));
                ToolTipService.SetToolTip(row, data.String("path"));
                var flyout = new MenuFlyout();
                foreach (var (offset, key) in new[] { (-1, "up"), (1, "down") })
                {
                    var menu = new MenuFlyoutItem
                    {
                        Text = model.String(key),
                        IsEnabled = index + offset >= 0 && index + offset < items.Length
                    };
                    menu.Click += (_, _) => Perform(Action("favoriteMove", new { id = itemId, offset }));
                    flyout.Items.Add(menu);
                    if (menu.IsEnabled)
                    {
                        var accelerator = new KeyboardAccelerator
                        {
                            Key = offset < 0 ? VirtualKey.Up : VirtualKey.Down,
                            Modifiers = VirtualKeyModifiers.Menu,
                            ScopeOwner = row
                        };
                        accelerator.Invoked += (_, args) =>
                        {
                            args.Handled = true;
                            Perform(Action("favoriteMove", new { id = itemId, offset }));
                        };
                        row.KeyboardAccelerators.Add(accelerator);
                    }
                }
                row.ContextFlyout = flyout;
                list.Items.Add(row);
            }
            AddRow(grid, list, 1);
        }

        var footer = new StackPanel { Spacing = 8 };
        footer.Children.Add(notice);
        if (model.Flag("changed"))
        {
            var buttons = new StackPanel
            {
                Orientation = Orientation.Horizontal, Spacing = 8, HorizontalAlignment = HorizontalAlignment.Right
            };
            buttons.Children.Add(ActionButton(model.String("discard"), "discardFavorites", null));
            var save = ActionButton(model.String("save"), "saveFavorites", null);
            if (Application.Current.Resources.TryGetValue("AccentButtonStyle", out var style)) save.Style = style as Style;
            buttons.Children.Add(save);
            footer.Children.Add(buttons);
        }
        AddRow(grid, footer, 2);
        return grid;
    }

    private Button ActionButton(string label, string scope, object? payload)
    {
        var button = new Button { Content = label };
        AutomationProperties.SetName(button, label);
        button.Click += (_, _) => Perform(Action(scope, payload));
        return button;
    }

    private static JsonElement Action(string scope, object? payload) => JsonSerializer.SerializeToElement(new { scope, payload });

    private FrameworkElement BuildSettingRow(JsonElement node)
    {
        var buttons = node.Items("children").Select(Build).ToList();
        var menu = node.Property("menu");
        if (menu.ValueKind == JsonValueKind.Object)
        {
            var flyout = new MenuFlyout();
            flyout.Items.Add(MenuItem(menu));
            var more = new DropDownButton { Content = new FontIcon { Glyph = "\uE712" }, Flyout = flyout };
            AutomationProperties.SetName(more, node.String("menuLabel"));
            buttons.Add(more);
        }

        var textAndActions = SettingRow(node.String("label"), node.String("detail"), buttons);
        if (ParseColor(node.String("color")) is { } color)
        {
            var row = new Grid { ColumnSpacing = 8 };
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            row.Children.Add(new Ellipse { Fill = new SolidColorBrush(color), Width = 12, Height = 12 });
            Grid.SetColumn(textAndActions, 1);
            row.Children.Add(textAndActions);
            return DecorateSetting(row);
        }
        return DecorateSetting(textAndActions);
    }

    private static Grid SettingRow(string label, string detail, IEnumerable<FrameworkElement> actions, bool dragHandle = false)
    {
        var row = new Grid { ColumnSpacing = 12 };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var text = new StackPanel { Spacing = 3, VerticalAlignment = VerticalAlignment.Center };
        text.Children.Add(new TextBlock { Text = label, TextWrapping = TextWrapping.Wrap, FontWeight = FontWeights.SemiBold });
        if (detail.Length != 0)
        {
            var description = new TextBlock { Text = detail, TextWrapping = TextWrapping.Wrap, FontSize = 13 };
            if (Application.Current.Resources.TryGetValue("TextFillColorSecondaryBrush", out var brush))
                description.Foreground = brush as Brush;
            text.Children.Add(description);
        }
        if (dragHandle)
        {
            var name = new Grid { ColumnSpacing = 8, Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent) };
            name.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            name.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            var grip = new FontIcon { Glyph = "\uE76F", FontSize = 12 };
            AutomationProperties.SetAccessibilityView(grip, AccessibilityView.Raw);
            name.Children.Add(grip);
            Grid.SetColumn(text, 1);
            name.Children.Add(text);
            row.Children.Add(name);
        }
        else
        {
            row.Children.Add(text);
        }
        var buttons = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6, VerticalAlignment = VerticalAlignment.Center };
        foreach (var action in actions) buttons.Children.Add(action);
        Grid.SetColumn(buttons, 1);
        row.Children.Add(buttons);
        return row;
    }

    private static Border DecorateSetting(FrameworkElement content)
    {
        var card = new Border { Padding = new Thickness(12, 8, 12, 8), CornerRadius = new CornerRadius(6), MinHeight = 48, Child = content };
        if (Application.Current.Resources.TryGetValue("CardBackgroundFillColorDefaultBrush", out var brush))
            card.Background = brush as Brush;
        return card;
    }

    private StackPanel BuildSwatches(JsonElement node)
    {
        string key = node.String("key");
        fields[key] = node.String("value");
        var swatches = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 };
        AutomationProperties.SetName(swatches, node.String("groupLabel"));
        var choices = new List<(ToggleButton Button, string Color)>();
        var picker = new ColorPicker { IsAlphaEnabled = false, IsHexInputVisible = true };
        var custom = new Button { Content = node.String("label"), Flyout = new Flyout { Content = picker } };
        bool updating = false;
        void Update(string hex)
        {
            if (updating) return;
            updating = true;
            fields[key] = hex;
            foreach (var choice in choices)
                choice.Button.IsChecked = hex.Equals(choice.Color, StringComparison.OrdinalIgnoreCase);
            if (ParseColor(hex) is { } color) picker.Color = color;
            updating = false;
        }
        foreach (var item in node.Items("presets"))
        {
            var hex = item.GetString()!;
            var circle = new Ellipse { Width = 19, Height = 19, Fill = new SolidColorBrush(ParseColor(hex)!.Value) };
            var button = new ToggleButton { Content = circle, Padding = new Thickness(5), CornerRadius = new CornerRadius(18) };
            AutomationProperties.SetName(button, hex);
            ToolTipService.SetToolTip(button, hex);
            button.Click += (_, _) => Update(hex);
            choices.Add((button, hex));
            swatches.Children.Add(button);
        }
        picker.ColorChanged += (_, args) => Update($"#{args.NewColor.R:X2}{args.NewColor.G:X2}{args.NewColor.B:X2}");
        var display = node.String("displayColor");
        Update(display.Length == 0 ? node.String("value") : display);
        fields[key] = node.String("value");
        var block = new StackPanel { Spacing = 8 };
        block.Children.Add(swatches);
        block.Children.Add(custom);
        return block;
    }

    private static global::Windows.UI.Color? ParseColor(string hex)
    {
        if (hex.Length != 7 || hex[0] != '#' ||
            !uint.TryParse(hex.AsSpan(1), NumberStyles.HexNumber, CultureInfo.InvariantCulture, out var rgb)) return null;
        return ColorHelper.FromArgb(255, (byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb);
    }
}
