using Delete_Newline.Contracts.Structures;
using Delete_Newline.Helpers;
using Delete_Newline.Helpers.Hotkeys;
using Delete_Newline.Services.Mcp;
using Windows.System;
using Shortcut = (Windows.System.VirtualKeyModifiers Modifiers, Windows.System.VirtualKey Key);

namespace Delete_Newline.Services;

// All changes (including MCP) are serialized by the host. Published profiles are
// immutable snapshots, so a running transformation cannot see half an edit.
internal sealed class ProfileStore(SettingsFileService file) : IMcpRegexConfigurationRepository
{
    private List<RegexPageStructure> _items = [];
    private readonly Dictionary<RegexPageStructure, long> _ids = [];
    private readonly Dictionary<int, RegexPageStructure> _bindings = [];
    private long _nextId;
    public IReadOnlyList<RegexPageStructure> RegexConfigs => _items;
    public IReadOnlyList<RegexGroup> Groups { get; private set; } = [];
    public long Id(RegexPageStructure item) => _ids[item];
    public int Index(long id)
    {
        int index = _items.FindIndex(p => Id(p) == id);
        return index < 0 ? throw new InvalidOperationException("Profile changed in another client. Reload before editing.") : index;
    }

    public RegexPageStructure? Lookup(int hotkeyId) => _bindings.GetValueOrDefault(hotkeyId);
    private static Shortcut Key(RegexPageStructure p) => (p.Hotkey.Modifiers, p.Hotkey.Key);
    private static bool Assigned(Shortcut k) => k.Key != 0 && k.Modifiers != 0;
    private static bool Allowed(Shortcut k) => Assigned(k) && (uint)k.Modifiers <= 15 &&
        (int)k.Key is >= 8 and <= 254 and not (16 or 17 or 18 or 91 or 92 or >= 160 and <= 165) &&
        !HotkeyValidator.IsSystemHotkey(k.Modifiers, k.Key);

    public async Task LoadAsync()
    {
        var saved = file.ReadSetting<List<RegexPageStructure?>>("RegexCollection") ?? [];
        Groups = file.ReadSetting<List<RegexGroup>>("RegexGroups") ?? [];
        await CommitAsync(saved.Select(SettingsImportApplyService.NormalizeRegexConfig).ToList(), persist: false);
    }

    public async Task UpsertAsync(int? index, RegexPageStructure config, CancellationToken token)
        => await EditAsync(index, config, false, token);

    public async Task<long> EditAsync(int? index, RegexPageStructure config, bool fromEditor,
        CancellationToken token = default)
    {
        token.ThrowIfCancellationRequested();
        var next = new List<RegexPageStructure>(_items);
        RegexPageStructure? previous = index.HasValue ? next[index.Value] : null;
        if (index.HasValue) next[index.Value] = config;
        else next.Add(config);
        Shortcut key = Key(config);
        if (previous == null || Key(previous) != key)
        {
            if (key != default && !Allowed(key))
                throw new ArgumentException("Choose a modifier and a non-reserved key.");
            if (Assigned(key) && next.Any(p => p != config && Key(p) == key))
                throw new ArgumentException($"Shortcut already in use ({config.Hotkey}).");
        }
        long? id = fromEditor && previous != null ? Id(previous) : null;
        await CommitAsync(next, strict: previous == null || Key(previous) != key ? config : null);
        if (id.HasValue) _ids[config] = id.Value;
        return Id(config);
    }

    public async Task<bool> DeleteAsync(int index, CancellationToken token)
    {
        token.ThrowIfCancellationRequested();
        if ((uint)index >= _items.Count) return false;
        await DeleteManyAsync([Id(_items[index])]);
        return true;
    }

    public Task DeleteManyAsync(long[] ids)
    {
        HashSet<long> remove = [.. ids];
        foreach (long id in remove) Index(id);
        return CommitAsync(_items.Where(p => !remove.Contains(Id(p))).ToList());
    }

    public Task ReplaceAllAsync(IReadOnlyList<RegexPageStructure> configs, CancellationToken token)
    {
        token.ThrowIfCancellationRequested();
        return CommitAsync([.. configs]);
    }

    public Task SaveAsync(CancellationToken token)
    {
        token.ThrowIfCancellationRequested();
        return file.SaveSettingAsync("RegexCollection", _items);
    }

    public Task RetryAsync() => CommitAsync(_items, persist: false);

    public Task ReplaceCatalogAsync(IReadOnlyList<RegexGroup> groups, IReadOnlyList<RegexPageStructure> profiles, CancellationToken token)
    {
        token.ThrowIfCancellationRequested();
        return CommitAsync([..profiles], groups: groups);
    }

    public Task ReorderAsync(long[] ids)
    {
        if (ids.Length != _items.Count || ids.Distinct().Count() != ids.Length)
            throw new InvalidOperationException("The list changed. Reload and repeat the move.");
        var byId = _items.ToDictionary(Id);
        return CommitAsync(ids.Select(id => byId[id]).ToList());
    }

    private async Task CommitAsync(List<RegexPageStructure> next, RegexPageStructure? strict = null, bool persist = true,
        IReadOnlyList<RegexGroup>? groups = null)
    {
        RegexGroups.Validate(groups ?? Groups, next);
        var desired = new HashSet<Shortcut>();
        var added = new List<Shortcut>();
        var failed = new HashSet<RegexPageStructure>();
        try
        {
            foreach (var item in next)
            {
                Shortcut k = Key(item);
                if (k == default) continue;
                if (!Allowed(k) || !desired.Add(k)) failed.Add(item);
                else if (HotkeyRegister.IsUnavailable(k)) failed.Add(item);
                else if (!HotkeyRegister.IsHotkeyRegisteredGlobally(k))
                {
                    if (HotkeyRegister.RegisterHotkey(k)) added.Add(k);
                    else failed.Add(item);
                }
                if (item == strict && failed.Contains(item))
                    throw new InvalidOperationException($"Could not register {item.Hotkey}. Check other applications.");
            }
            if (groups != null) await file.SaveCatalogAsync(groups, next);
            else if (persist) await file.SaveSettingAsync("RegexCollection", next);
        }
        catch
        {
            foreach (var k in added) HotkeyRegister.UnregisterHotkey(k);
            throw;
        }
        foreach (var old in _items)
        {
            if (!desired.Contains(Key(old))) HotkeyRegister.UnregisterHotkey(Key(old));
        }
        var retained = next.ToHashSet();
        foreach (var old in _items)
            if (!retained.Contains(old)) _ids.Remove(old);
        if (groups != null) Groups = groups;
        _items = next;
        _bindings.Clear();
        foreach (var item in next)
        {
            if (!_ids.ContainsKey(item)) _ids.Add(item, ++_nextId);
            item.IsRegistrationFailed = failed.Contains(item);
            if (Assigned(Key(item)) && !item.IsRegistrationFailed)
                _bindings[HotkeyHasher.GenerateHotkeyHash(Key(item))] = item;
        }
    }
}
