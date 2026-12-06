using Delete_Newline.Contracts.Structures;
using Delete_Newline.Services.Mcp;
using Newtonsoft.Json;
using Newtonsoft.Json.Linq;

namespace Delete_Newline.Services;

internal static class SettingsExchange
{
    private static readonly HashSet<string> Supported = [
        "RegexCollection", "RegexGroups", "Notification", "StartOnTray", "TopMost", "AppBackgroundRequestedTheme",
        "Localization", "StartupTask", McpPortPolicy.EnabledSettingsKey, McpPortPolicy.PortSettingsKey
    ];

    public static Dictionary<string, JToken> Filter(IReadOnlyDictionary<string, JToken> settings)
        => settings.Where(kv => Supported.Contains(kv.Key)).ToDictionary();

    public static Dictionary<string, JToken> Parse(string json)
    {
        using var reader = new JsonTextReader(new StringReader(json)) { DateParseHandling = DateParseHandling.None, MaxDepth = 64 };
        var root = JObject.Load(reader, new JsonLoadSettings { DuplicatePropertyNameHandling = DuplicatePropertyNameHandling.Error });
        if (reader.Read()) throw new InvalidDataException("Unexpected data after the settings object.");
        var next = Filter(root.Properties().ToDictionary(p => p.Name, p => p.Value));
        if (next.Count == 0) throw new InvalidDataException("No supported Delete Newline settings found.");
        foreach (var (key, token) in next)
        {
            switch (key)
            {
                case "RegexGroups" when token is JArray:
                    _ = token.ToObject<List<RegexGroup>>();
                    break;
                case "RegexCollection" when token is JArray:
                    var profiles = token.ToObject<List<RegexPageStructure?>>()!;
                    if (profiles.Any(p => p == null)) throw new InvalidDataException("Missing profile.");
                    break;
                case "McpPort" when token.Type == JTokenType.Integer:
                    McpPortPolicy.ValidatePort(token.Value<int>());
                    break;
                case "Localization":
                    AppMcpSettingsRepository.ParseLanguage(token.ToString());
                    break;
                case "AppBackgroundRequestedTheme":
                    AppMcpSettingsRepository.ParseTheme(token.ToString());
                    break;
                case "Notification" or "StartOnTray" or "TopMost" or "StartupTask" or "McpEnabled"
                    when token.Type == JTokenType.Boolean: break;
                default: throw new InvalidDataException($"Invalid setting '{key}'.");
            }
        }
        return next;
    }
}
