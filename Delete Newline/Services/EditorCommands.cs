using Delete_Newline.Contracts.Structures;
using Delete_Newline.Helpers;
using Delete_Newline.Helpers.Hotkeys;
using Newtonsoft.Json.Linq;
using Windows.System;
using Delete_Newline.Services.Mcp;

namespace Delete_Newline.Services;

internal sealed partial class DesktopHost
{
    private CancellationTokenSource? _preview;
    private readonly SemaphoreSlim _previewLock = new(1);
    private async Task HandleAsync(string op, JObject request)
    {
        long id = (long?)request["id"] ?? 0;
        long seq = (long?)request["seq"] ?? 0;
        string PathArg() => Path.GetFullPath((string?)request["path"] ?? throw new ArgumentException("Missing path."));
        switch (op)
        {
            case "close":
                await SendAsync(new { kind = "closed" });
                return;
            case "record":
                HotkeyRegister.SetWindowActive((bool?)request["active"] ?? false);
                HotkeyRegister.SetRecording(this, (bool?)request["recording"] ?? false);
                if (HotkeyRegister.HasUnavailable || _profiles.RegexConfigs.Any(p => p.IsRegistrationFailed))
                {
                    await _profiles.RetryAsync();
                    await StateAsync();
                }
                return;
            case "installSkill":
                SkillInstaller.InstallBundled();
                _skill = File.Exists(Path.Combine(SkillInstaller.Folder, "SKILL.md")) ? "installed" : "unavailable";
                break;
            case "group":
                await RegexGroups.UpsertAsync(_profiles, request["group"]!.ToObject<Guid>(), (string?)request["name"] ?? "", default);
                break;
            case "combine":
                var members = request["ids"]!.ToObject<long[]>()!.Select(_profiles.Index).ToArray();
                await RegexGroups.CombineAsync(_profiles, members, L("Group", "그룹"), default);
                break;
            case "ungroup":
                await RegexGroups.DeleteAsync(_profiles, request["group"]!.ToObject<Guid>(), default);
                break;
            case "assign":
                var indices = request["ids"]!.ToObject<long[]>()!.Select(_profiles.Index).ToArray();
                await RegexGroups.AssignAsync(_profiles, request["group"]?.ToObject<Guid?>(), indices, default);
                break;
            case "reorder":
                await _profiles.ReorderAsync(request["ids"]!.ToObject<long[]>()!);
                break;
            case "new":
                var profile = new RegexPageStructure { GroupId = request["group"]?.ToObject<Guid?>(), HotkeyName = L("New Hotkey", "새 단축키"), HotkeyComment = "" };
                profile.RegexChain.ChainItems.Add(new ChainItem { RegexExpression = "", Replace = "" });
                await StateAsync(await _profiles.EditAsync(null, profile, true));
                return;
            case "delete":
                await _profiles.DeleteManyAsync(request["ids"]!.ToObject<long[]>()!);
                break;
            case "shortcut":
            {
                int index = _profiles.Index(id);
                var old = _profiles.RegexConfigs[index];
                var newKey = new HotkeyStructure
                {
                    Key = (VirtualKey)(int)request["key"]!, Modifiers = (VirtualKeyModifiers)(int)request["modifiers"]!
                };
                var update = new RegexPageStructure
                {
                    HotkeyName = old.HotkeyName, HotkeyComment = old.HotkeyComment,
                    GroupId = old.GroupId, Hotkey = newKey, InputText = old.InputText,
                    TestInputLineEnding = old.TestInputLineEnding, RegexChain = old.RegexChain
                };
                await _profiles.EditAsync(index, update, true);
                break;
            }
            case "edit":
            {
                int index = _profiles.Index(id);
                var old = _profiles.RegexConfigs[index];
                var ending = Format(old);
                string sample = (string?)request["input"] ?? "";
                // Preserve mixed input exactly if only a rule or label was edited.
                string input = RegexTestInput.Normalize(old.InputText, TestInputLineEnding.Lf) == sample
                    ? Sample(old) : RegexTestInput.Normalize(sample, ending);
                var p = new RegexPageStructure
                {
                    HotkeyName = (string?)request["name"] ?? "", HotkeyComment = (string?)request["note"] ?? "",
                    GroupId = old.GroupId, Hotkey = old.Hotkey, InputText = input, TestInputLineEnding = ending
                };
                foreach (var rule in request["rules"]!)
                    p.RegexChain.ChainItems.Add(new ChainItem
                    {
                        RegexExpression = (string?)rule["pattern"] ?? "", Replace = (string?)rule["replacement"] ?? ""
                    });
                await _profiles.EditAsync(index, p, true);
                await SendAsync(new { kind = "saved", id, seq });
                Preview(id, seq, p);
                return;
            }
            case "preview":
                Preview(id, seq, _profiles.RegexConfigs[_profiles.Index(id)]);
                return;
            case "setting":
                await _settings.SetValueAsync((string)request["key"]!,
                    ((JValue)request["value"]!).Value!, default);
                break;
            case "export":
                if (!await _file.ExportSettingsAsync(PathArg()))
                    throw new IOException(L("Could not export the settings.", "설정을 내보내지 못했습니다."));
                await SendAsync(new { kind = "info", message = L("Settings exported.", "설정을 내보냈습니다.") });
                return;
            case "import":
                await ImportAsync(PathArg());
                await SendAsync(new { kind = "info", message = L("Settings imported.", "설정을 가져왔습니다.") });
                break;
            case "reload": break;
            default: throw new ArgumentException("Unknown request.");
        }
        await StateAsync();
    }

