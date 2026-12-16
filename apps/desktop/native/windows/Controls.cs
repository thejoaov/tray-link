using System.Text.Json;
using Microsoft.UI;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Storage.Streams;

namespace TrayLink.Fluent;

internal sealed partial class SurfaceWindow
{
    private Dictionary<string, object> fields = new();
    private readonly Dictionary<string, TextBox> textBoxes = new();
    private InfoBar? notice;
    private ScrollViewer? scroll;
    private TitleBar? titleBar;
    private TextBlock? remoteHint;

    private Grid? windowRoot;
    private NavigationView? settingsNavigation;
    private string settingsPageId = "general";

    internal void Render(JsonElement model)
    {
        definition = model;
        window.Title = model.String("title");
        var nodes = model.Items("nodes");
        if (trayMenu)
        {
            var entries = new ListView { IsItemClickEnabled = true, SelectionMode = ListViewSelectionMode.None, Padding = new Thickness(4) };
            foreach (var node in nodes)
            {
                entries.Items.Add(new ListViewItem { Content = node.String("label"), Tag = node.Property("action"), IsEnabled = !node.Flag("disabled") });
            }
            entries.ItemClick += (_, args) =>
            {
                if (args.ClickedItem is ListViewItem { Tag: JsonElement action }) Perform(action);
            };
            window.Content = entries;
        }
        else if (id == "settings")
        {
            if (settingsEditor is null && !reorderingFavorites)
                UpdateSettingsNavigation(nodes);
        }
        else
        {
            SetWindowContent(BuildPage(nodes, scroll?.VerticalOffset ?? 0));
        }
    }

    private void SetWindowContent(FrameworkElement content)
    {
        if (windowRoot is null)
        {
            titleBar = new TitleBar();
            windowRoot = new Grid();
            windowRoot.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            windowRoot.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
            AddRow(windowRoot, titleBar, 0);
            window.Content = windowRoot;
            window.SetTitleBar(titleBar);
        }

        titleBar!.Title = window.Title;
        if (windowRoot.Children.Count > 1) windowRoot.Children.RemoveAt(1);
        AddRow(windowRoot, content, 1);
    }

    private void UpdateSettingsNavigation(JsonElement[] pages)
    {
        if (settingsNavigation is null)
        {
            settingsNavigation = new NavigationView
            {
                IsBackButtonVisible = NavigationViewBackButtonVisible.Collapsed,
                IsSettingsVisible = false,
                CompactModeThresholdWidth = 420,
                ExpandedModeThresholdWidth = 640,
                OpenPaneLength = 210,
                Margin = new Thickness(6, 8, 0, 0)
            };
            foreach (var page in pages)
            {
                var pageId = page.String("id");
                settingsNavigation.MenuItems.Add(new NavigationViewItem
                {
                    Tag = pageId,
                    Content = page.String("label"),
                    Icon = new FontIcon { Glyph = SettingsIcon(pageId) }
                });
            }
            settingsNavigation.SelectedItem = settingsNavigation.MenuItems[0];
            settingsNavigation.SelectionChanged += (_, args) =>
            {
                if (args.SelectedItem is NavigationViewItem { Tag: string selected } && selected != settingsPageId)
                {
                    settingsPageId = selected;
                    if (notice is not null) notice.IsOpen = false;
                    RenderSettingsPage(0);
                }
            };
            SetWindowContent(settingsNavigation);
        }
        else
        {
            for (int index = 0; index < pages.Length; index++)
                ((NavigationViewItem)settingsNavigation.MenuItems[index]).Content = pages[index].String("label");
            titleBar!.Title = window.Title;
        }
        RenderSettingsPage(scroll?.VerticalOffset ?? 0);
    }

    private void RenderSettingsPage(double offset)
    {
        var page = definition.Items("nodes").First(item => item.String("id") == settingsPageId);
        var nodes = page.Items("children");
        settingsNavigation!.Content = nodes.Length == 1 && nodes[0].String("kind") == "favoriteList"
            ? BuildFavorites(nodes[0])
            : BuildPage(nodes, offset, page.String("label"));
    }

    private static string SettingsIcon(string page) => page switch
    {
        "general" => "\uE713",
        "tools" => "\uE90F",
        "favorites" => "\uE734",
        "tags" => "\uE8EC",
        "cli" => "\uE756",
        "updates" => "\uE895",
        "backup" => "\uE8B7",
        "advanced" => "\uE9E9",
        _ => "\uE713",
    };

