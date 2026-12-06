using Microsoft.Win32;
using Windows.ApplicationModel;

namespace Delete_Newline.Services.Mcp;

internal sealed class AppMcpSettingsRepository(SettingsFileService file, McpAccessService access, bool packaged)
    : IMcpSettingsRepository
{
    private const string Run = @"Software\Microsoft\Windows\CurrentVersion\Run";
    private const string StartupName = "CypSoft.DeleteNewline.GPUI";
    public static void RemoveLoginEntry()
    {
        using var run = Registry.CurrentUser.OpenSubKey(Run, writable: true);
        if (run?.GetValue(StartupName) is string value &&
            string.Equals(value.Trim('"'), Environment.ProcessPath, StringComparison.OrdinalIgnoreCase))
            run.DeleteValue(StartupName, false);
    }
    public bool Notify { get; private set; }
    public bool OnTray { get; private set; }
    public bool TopMost { get; private set; }
    public bool Startup { get; private set; }
    public string Theme { get; private set; } = "Dark";
    public string Language { get; private set; } = "en-US";
    public bool Korean => Language == "ko-KR";
    public string L(string en, string ko) => Korean ? ko : en;

    public async Task InitializeAsync()
    {
        Notify = file.ReadSetting<bool?>("Notification") ?? true;
        TopMost = file.ReadSetting<bool>("TopMost");
        OnTray = file.ReadSetting<bool>("StartOnTray");
        Theme = ParseTheme(file.ReadSetting<string>("AppBackgroundRequestedTheme") ?? "Dark");
        var saved = file.ReadSetting<string>("Localization");
        var preferred = Windows.System.UserProfile.GlobalizationPreferences.Languages
            .Select(x => x.Split('-')[0]).FirstOrDefault(x => x is "ko" or "en");
        Language = saved == null ? preferred == "ko" ? "ko-KR" : "en-US" :
            saved.Equals("ko-KR", StringComparison.OrdinalIgnoreCase) ? "ko-KR" : "en-US";
        if (packaged)
        {
            var task = await StartupTask.GetAsync("DeleteNewlineStartupTask");
            Startup = task.State is StartupTaskState.Enabled or StartupTaskState.EnabledByPolicy;
        }
        else
        {
            using var key = Registry.CurrentUser.OpenSubKey(Run);
            Startup = key?.GetValue(StartupName) is string;
        }
    }

    private static string Normalize(string key) => key.ToLowerInvariant() switch
    {
        "mcpenabled" => "McpEnabled",
        "mcpport" or "port" => "McpPort",
        "notification" or "enablenotification" => "Notification",
        "startontray" or "enablestartontray" => "StartOnTray",
        "topmost" or "enabletopmost" => "TopMost",
        "theme" or "appbackgroundrequestedtheme" => "AppBackgroundRequestedTheme",
        "language" or "languagetag" or "localization" => "Localization",
        "startuptask" or "enablestartuptask" => "StartupTask",
        _ => throw new ArgumentException($"Unsupported setting '{key}'.")
    };

    public object? GetValue(string key) => Normalize(key) switch
    {
        "McpEnabled" => access.GetEnableMcp(), "McpPort" => access.GetPort(),
        "Notification" => Notify, "StartOnTray" => OnTray, "TopMost" => TopMost,
        "AppBackgroundRequestedTheme" => Theme, "Localization" => Language, "StartupTask" => Startup,
        _ => null
    };

    public bool GetBoolean(string key) => GetValue(key) is true;
    public IReadOnlyDictionary<string, object?> GetAllSettings() => new Dictionary<string, object?>
    {
        ["McpEnabled"] = access.GetEnableMcp(), ["McpPort"] = access.GetPort(),
        ["McpEndpoint"] = access.EndpointUrl, ["Notification"] = Notify,
        ["StartOnTray"] = OnTray, ["TopMost"] = TopMost, ["Theme"] = Theme,
        ["Language"] = Language, ["StartupTaskSupported"] = true, ["StartupTask"] = Startup,
        ["AvailableLanguages"] = new[] { new { tag = "en-US", displayName = "English" },
                                        new { tag = "ko-KR", displayName = "한국어" } }
    };

    public Task SetMcpEnabledAsync(bool value, bool deferStop, CancellationToken token)
    {
        token.ThrowIfCancellationRequested();
        return access.SetEnableMcpAsync(value, deferStop);
    }

    public Task SetBooleanAsync(string key, bool value, CancellationToken token)
        => SetValueAsync(key, value, token);

    internal static string ParseTheme(string theme) => theme.ToLowerInvariant() switch
    {
        "light" => "Light", "dark" => "Dark", "default" => "Default",
        _ => throw new ArgumentException("Use Default, Light or Dark.")
    };
    internal static string ParseLanguage(string lang) => lang.ToLowerInvariant() switch
    {
        "ko-kr" or "한국어" => "ko-KR", "en-us" or "english" => "en-US",
        _ => throw new ArgumentException("Use ko-KR or en-US.")
    };

    public async Task SetValueAsync(string key, object value, CancellationToken token)
    {
        token.ThrowIfCancellationRequested();
        key = Normalize(key);
        switch (key)
        {
            case "McpPort":
                await access.SetPortAsync(McpPortPolicy.RequirePortSettingValue(key, value));
                return;
            case "AppBackgroundRequestedTheme":
                var theme = ParseTheme(value as string ?? "");
                await file.SaveSettingAsync(key, theme);
                Theme = theme;
                return;
            case "Localization":
                var lang = ParseLanguage(value as string ?? "");
                await file.SaveSettingAsync(key, lang);
                Language = lang;
                return;
        }
        if (!bool.TryParse(value.ToString(), out bool enabled))
            throw new ArgumentException($"Setting '{key}' requires a boolean.");
        if (key == "McpEnabled") { await SetMcpEnabledAsync(enabled, false, token); return; }
        if (key == "StartupTask")
        {
            if (packaged)
            {
                var task = await StartupTask.GetAsync("DeleteNewlineStartupTask");
                if (enabled) await task.RequestEnableAsync(); else task.Disable();
                Startup = task.State is StartupTaskState.Enabled or StartupTaskState.EnabledByPolicy;
                if (Startup != enabled) throw new InvalidOperationException(L("Check Startup apps in Windows Settings.", "Windows 설정에서 시작 앱 권한을 확인하세요."));
            }
            else
            {
                using var run = Registry.CurrentUser.CreateSubKey(Run);
                if (enabled) run.SetValue(StartupName, $"\"{Environment.ProcessPath}\"");
                else run.DeleteValue(StartupName, false);
                Startup = enabled;
            }
            return;
        }
        await file.SaveSettingAsync(key, enabled);
        if (key == "Notification") Notify = enabled;
        if (key == "StartOnTray") OnTray = enabled;
        if (key == "TopMost") TopMost = enabled;
    }
}
