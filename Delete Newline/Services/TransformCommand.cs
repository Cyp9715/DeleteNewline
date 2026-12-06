using System.Text;
using System.Text.Json;
using Delete_Newline.Contracts.Structures;
using Newtonsoft.Json.Linq;

namespace Delete_Newline.Services;

// Only saved-profile requests open the settings file, always read-only.
internal static class TransformCommand
{
    public static string Transform(string request, string? settingsPath = null, bool list = false)
    {
        using var document = JsonDocument.Parse(list ? "{}" : request);
        var root = document.RootElement;
        if (list || !root.TryGetProperty("chain", out var chain))
        {
            List<RegexPageStructure> profiles = [];
            List<RegexGroup> groups = [];
            if (settingsPath != null && File.Exists(settingsPath))
            {
                using var stream = new FileStream(settingsPath, FileMode.Open, FileAccess.Read, FileShare.Read | FileShare.Delete);
                using var reader = new StreamReader(stream, Encoding.UTF8);
                using var json = new Newtonsoft.Json.JsonTextReader(reader) { DateParseHandling = Newtonsoft.Json.DateParseHandling.None };
                var settings = JObject.Load(json);
                groups = settings["RegexGroups"]?.ToObject<List<RegexGroup>>() ?? [];
                var raw = settings["RegexCollection"]?.ToObject<List<RegexPageStructure?>>() ?? [];
                profiles = raw.Select(SettingsImportApplyService.NormalizeRegexConfig).ToList();
            }
            return JsonSerializer.Serialize(list ? AgentTextService.List(profiles, groups) :
                AgentTextService.Apply(root, profiles, groups));
        }
        if (root.TryGetProperty("profileIndex", out _) || root.TryGetProperty("profileName", out _))
            throw new ArgumentException("Use a saved profile or an inline chain.");
        string input = root.GetProperty("input").GetString() ?? throw new ArgumentException("Missing input.");
        var items = new List<ChainItem>();
        foreach (var item in chain.EnumerateArray())
        {
            string pattern = item.GetProperty("regex").GetString() ?? throw new ArgumentException("Missing regex.");
            string? replacement = item.TryGetProperty("replace", out var r) ? r.GetString() : "";
            items.Add(new() { RegexExpression = pattern, Replace = replacement });
        }
        string output = RegexTextProcessor.Transform(input, items);
        return JsonSerializer.Serialize(new { output });
    }

    public static int Run(string settingsPath, bool list)
    {
        using var input = new StreamReader(Console.OpenStandardInput(), new UTF8Encoding(false, true));
        using var output = new StreamWriter(Console.OpenStandardOutput(), new UTF8Encoding(false));
        try
        {
            output.WriteLine(Transform(list ? "" : input.ReadToEnd(), settingsPath, list));
            return 0;
        }
        catch (Exception ex)
        {
            output.WriteLine(JsonSerializer.Serialize(new { error = ex.Message }));
            return 2;
        }
    }
}