    private static TestInputLineEnding Format(RegexPageStructure p) =>
        p.TestInputLineEnding is { } saved && Enum.IsDefined(saved)
            ? saved : RegexTestInput.Detect(p.InputText, legacyTextBox: true);

    private static string Sample(RegexPageStructure p) =>
        p.TestInputLineEnding == null && p.InputText.Contains('\r') && !p.InputText.Contains('\n')
            ? RegexTestInput.Normalize(p.InputText, Format(p)) : p.InputText;

    private void Preview(long id, long seq, RegexPageStructure p)
    {
        _preview?.Cancel();
        _preview?.Dispose();
        _preview = new();
        _ = PreviewAsync(id, seq, p, _preview.Token);
    }

    private async Task PreviewAsync(long id, long seq, RegexPageStructure p, CancellationToken token)
    {
        try
        {
            await _previewLock.WaitAsync(token);
            try
            {
                string output = await Task.Run(() => RegexTextProcessor.Transform(Sample(p), p.RegexChain.ChainItems, token), token);
                if (!token.IsCancellationRequested) await SendAsync(new { kind = "preview", id, seq, output });
            }
            finally { _previewLock.Release(); }
        }
        catch (OperationCanceledException) { }
        catch (Exception ex)
        {
            if (!token.IsCancellationRequested)
                await SendAsync(new { kind = "preview", id, seq, error = ex.Message });
        }
    }

    private async Task ImportAsync(string path)
    {
        var imported = SettingsExchange.Parse(await File.ReadAllTextAsync(path));
        var saved = _file.GetAllSettingsSnapshot();
        var before = saved.ToDictionary(k => k.Key, k => k.Value);
        foreach (string key in new[] { "McpEnabled", "McpPort", "Notification", "StartOnTray", "TopMost",
            "AppBackgroundRequestedTheme", "Localization", "StartupTask" })
            before[key] = JToken.FromObject(_settings.GetValue(key)!);
        var importer = new SettingsImportApplyService(_settings, _profiles);
        try { await importer.ApplyAsync(imported); }
        catch
        {
            // Revert both the runtime (including the listening socket) and disk.
            if (!imported.ContainsKey("StartupTask")) before.Remove("StartupTask");
            await importer.ApplyAsync(before);
            await _file.ReplaceSettingsAsync(saved);
            await StateAsync();
            throw;
        }
    }
}
