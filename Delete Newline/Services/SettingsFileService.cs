using Delete_Newline.Core.Contracts.Services;
using Delete_Newline.Core.Helpers;

using Newtonsoft.Json;
using Newtonsoft.Json.Linq;
using System.Diagnostics;
using Delete_Newline.Contracts.Structures;

namespace Delete_Newline.Services;

public sealed class SettingsFileService
{
    private static readonly PublicPropertiesOnlyContractResolver Resolver = new();
    private readonly IFileService _fileService;
    private IDictionary<string, JToken> _settings;
    private readonly SemaphoreSlim _writeLock = new(1, 1);
    private readonly object _settingsLock = new();

    private readonly string _applicationDataDirectory;
    private const string _settingsFileName = "Settings.json";

    public SettingsFileService(IFileService fileService)
        : this(fileService, Windows.Storage.ApplicationData.Current.LocalFolder.Path)
    {
    }

    internal SettingsFileService(IFileService fileService, string applicationDataDirectory)
    {
        _fileService = fileService;
        _applicationDataDirectory = applicationDataDirectory;
        _settings = new Dictionary<string, JToken>();
    }

    public async Task InitializeAsync()
    {
        if (File.Exists(Path.Combine(_applicationDataDirectory, _settingsFileName)) == false)
            CreateSettingsFile(_applicationDataDirectory, _settingsFileName);

        string? jsonContent = await _fileService.ReadAsStringAsync(_applicationDataDirectory, _settingsFileName);

        try
        {
            _settings = string.IsNullOrWhiteSpace(jsonContent) ? new Dictionary<string, JToken>() : JsonConvert.DeserializeObject<Dictionary<string, JToken>>(jsonContent,
                new JsonSerializerSettings { DateParseHandling = DateParseHandling.None })
                ?? throw new JsonException("Expected a settings object.");
        }
        catch (JsonException ex)
        {
            throw new InvalidDataException("Cannot read Settings.json. The file was left untouched.", ex);
        }
    }

    private void CreateSettingsFile(string directory, string fileName)
    {
        string filePath = Path.Combine(directory, fileName);

        // check directory
        if (!Directory.Exists(directory))
        {
            Directory.CreateDirectory(directory);
        }

        // Json.
        File.WriteAllText(filePath, "{}");
    }

    public T? ReadSetting<T>(string key)
    {
        JToken? token;
        lock (_settingsLock)
        {
            _settings.TryGetValue(key, out token);
        }
        if (token != null)
        {
            var settings = new JsonSerializerSettings
            {
                ContractResolver = Resolver
            };
            return token.ToObject<T?>(JsonSerializer.Create(settings));
        }
        return default;
    }

    public async Task SaveSettingAsync<T>(string key, T value)
    {
        if (value is null)
            throw new ArgumentNullException(nameof(value));

        var settings = new JsonSerializerSettings
        {
            ContractResolver = Resolver,
            Formatting = Formatting.Indented
        };

        // Snapshot observable models on the caller's thread before yielding.
        JToken snapshot = JToken.FromObject(value, JsonSerializer.Create(settings));
        await _writeLock.WaitAsync();
        try
        {
            var next = CopyForWrite();
            next[key] = snapshot;
            await PersistSettingsAsync(next).ConfigureAwait(false);
        }
        finally
        {
            _writeLock.Release();
        }
    }

    public async Task SaveCatalogAsync(IReadOnlyList<RegexGroup> groups, IReadOnlyList<RegexPageStructure> profiles)
    {
        var serializer = JsonSerializer.Create(new JsonSerializerSettings { ContractResolver = Resolver });
        var groupJson = JToken.FromObject(groups, serializer);
        var profileJson = JToken.FromObject(profiles, serializer);
        await _writeLock.WaitAsync();
        try
        {
            var next = CopyForWrite();
            next["RegexGroups"] = groupJson;
            next["RegexCollection"] = profileJson;
            await PersistSettingsAsync(next).ConfigureAwait(false);
        }
        finally { _writeLock.Release(); }
    }

    // Published tokens are immutable inside this service. Keep unchanged
    // entries shared across writes, and clone only when handing them out.
    private Dictionary<string, JToken> CopyForWrite()
    {
        lock (_settingsLock) return new Dictionary<string, JToken>(_settings);
    }

    public IReadOnlyDictionary<string, JToken> GetAllSettingsSnapshot()
    {
        lock (_settingsLock)
        {
            return _settings.ToDictionary(item => item.Key, item => item.Value.DeepClone());
        }
    }

    public async Task ReplaceSettingsAsync(IReadOnlyDictionary<string, JToken> settings)
    {
        var snapshot = settings.ToDictionary(item => item.Key, item => item.Value.DeepClone());
        await _writeLock.WaitAsync();
        try
        {
            await PersistSettingsAsync(snapshot).ConfigureAwait(false);
        }
        finally
        {
            _writeLock.Release();
        }
    }

    private async Task PersistSettingsAsync(Dictionary<string, JToken> settings)
    {
        var json = JsonConvert.SerializeObject(settings, Formatting.Indented);
        await _fileService.SaveAsync(_applicationDataDirectory, _settingsFileName, json).ConfigureAwait(false);
        lock (_settingsLock)
        {
            _settings = settings;
        }
    }

    public async Task<bool> ExportSettingsAsync(string exportFilePath)
    {
        try
        {
            string jsonContent = JsonConvert.SerializeObject(GetAllSettingsSnapshot(), Formatting.Indented);
            var exportDirectory = Path.GetDirectoryName(exportFilePath)!;
            var exportFileName = Path.GetFileName(exportFilePath);
            await _fileService.SaveAsync(exportDirectory, exportFileName, jsonContent).ConfigureAwait(false);
            return true;
        }
        catch (Exception ex)
        {
            Debug.WriteLine($"Error exporting settings: {ex.Message}");
            return false;
        }
    }

    public async Task<bool> ImportSettingsAsync(string importFilePath)
    {
        var importDirectory = Path.GetDirectoryName(importFilePath)!;
        var importFileName = Path.GetFileName(importFilePath);

        string jsonContent;
        try
        {
            jsonContent = await _fileService.ReadAsStringAsync(importDirectory, importFileName).ConfigureAwait(false);
        }
        catch (Exception ex)
        {
            Debug.WriteLine($"Error reading import file: {ex.Message}");
            return false; // Failed to read the file
        }

        try
        {
            var tempSettings = JsonConvert.DeserializeObject<Dictionary<string, JToken>>(jsonContent);
            if (tempSettings == null)
            {
                return false;
            }
            await ReplaceSettingsAsync(tempSettings).ConfigureAwait(false);
            return true;
        }
        catch (Newtonsoft.Json.JsonReaderException ex)
        {
            Debug.WriteLine($"Error deserializing settings on import: {ex.Message}");
            return false;
        }
        catch (Exception ex)
        {
            Debug.WriteLine($"Generic error during import process: {ex.Message}");
            return false;
        }
    }
}
