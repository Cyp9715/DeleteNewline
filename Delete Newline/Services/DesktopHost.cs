using System.Diagnostics;
using System.Text;
using Delete_Newline.Contracts.Structures;
using Delete_Newline.Core.Services;
using Delete_Newline.Helpers;
using Delete_Newline.Helpers.Hotkeys;
using Delete_Newline.Services.Mcp;
using Newtonsoft.Json;
using Newtonsoft.Json.Linq;

namespace Delete_Newline.Services;

internal sealed partial class DesktopHost
{
    private readonly DesktopWindow _window;
    private readonly SettingsFileService _file;
    private readonly ProfileStore _profiles;
    private readonly AppMcpSettingsRepository _settings;
    private readonly McpAccessService _access;
    private readonly ClipboardMonitorService _clipboard;
    private readonly SemaphoreSlim _changes = new(1, 1);
    private readonly Lazy<LocalMcpHttpServerService> _server;
    private CancellationTokenSource? _recovery;
    private Process? _editor;
    private bool _exiting, _ready, _opened;
    private readonly string _directory;
    private readonly bool _installSkill;
    private string _skill = "isolated";
    private string L(string en, string ko) => _settings.L(en, ko);

    public DesktopHost(DesktopWindow window, string directory, bool packaged, bool installSkill)
    {
        _window = window;
        _directory = directory;
        _installSkill = installSkill;
        HotkeyRegister.WindowHandle = window.Handle;
        _file = new SettingsFileService(new FileService(), directory);
        _profiles = new ProfileStore(_file);
        _server = new(CreateServer);
        _access = new McpAccessService(_file, () => _server.Value);
        _settings = new AppMcpSettingsRepository(_file, _access, packaged);
        _clipboard = new ClipboardMonitorService(window.Handle,
            (title, message) => { if (_settings.Notify) _window.Balloon(title, message); },
            () => _settings.Korean);
        window.Message = OnMessage;
    }

    private LocalMcpHttpServerService CreateServer()
    {
        var tools = new DeleteNewlineMcpToolService(_profiles, _settings);
        return new LocalMcpHttpServerService(tools, (name, args, token) => _window.InvokeAsync(async () =>
        {
            if (!_access.GetEnableMcp()) return McpToolResult.Error("MCP is disabled.");
            await _changes.WaitAsync(token);
            try
            {
                token.ThrowIfCancellationRequested();
                var result = await tools.ExecuteAsync(name, args, token);
                if (!result.IsError && name is not ("get_regex_groups" or "get_app_settings" or "get_regex_profiles" or "test_regex_chain" or "apply_regex_profile"))
                    await StateAsync();
                return result;
            }
            finally { _changes.Release(); }
        }));
    }

    public async Task StartAsync()
    {
        await _file.InitializeAsync();
        var all = _file.GetAllSettingsSnapshot();
        var known = SettingsExchange.Filter(all);
        if (known.Count != all.Count) await _file.ReplaceSettingsAsync(known);
        if (_installSkill) _skill = SkillInstaller.EnsureOnce(_directory);
        await _settings.InitializeAsync();
        await DefaultRegexProfile.EnsureCreatedAsync(_file, L("Remove line breaks", "줄바꿈 정리"),
            L("Replace line breaks with a single space.", "줄바꿈을 공백 한 칸으로 바꿉니다."));
        await _profiles.LoadAsync();
        await _access.InitializeAsync();
        _ready = true;
        if (!_window.InstallIcon() || !_settings.OnTray || _opened) ShowEditor();
        if (_profiles.RegexConfigs.Any(p => p.IsRegistrationFailed))
            _window.Balloon(L("Check your shortcuts", "단축키 확인 필요"),
                L("Some shortcuts could not be registered.", "일부 단축키를 등록할 수 없습니다."));
    }

    private async void OnMessage(uint msg, nint w, nint l)
    {
        try
        {
            if (msg == DesktopWindow.Open) { _opened = true; if (_ready) ShowEditor(); return; }
            if (msg == 0x16 && w != 0) { DesktopWindow.Stop(); return; }
            if (!_ready) return;
            switch (msg)
            {
                case 0x0312:
                    if (_profiles.Lookup((int)w) is { } p) _clipboard.Copy((int)w, p);
                    break;
                case 0x031D:
                    await _clipboard.ChangedAsync();
                    break;
                case 0x0218:
                    _clipboard.Clear();
                    if (w is 7 or 18) await RecoverAsync();
                    break;
                case DesktopWindow.Tray when l == 0x203: ShowEditor(); break;
                case DesktopWindow.Tray when l == 0x205:
                    int action = _window.Menu(_settings.Korean, _settings.Notify, _access.GetEnableMcp());
                    if (action == 1) ShowEditor();
                    if (action is 2 or 3)
                    {
                        await _changes.WaitAsync();
                        try
                        {
                            string key = action == 2 ? "Notification" : "McpEnabled";
                            await _settings.SetBooleanAsync(key, !_settings.GetBoolean(key), default);
                            await StateAsync();
                        }
                        finally { _changes.Release(); }
                    }
                    if (action == 4) await RequestExitAsync();
                    break;
                case 0x0010: await RequestExitAsync(); break;
            }
        }
        catch (OperationCanceledException) { }
        catch (Exception ex) { _window.Balloon("Delete Newline", ex.Message); }
    }

