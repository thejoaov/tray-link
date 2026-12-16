using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Controls;
using Windows.Graphics;

namespace TrayLink.Fluent;

internal static class Program
{
    [STAThread]
    private static void Main()
    {
        WinRT.ComWrappersSupport.InitializeComWrappers();
        Application.Start(initialization =>
        {
            var queue = DispatcherQueue.GetForCurrentThread();
            SynchronizationContext.SetSynchronizationContext(new DispatcherQueueSynchronizationContext(queue));
            _ = new DesktopApp(queue);
        });
    }
}

public sealed partial class DesktopApp : Application
{
    private readonly Dictionary<string, SurfaceWindow> windows = new();
    private readonly DispatcherQueue queue;
    private readonly StreamWriter output = new(Console.OpenStandardOutput(), new UTF8Encoding(false)) { AutoFlush = true };

    internal DesktopApp(DispatcherQueue queue)
    {
        this.queue = queue;
        UnhandledException += (_, error) => Console.Error.WriteLine(error.Exception);
        InitializeComponent();
    }

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        _ = Task.Run(ReadMessages);
    }

    private async Task ReadMessages()
    {
        using var reader = new StreamReader(Console.OpenStandardInput(), Encoding.UTF8);
        while (await reader.ReadLineAsync() is { } line)
        {
            using var json = JsonDocument.Parse(line);
            var message = json.RootElement.Clone();
            if (!queue.TryEnqueue(() => Receive(message))) break;
        }
        queue.TryEnqueue(Exit);
    }

    internal void Post(string surface, JsonElement action, Dictionary<string, object> fields)
    {
        output.WriteLine(JsonSerializer.Serialize(new { surface, action, fields }));
    }

    private void Receive(JsonElement message)
    {
        var id = message.String("id");
        switch (message.String("kind"))
        {
            case "settingsEditor":
                if (windows.TryGetValue("settings", out var parent))
                    parent.ShowSettingsEditor(message.Property("surface"));
                break;
            case "show":
            case "update":
                var definition = message.Property("surface");
                id = definition.String("id");
                if (!windows.TryGetValue(id, out var surface))
                {
                    if (message.String("kind") == "update") break;
                    surface = new SurfaceWindow(this, id, () => windows.Remove(id));
                    windows[id] = surface;
                }
                surface.Render(definition);
                if (message.String("kind") != "update")
                    surface.Present(message.Property("anchor"));
                break;
            case "close":
                if (windows.TryGetValue(id, out var close)) close.Dismiss(notify: false);
                else if (windows.TryGetValue("settings", out var owner)) owner.CloseSettingsEditor(id);
                break;
            case "field":
                if (windows.TryGetValue(id, out var field)) field.SetField(message.String("key"), message.String("value"));
                else if (windows.TryGetValue("settings", out var fieldOwner) && fieldOwner.Edits(id))
                    fieldOwner.SetField(message.String("key"), message.String("value"));
                break;
            case "message":
                if (windows.TryGetValue(id, out var notice)) notice.ShowMessage(message.String("message"), message.Flag("error"));
                else if (windows.TryGetValue("settings", out var messageOwner) && messageOwner.Edits(id))
                    messageOwner.ShowMessage(message.String("message"), message.Flag("error"));
                break;
        }
    }
}

internal static class Payload
{
    internal static JsonElement Property(this JsonElement node, string name) =>
        node.ValueKind == JsonValueKind.Object && node.TryGetProperty(name, out var value) ? value : default;

    internal static string String(this JsonElement node, string name) =>
        node.Property(name) is { ValueKind: JsonValueKind.String } value ? value.GetString() ?? "" : "";

    internal static bool Flag(this JsonElement node, string name) => node.Property(name).ValueKind == JsonValueKind.True;

    internal static int Integer(this JsonElement node, string name) =>
        node.Property(name) is { ValueKind: JsonValueKind.Number } value && value.TryGetInt32(out var number) ? number : 0;

    internal static JsonElement[] Items(this JsonElement node, string name) =>
        node.Property(name) is { ValueKind: JsonValueKind.Array } value ? value.EnumerateArray().ToArray() : [];
}