    private ScrollViewer BuildPage(JsonElement[] nodes, double offset, string? heading = null, bool inlineNotice = true)
    {
        var message = notice?.Message;
        var severity = notice?.Severity ?? InfoBarSeverity.Informational;
        var wasOpen = notice?.IsOpen ?? false;
        fields = new();
        textBoxes.Clear();
        notice = new InfoBar { IsOpen = wasOpen, Message = message ?? "", Severity = severity, IsClosable = true };

        var content = new StackPanel { Spacing = 10, Padding = new Thickness(24) };
        if (heading is not null)
        {
            var header = new TextBlock { Text = heading, FontWeight = FontWeights.SemiBold, FontSize = 27, Margin = new Thickness(0, 0, 0, 10) };
            AutomationProperties.SetHeadingLevel(header, AutomationHeadingLevel.Level1);
            content.Children.Add(header);
        }
        foreach (var node in nodes)
        {
            var control = Build(node);
            content.Children.Add(heading is not null && node.String("kind") is "toggle" or "picker"
                ? PreferenceRow(control, node.String("label"))
                : control);
        }
        if (inlineNotice) content.Children.Add(notice);
        var pageScroll = new ScrollViewer { Content = content, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled };
        if (offset != 0) pageScroll.Loaded += (_, _) => pageScroll.ChangeView(null, offset, null, true);
        scroll = pageScroll;
        return pageScroll;
    }

    internal void SetField(string key, string value)
    {
        fields[key] = value;
        if (textBoxes.TryGetValue(key, out var box)) box.Text = value;
    }

    internal void ShowMessage(string text, bool error)
    {
        if (notice is null) return;
        notice.Message = text;
        notice.Severity = error ? InfoBarSeverity.Error : InfoBarSeverity.Informational;
        notice.IsOpen = true;
        if (scroll is not null) scroll.ChangeView(null, scroll.ScrollableHeight, null);
    }

    private void Perform(JsonElement action)
    {
        if (action.ValueKind == JsonValueKind.Object)
        {
            if (notice is not null) notice.IsOpen = false;
            app.Post(settingsEditor is null ? id : editorDefinition.String("id"), action, fields);
            if (trayMenu) Dismiss();
        }
    }