    private async Task RecoverAsync()
    {
        _recovery?.Cancel();
        _recovery?.Dispose();
        _recovery = new();
        var token = _recovery.Token;
        await Task.Delay(2000, token);
        await _changes.WaitAsync(token);
        try
        {
            _clipboard.Clear();
            _window.InstallIcon();
            HotkeyRegister.RefreshAllHotkeys();
            await _profiles.RetryAsync();
            _window.Listen();
            await StateAsync();
        }
        finally { _changes.Release(); }
    }

    private async Task RequestExitAsync()
    {
        _exiting = true;
        if (_editor is { HasExited: false }) await SendAsync(new { kind = "shutdown" });
        else await ExitAsync();
    }

    private async Task ExitAsync()
    {
        _clipboard.Clear();
        _recovery?.Cancel();
        if (_server.IsValueCreated) await _server.Value.StopAsync();
        await _changes.WaitAsync();
        DesktopWindow.Stop();
    }

    private void ShowEditor()
    {
        if (_editor is { HasExited: false } process)
        {
            process.Refresh();
            if (process.MainWindowHandle != 0) _ = SendAsync(new { kind = "activate" });
            return;
        }
        var utf8 = new UTF8Encoding(false);
        var info = new ProcessStartInfo(Path.Combine(AppContext.BaseDirectory, "delete-newline-editor.exe"))
        {
            WorkingDirectory = AppContext.BaseDirectory, UseShellExecute = false, CreateNoWindow = true,
            RedirectStandardInput = true, RedirectStandardOutput = true,
            StandardInputEncoding = utf8, StandardOutputEncoding = utf8
        };
        var child = Process.Start(info) ?? throw new InvalidOperationException("Cannot start the GPUI editor.");
        _editor = child;
        _ = SessionAsync(child);
    }

    private async Task SessionAsync(Process child)
    {
        bool normalClose = false;
        try
        {
            await StateAsync();
            while (await child.StandardOutput.ReadLineAsync() is { } line)
            {
                if (child != _editor) return;
                await _changes.WaitAsync();
                long? editSequence = null;
                try
                {
                    var request = JsonConvert.DeserializeObject<JObject>(line, JsonReadOptions)!;
                    string op = (string?)request["op"] ?? "";
                    if (op == "edit") editSequence = (long?)request["seq"];
                    if (op == "close") normalClose = true;
                    await HandleAsync(op, request);
                }
                catch (Exception ex)
                {
                    _exiting = false;
                    await SendAsync(new { kind = "error", seq = editSequence, message = ex.Message });
                }
                finally { _changes.Release(); }
            }
            await child.WaitForExitAsync();
            if (!normalClose && child.ExitCode != 0)
                DesktopWindow.Alert(L("The GPUI window closed unexpectedly. Reopen it from the tray.", "GPUI 창이 예기치 않게 닫혔습니다. 트레이에서 다시 열어 주세요.") + $" ({child.ExitCode})");
        }
        catch (Exception ex) { _window.Balloon("Delete Newline", ex.Message); }
        finally
        {
            if (child == _editor)
            {
                _editor = null;
                _preview?.Cancel();
                HotkeyRegister.SetRecording(this, false);
                HotkeyRegister.SetWindowActive(false);
                if (_exiting) await ExitAsync();
            }
            child.Dispose();
        }
    }

    private readonly SemaphoreSlim _outbound = new(1);
    private async Task SendAsync(object value)
    {
        if (_editor is not { HasExited: false } target) return;
        await _outbound.WaitAsync();
        try
        {
            if (target == _editor)
                await target.StandardInput.WriteLineAsync(JsonConvert.SerializeObject(value, Formatting.None));
        }
        catch (Exception e) when (e is IOException or ObjectDisposedException or InvalidOperationException) { }
        finally { _outbound.Release(); }
    }

    private static readonly JsonSerializerSettings JsonReadOptions = new() { DateParseHandling = DateParseHandling.None, MaxDepth = 64 };

    private Task StateAsync(long? focus = null)
    {
        if (_editor == null) return Task.CompletedTask;
        return SendAsync(new
        {
            kind = "state", focus,
            groups = _profiles.Groups.Select(g => new { id = g.Id, name = g.Name }),
            profiles = _profiles.RegexConfigs.Select(p => new
            {
                id = _profiles.Id(p), group = p.GroupId, name = p.HotkeyName, note = p.HotkeyComment,
                input = RegexTestInput.Normalize(p.InputText, TestInputLineEnding.Lf),
                shortcut = p.Hotkey.DisplayText, failed = p.IsRegistrationFailed,
                rules = p.RegexChain.ChainItems.Select(i => new { pattern = i.RegexExpression ?? "", replacement = i.Replace ?? "" })
            }),
            settings = new
            {
                skill = _skill, ko = _settings.Korean, theme = _settings.Theme, top = _settings.TopMost, tray = _settings.OnTray,
                startup = _settings.Startup, notify = _settings.Notify, mcp = _access.GetEnableMcp(),
                port = _access.GetPort(), explicitPort = _file.ReadSetting<int?>("McpPort").HasValue
            }
        });
    }
}
