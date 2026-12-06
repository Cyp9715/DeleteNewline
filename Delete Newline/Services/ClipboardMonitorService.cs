using System.Runtime.InteropServices;
using Delete_Newline.Contracts.Structures;
using Delete_Newline.Helpers;
using Windows.ApplicationModel.DataTransfer;

namespace Delete_Newline.Services;

internal sealed class ClipboardMonitorService(nint window, Action<string, string> notify, Func<bool> korean)
{
    private readonly PendingHotkeyCopy _pending = new();
    private RegexPageStructure? _profile;
    private uint _priorVersion;
    private int _generation;
    private readonly SemaphoreSlim _serial = new(1);

    public void Clear()
    {
        _generation++;
        _pending.Clear();
        _profile = null;
    }

    public void Copy(int id, RegexPageStructure profile)
    {
        Clear();
        _profile = profile;
        _priorVersion = GetClipboardSequenceNumber();
        _pending.Set(id);
        if (!VirtualInputHelper.SendCtrlC()) Clear();
    }

    public async Task ChangedAsync()
    {
        if (_profile is not { } profile || GetClipboardSequenceNumber() == _priorVersion) return;
        _profile = null;
        if (!_pending.TryConsume(out _)) return;
        int generation = _generation;
        uint initial = GetClipboardSequenceNumber();
        await _serial.WaitAsync();
        try
        {
            if (generation != _generation || GetClipboardSequenceNumber() != initial) return;
            var snapshot = await ClipboardTextSnapshot.ReadAsync(GetClipboardSequenceNumber, ReadAsync);
            if (snapshot == null || generation != _generation || snapshot.Version != GetClipboardSequenceNumber()) return;
            string result = await Task.Run(() => RegexTextProcessor.Transform(snapshot.Text, profile.RegexChain.ChainItems));
            if (generation != _generation || snapshot.Version != GetClipboardSequenceNumber()) return;
            bool modified = snapshot.Text != result;
            if (modified && !await PublishAsync(result, snapshot.Version, generation)) return;
            bool ko = korean();
            notify(modified ? (ko ? "텍스트를 변환했습니다" : "Text transformed") :
                (ko ? "일치하는 항목이 없습니다" : "No matching text"), $"{profile.HotkeyName}  ·  {profile.Hotkey}");
        }
        catch (Exception ex) when (ex is ArgumentException or System.Text.RegularExpressions.RegexMatchTimeoutException or TimeoutException)
        {
            notify(korean() ? "규칙 실행 실패" : "Rule failed",
                korean() ? "복사한 원문을 유지했습니다." : "The copied text was left unchanged.");
        }
        finally { _serial.Release(); }
    }

    private static async Task<string?> ReadAsync()
    {
        uint initial = GetClipboardSequenceNumber();
        for (int attempt = 0; attempt < 6; attempt++)
        {
            if (initial != GetClipboardSequenceNumber()) return null;
            try
            {
                var data = Clipboard.GetContent();
                if (data.Contains(StandardDataFormats.Text))
                    return await data.GetTextAsync().AsTask().WaitAsync(TimeSpan.FromMilliseconds(750));
            }
            catch (Exception ex) when (ex is COMException or TimeoutException or UnauthorizedAccessException) { }
            if (attempt < 5) await Task.Delay(150);
        }
        return null;
    }

    private async Task<bool> PublishAsync(string text, uint version, int generation)
    {
        // Allocate before taking ownership. Recheck the sequence *inside* the
        // clipboard lock so a newer copy cannot race the write.
        nint memory = Allocate(text);
        try
        {
            for (int i = 0; i < 6; i++)
            {
                if (generation != _generation || GetClipboardSequenceNumber() != version) return false;
                if (OpenClipboard(window))
                {
                    try
                    {
                        if (GetClipboardSequenceNumber() != version) return false;
                        if (!EmptyClipboard() || SetClipboardData(13, memory) == 0)
                            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
                        memory = 0;
                        return true;
                    }
                    finally { CloseClipboard(); }
                }
                await Task.Delay(50);
            }
            return false;
        }
        finally { if (memory != 0) GlobalFree(memory); }
    }

    private static unsafe nint Allocate(string text)
    {
        nuint size = checked(((nuint)text.Length + 1) * 2);
        nint handle = GlobalAlloc(0x42, size);
        if (handle == 0) throw new OutOfMemoryException();
        nint data = GlobalLock(handle);
        if (data == 0) { GlobalFree(handle); throw new OutOfMemoryException(); }
        try { text.AsSpan().CopyTo(new Span<char>((void*)data, text.Length)); }
        finally { GlobalUnlock(handle); }
        return handle;
    }

    [DllImport("user32")] private static extern uint GetClipboardSequenceNumber();
    [DllImport("user32")] private static extern bool OpenClipboard(nint hwnd);
    [DllImport("user32")] private static extern bool CloseClipboard();
    [DllImport("user32", SetLastError = true)] private static extern bool EmptyClipboard();
    [DllImport("user32", SetLastError = true)] private static extern nint SetClipboardData(uint format, nint handle);
    [DllImport("kernel32")] private static extern nint GlobalAlloc(uint flags, nuint bytes);
    [DllImport("kernel32")] private static extern nint GlobalLock(nint handle);
    [DllImport("kernel32")] private static extern bool GlobalUnlock(nint handle);
    [DllImport("kernel32")] private static extern nint GlobalFree(nint handle);
}
