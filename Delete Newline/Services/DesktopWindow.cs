using System.Collections.Concurrent;
using System.ComponentModel;
using System.Runtime.InteropServices;

namespace Delete_Newline.Services;

// A hidden top-level HWND receives power and shell broadcasts as well as
// WM_HOTKEY. GetMessage sleeps indefinitely when the user isn't doing anything.
internal sealed class DesktopWindow : SynchronizationContext, IDisposable
{
    public const uint Open = 0x8001, Tray = 0x8002, Dispatch = 0x8003;
    public readonly nint Handle;
    private readonly nint _original;
    private readonly WindowProc _proc;
    private readonly ConcurrentQueue<(SendOrPostCallback Call, object? State)> _queue = new();
    private readonly uint _shellReady = RegisterWindowMessage("TaskbarCreated");
    public Action<uint, nint, nint>? Message;
    private nint _icon;
    private bool _added;
    private bool _listening;

    public static void Activate(string title)
    {
        nint window = FindWindow("Static", title);
        if (window != 0) PostMessage(window, Open, 0, 0);
    }

    public DesktopWindow(string title)
    {
        Handle = CreateWindowEx(0x80, "Static", title, 0x80000000, 0, 0, 0, 0, 0, 0, 0, 0);
        if (Handle == 0) throw new Win32Exception();
        _proc = WndProc;
        _original = SetWindowLongPtr(Handle, -4, Marshal.GetFunctionPointerForDelegate(_proc));
        if (_original == 0) throw new Win32Exception();
        SetSynchronizationContext(this);
        ExtractIconEx(Environment.ProcessPath!, 0, out nint large, out _icon, 1);
        if (large != 0) DestroyIcon(large);
        Listen();
    }

    public void Listen()
    {
        if (_listening) RemoveClipboardFormatListener(Handle);
        _listening = AddClipboardFormatListener(Handle);
        if (!_listening) throw new Win32Exception();
    }

    public override void Post(SendOrPostCallback d, object? state)
    {
        _queue.Enqueue((d, state));
        PostMessage(Handle, Dispatch, 0, 0);
    }

    public Task<T> InvokeAsync<T>(Func<Task<T>> work)
    {
        var done = new TaskCompletionSource<T>(TaskCreationOptions.RunContinuationsAsynchronously);
        Post(async _ =>
        {
            try { done.TrySetResult(await work()); }
            catch (Exception e) { done.TrySetException(e); }
        }, null);
        return done.Task;
    }

    private nint WndProc(nint hwnd, uint msg, nint w, nint l)
    {
        try
        {
            if (msg == Dispatch)
            {
                if (_queue.TryDequeue(out var item)) item.Call(item.State);
                return 0;
            }
            if (msg == _shellReady) { _added = false; InstallIcon(); return 0; }
            if (msg is Open or Tray or 0x0312 or 0x031D or 0x0218 or 0x0010 or 0x0016)
            {
                Message?.Invoke(msg, w, l);
                return msg == 0x0218 ? 1 : 0;
            }
        }
        catch (Exception e) { Alert(e.Message); }
        return CallWindowProc(_original, hwnd, msg, w, l);
    }

    public void Run()
    {
        while (GetMessage(out var msg, 0, 0, 0) > 0)
        {
            TranslateMessage(in msg);
            DispatchMessage(in msg);
        }
    }

    private IconData Icon(uint flags) => new()
    {
        size = Marshal.SizeOf<IconData>(), hwnd = Handle, id = 1, flags = flags,
        callback = Tray, icon = _icon, tooltip = "Delete Newline 4.0"
    };

    public bool InstallIcon()
    {
        var data = Icon(7);
        if (_added && Shell_NotifyIcon(1, in data)) return true;
        return _added = Shell_NotifyIcon(0, in data) || Shell_NotifyIcon(1, in data);
    }

    public void Balloon(string heading, string message)
    {
        var data = Icon(16);
        data.title = heading;
        data.message = message.Length > 250 ? message[..250] : message;
        data.infoFlags = 1;
        Shell_NotifyIcon(1, in data);
    }