internal sealed partial class SurfaceWindow
{
    private readonly DesktopApp app;
    private readonly string id;
    private readonly Window window = new();
    private readonly nint hwnd;
    private readonly bool trayMenu;
    private bool notifyClose = true;
    private JsonElement definition;

    internal SurfaceWindow(DesktopApp app, string id, Action onClosed)
    {
        this.app = app;
        this.id = id;
        trayMenu = id == "tray-menu";
        hwnd = WinRT.Interop.WindowNative.GetWindowHandle(window);
        if (trayMenu)
        {
            window.AppWindow.IsShownInSwitchers = false;
            if (window.AppWindow.Presenter is OverlappedPresenter presenter)
            {
                presenter.SetBorderAndTitleBar(false, false);
                presenter.IsResizable = false;
                presenter.IsMinimizable = false;
                presenter.IsMaximizable = false;
                presenter.IsAlwaysOnTop = true;
            }
            window.SystemBackdrop = new DesktopAcrylicBackdrop();
            window.Activated += (_, args) =>
            {
                if (args.WindowActivationState != WindowActivationState.Deactivated || !window.AppWindow.IsVisible) return;
                window.AppWindow.Hide();
            };
        }
        else
        {
            window.SystemBackdrop = new MicaBackdrop();
            window.ExtendsContentIntoTitleBar = true;
        }
        window.Closed += (_, _) =>
        {
            onClosed();
            if (notifyClose && definition.Property("close").ValueKind == JsonValueKind.Object)
                Perform(definition.Property("close"));
        };
    }

    internal void Dismiss(bool notify = true)
    {
        if (trayMenu) window.AppWindow.Hide();
        else
        {
            notifyClose = notify;
            window.Close();
        }
    }

    internal void Present(JsonElement anchor)
    {
        if (trayMenu)
        {
            GetCursorPos(out var cursor);
            var trayAnchor = anchor.ValueKind == JsonValueKind.Object
                ? new RectInt32(anchor.Integer("x"), anchor.Integer("y"), anchor.Integer("width"), anchor.Integer("height"))
                : new RectInt32(cursor.X, cursor.Y, 1, 1);
            var display = DisplayArea.GetFromPoint(new PointInt32(trayAnchor.X, trayAnchor.Y), DisplayAreaFallback.Nearest);
            var area = display.WorkArea;
            window.AppWindow.Move(new PointInt32(area.X, area.Y));
            var scale = Scale();
            var width = Math.Min((int)(220 * scale), area.Width);
            var menuHeight = 24 + 42 * definition.Items("nodes").Length;
            var height = Math.Min((int)(menuHeight * scale), area.Height);
            var x = Math.Clamp(trayAnchor.X + trayAnchor.Width - width, area.X, area.X + area.Width - width);
            var y = Math.Clamp(trayAnchor.Y - height - (int)(8 * scale), area.Y, area.Y + area.Height - height);
            window.AppWindow.MoveAndResize(new RectInt32(x, y, width, height));
        }
        else if (!window.AppWindow.IsVisible)
        {
            var area = DisplayArea.GetFromWindowId(window.AppWindow.Id, DisplayAreaFallback.Nearest).WorkArea;
            var scale = Scale();
            var width = Math.Min((int)((id == "settings" ? 850 : 480) * scale), area.Width);
            var height = Math.Min((int)((id == "settings" ? 610 : 540) * scale), area.Height);
            window.AppWindow.MoveAndResize(new RectInt32(
                area.X + (area.Width - width) / 2, area.Y + (area.Height - height) / 2, width, height));
        }
        window.Activate();
        SetForegroundWindow(hwnd);
    }

    private double Scale() => Math.Max(96u, GetDpiForWindow(hwnd)) / 96.0;

    [DllImport("user32.dll")]
    private static extern uint GetDpiForWindow(nint window);

    [DllImport("user32.dll")]
    private static extern bool SetForegroundWindow(nint window);

    [DllImport("user32.dll")]
    private static extern bool GetCursorPos(out PointInt32 point);
}