    private FrameworkElement Build(JsonElement node)
    {
        string label = node.String("label");
        string key = node.String("key");
        var action = node.Property("action");
        var children = node.Items("children");
        FrameworkElement element;
        switch (node.String("kind"))
        {
            case "settingRow":
                element = BuildSettingRow(node);
                break;
            case "labeledField":
                var input = BuildField(node);
                input.Description = node.String("detail").Length == 0 ? node.String("example") : node.String("detail");
                element = input;
                break;
            case "disclosure":
                var content = new StackPanel { Spacing = 8 };
                foreach (var child in children) content.Children.Add(Build(child));
                element = new Expander { Header = label, Content = content, HorizontalAlignment = HorizontalAlignment.Stretch };
                break;
            case "swatches":
                element = BuildSwatches(node);
                break;
            case "section":
                var section = new StackPanel { Spacing = 8, Margin = new Thickness(0, 8, 0, 8) };
                section.Children.Add(new TextBlock { Text = label, FontWeight = FontWeights.SemiBold, FontSize = 18 });
                foreach (var child in children)
                {
                    var childControl = Build(child);
                    section.Children.Add(id == "settings" && settingsEditor is null &&
                        child.String("kind") is "toggle" or "picker"
                        ? PreferenceRow(childControl, child.String("label"))
                        : childControl);
                }
                element = section;
                break;
            case "row":
                var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
                foreach (var child in children) row.Children.Add(Build(child));
                element = row;
                break;
            case "field":
                element = BuildField(node);
                break;
            case "picker":
                string initial = node.String("value");
                fields[key] = initial;
                var combo = new ComboBox { Header = label, MinWidth = 220 };
                foreach (var option in node.Items("options"))
                {
                    var item = new ComboBoxItem { Content = option.String("label"), Tag = option.String("value") };
                    combo.Items.Add(item);
                    if (item.Tag is string tag && tag == initial) combo.SelectedItem = item;
                }
                combo.SelectionChanged += (_, _) =>
                {
                    if (combo.SelectedItem is ComboBoxItem { Tag: string chosen })
                    {
                        fields[key] = chosen;
                        if (key == "transport" && remoteHint is not null && textBoxes.TryGetValue("target", out var target))
                        {
                            string targetLabel = node.Property("targetLabels").String(chosen);
                            target.Header = targetLabel;
                            AutomationProperties.SetName(target, targetLabel);
                            remoteHint.Text = node.Property("targetHints").String(chosen);
                        }
                        Perform(action);
                    }
                };
                element = combo;
                break;
            case "color":
                var initialHex = node.String("value");
                fields[key] = initialHex;
                var color = new ColorPicker
                {
                    IsAlphaEnabled = false,
                    IsColorSpectrumVisible = true,
                    IsHexInputVisible = true
                };
                if (uint.TryParse(initialHex.TrimStart('#'), System.Globalization.NumberStyles.HexNumber, null, out var rgb))
                    color.Color = ColorHelper.FromArgb(255, (byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb);
                color.ColorChanged += (_, args) =>
                    fields[key] = $"#{args.NewColor.R:X2}{args.NewColor.G:X2}{args.NewColor.B:X2}";
                element = color;
                break;
            case "toggle":
                bool active = node.Flag("checked");
                fields[key] = active;
                var toggle = new ToggleSwitch { Header = label, IsOn = active };
                toggle.Toggled += (_, _) =>
                {
                    fields[key] = toggle.IsOn;
                    Perform(action);
                };
                element = toggle;
                break;
            case "menu":
                var flyout = new MenuFlyout();
                foreach (var child in children) flyout.Items.Add(MenuItem(child));
                element = new DropDownButton { Content = Label(node), Flyout = flyout };
                break;
            case "button":
                var button = new Button { Content = Label(node) };
                if (node.String("icon").Length != 0) button.Padding = new Thickness(8, 5, 8, 5);
                button.Click += (_, _) => Perform(action);
                element = button;
                break;
            case "remoteHint":
                remoteHint = new TextBlock { Text = label, TextWrapping = TextWrapping.WrapWholeWords };
                element = remoteHint;
                break;
            default:
                element = new TextBlock { Text = label, TextWrapping = TextWrapping.WrapWholeWords };
                break;
        }
        if (element is Control control) control.IsEnabled = !node.Flag("disabled");
        if (label.Length != 0)
        {
            AutomationProperties.SetName(element, label);
            if (node.String("icon").Length != 0) ToolTipService.SetToolTip(element, label);
        }
        return element;
    }

    private TextBox BuildField(JsonElement node)
    {
        string key = node.String("key");
        string value = node.String("value");
        fields[key] = value;
        var textbox = new TextBox { Text = value, Header = node.String("label") };
        textBoxes[key] = textbox;
        textbox.TextChanged += (_, _) =>
        {
            fields[key] = textbox.Text;
            Perform(node.Property("action"));
        };
        return textbox;
    }

    private static object Label(JsonElement node)
    {
        var artwork = node.String("artwork");
        if (artwork.Length != 0 && artwork.IndexOf(',') is int separator && separator >= 0)
        {
            var image = new Image { Width = 16, Height = 16, Stretch = Stretch.Uniform };
            _ = LoadArtwork(image, artwork[(separator + 1)..]);
            return image;
        }
        string glyph = node.String("icon") switch
        {
            "plus" => "\uE710", "terminal" => "\uE756", "editor" => "\uE943",
            "sparkles" => "\uE945", "folder" => "\uE8B7", "sort" => "\uE8CB",
            "group" => "\uE8FD", "star" => "\uE734", "star.fill" => "\uE735",
            "ellipsis" => "\uE712", _ => "",
        };
        return glyph.Length == 0 ? node.String("label") : new FontIcon { Glyph = glyph, FontSize = 14 };
    }

    private static async Task LoadArtwork(Image image, string base64)
    {
        try
        {
            using var stream = new InMemoryRandomAccessStream();
            using var writer = new DataWriter(stream);
            writer.WriteBytes(Convert.FromBase64String(base64));
            await writer.StoreAsync();
            writer.DetachStream();
            stream.Seek(0);
            var bitmap = new BitmapImage();
            await bitmap.SetSourceAsync(stream);
            image.Source = bitmap;
        }
        catch (FormatException) { }
        catch (System.Runtime.InteropServices.COMException) { }
    }

    private static Border PreferenceRow(FrameworkElement control, string label)
    {
        if (control is ComboBox picker) picker.Header = null;
        if (control is ToggleSwitch toggle) toggle.Header = null;
        var grid = new Grid { ColumnSpacing = 12 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.Children.Add(new TextBlock { Text = label, VerticalAlignment = VerticalAlignment.Center, TextWrapping = TextWrapping.Wrap });
        Grid.SetColumn(control, 1);
        grid.Children.Add(control);
        var card = new Border
        {
            Padding = new Thickness(12, 2, 12, 2),
            CornerRadius = new CornerRadius(6),
            MinHeight = 46,
            Child = grid,
        };
        if (Application.Current.Resources.TryGetValue("CardBackgroundFillColorDefaultBrush", out var brush))
            card.Background = brush as Brush;
        return card;
    }

    private MenuFlyoutItemBase MenuItem(JsonElement node)
    {
        string label = node.String("label");
        if (node.String("kind") == "menu")
        {
            var submenu = new MenuFlyoutSubItem { Text = label };
            foreach (var child in node.Items("children")) submenu.Items.Add(MenuItem(child));
            return submenu;
        }
        MenuFlyoutItem item = node.Flag("selected") ? new ToggleMenuFlyoutItem { IsChecked = true } : new MenuFlyoutItem();
        item.Text = label;
        item.Click += (_, _) => Perform(node.Property("action"));
        return item;
    }

    private static void AddRow(Grid grid, FrameworkElement control, int row)
    {
        Grid.SetRow(control, row);
        grid.Children.Add(control);
    }
}