    public int Menu(bool ko, bool notify, bool mcp)
    {
        nint menu = CreatePopupMenu();
        try
        {
            AppendMenu(menu, 0, 1, ko ? "열기" : "Open");
            AppendMenu(menu, notify ? 8u : 0, 2, ko ? "알림" : "Notifications");
            AppendMenu(menu, mcp ? 8u : 0, 3, ko ? "MCP 서버" : "MCP server");
            AppendMenu(menu, 0x800, 0, "");
            AppendMenu(menu, 0, 4, ko ? "종료" : "Exit");
            GetCursorPos(out Point p);
            SetForegroundWindow(Handle);
            return TrackPopupMenuEx(menu, 0x102, p.x, p.y, Handle, 0);
        }
        finally { DestroyMenu(menu); PostMessage(Handle, 0, 0, 0); }
    }

    public static void Alert(string message) => MessageBox(0, message, "Delete Newline 4.0", 0x10);
    public static void Stop() => PostQuitMessage(0);

    public void Dispose()
    {
        var data = Icon(0);
        if (_added) Shell_NotifyIcon(2, in data);
        if (_icon != 0) DestroyIcon(_icon);
        if (_listening) RemoveClipboardFormatListener(Handle);
        SetWindowLongPtr(Handle, -4, _original);
        DestroyWindow(Handle);
        SetSynchronizationContext(null);
        GC.KeepAlive(_proc);
    }

    private delegate nint WindowProc(nint hwnd, uint msg, nint w, nint l);
    [StructLayout(LayoutKind.Sequential)] private struct Point { public int x, y; }
    [StructLayout(LayoutKind.Sequential)] private struct Msg
    {
        public nint hwnd; public uint msg; public nint w, l; public uint time; public Point pt; public uint reserved;
    }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct IconData
    {
        public int size; public nint hwnd; public uint id, flags, callback; public nint icon;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string tooltip;
        public uint state, mask;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)] public string message;
        public uint version;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)] public string title;
        public uint infoFlags; public Guid guid; public nint balloonIcon;
    }
    [DllImport("user32", CharSet = CharSet.Unicode, SetLastError = true)] private static extern nint CreateWindowEx(uint ex, string cls, string name, uint style, int x, int y, int width, int height, nint parent, nint menu, nint instance, nint param);
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern nint FindWindow(string cls, string title);
    [DllImport("user32", CharSet = CharSet.Unicode, SetLastError = true)] private static extern nint SetWindowLongPtr(nint hwnd, int index, nint ptr);
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern nint CallWindowProc(nint proc, nint hwnd, uint msg, nint w, nint l);
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern bool PostMessage(nint hwnd, uint msg, nint w, nint l);
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern int GetMessage(out Msg msg, nint hwnd, uint min, uint max);
    [DllImport("user32")] private static extern bool TranslateMessage(in Msg msg);
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern nint DispatchMessage(in Msg msg);
    [DllImport("user32")] private static extern void PostQuitMessage(int exitCode);
    [DllImport("user32")] private static extern bool DestroyWindow(nint hwnd);
    [DllImport("user32", SetLastError = true)] private static extern bool AddClipboardFormatListener(nint hwnd);
    [DllImport("user32")] private static extern bool RemoveClipboardFormatListener(nint hwnd);
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern uint RegisterWindowMessage(string name);
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern int MessageBox(nint hwnd, string text, string title, uint flags);
    [DllImport("shell32", CharSet = CharSet.Unicode)] private static extern bool Shell_NotifyIcon(uint action, in IconData data);
    [DllImport("shell32", CharSet = CharSet.Unicode)] private static extern uint ExtractIconEx(string file, int index, out nint large, out nint small, uint count);
    [DllImport("user32")] private static extern bool DestroyIcon(nint icon);
    [DllImport("user32")] private static extern nint CreatePopupMenu();
    [DllImport("user32", CharSet = CharSet.Unicode)] private static extern bool AppendMenu(nint menu, uint flags, int id, string label);
    [DllImport("user32")] private static extern bool GetCursorPos(out Point p);
    [DllImport("user32")] private static extern int TrackPopupMenuEx(nint menu, uint flags, int x, int y, nint hwnd, nint param);
    [DllImport("user32")] private static extern bool DestroyMenu(nint menu);
    [DllImport("user32")] private static extern bool SetForegroundWindow(nint hwnd);
}
