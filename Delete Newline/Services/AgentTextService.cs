using System.Text.Json;
using Delete_Newline.Contracts.Structures;

namespace Delete_Newline.Services;

// Both MCP and the offline command take a snapshot of the same profiles used by
// keyboard shortcuts. No dependency on the desktop host, keyboard or clipboard.
internal static class AgentTextService
{
    public static object List(IReadOnlyList<RegexPageStructure> profiles, IReadOnlyList<RegexGroup> groups)
    {
        var names = groups.ToDictionary(g => g.Id, g => g.Name);
        return new
        {
            groups = groups.Select(g => new { groupId = g.Id, name = g.Name }),
            profiles = profiles.Select((p, i) => new
            {
                profileIndex = i, profileName = p.HotkeyName, groupId = p.GroupId,
                groupName = p.GroupId is Guid id ? names.GetValueOrDefault(id) : null,
                comment = p.HotkeyComment, ruleCount = p.RegexChain.ChainItems.Count
            })
        };
    }

    public static object Apply(JsonElement args, IReadOnlyList<RegexPageStructure> profiles,
        IReadOnlyList<RegexGroup> groups, CancellationToken token = default)
    {
        token.ThrowIfCancellationRequested();
        if (!args.TryGetProperty("input", out var text) || text.ValueKind != JsonValueKind.String)
            throw new ArgumentException("input must be a string.");
        string input = text.GetString()!;
        bool byIndex = args.TryGetProperty("profileIndex", out var ix);
        bool byName = args.TryGetProperty("profileName", out var name);
        if (byName == byIndex) throw new ArgumentException("Supply either profileName or profileIndex.");
        if (args.TryGetProperty("chain", out _)) throw new ArgumentException("Use test_regex_chain for inline rules.");

        bool filter = args.TryGetProperty("groupId", out var groupId);
        Guid? group = null;
        if (filter && groupId.ValueKind != JsonValueKind.Null)
        {
            if (groupId.ValueKind != JsonValueKind.String || !groupId.TryGetGuid(out var guid) || !groups.Any(g => g.Id == guid))
                throw new ArgumentException("Unknown groupId.");
            group = guid;
        }
        if (args.TryGetProperty("groupName", out var groupName))
        {
            if (filter || groupName.ValueKind != JsonValueKind.String)
                throw new ArgumentException("Provide only one of groupId and groupName.");
            group = groups.SingleOrDefault(g => string.Equals(g.Name, groupName.GetString(), StringComparison.OrdinalIgnoreCase))?.Id
                ?? throw new ArgumentException("Unknown groupName.");
            filter = true;
        }

        int index;
        if (byIndex)
        {
            if (ix.ValueKind != JsonValueKind.Number || !ix.TryGetInt32(out index) || (uint)index >= profiles.Count ||
                (filter && profiles[index].GroupId != group))
                throw new ArgumentException("No such profile in this group.");
        }
        else
        {
            if (name.ValueKind != JsonValueKind.String) throw new ArgumentException("profileName must be a string.");
            string lookup = name.GetString()!;
            int[] matches = profiles.Select((p, i) => (p, i)).Where(x => (!filter || x.p.GroupId == group)
                && string.Equals(x.p.HotkeyName, lookup, StringComparison.OrdinalIgnoreCase)).Take(2).Select(x => x.i).ToArray();
            if (matches.Length == 0) throw new ArgumentException("Profile not found.");
            if (matches.Length > 1) throw new ArgumentException("Ambiguous profile name. Specify a group or use profileIndex.");
            index = matches[0];
        }
        var profile = profiles[index];
        string output = RegexTextProcessor.Transform(input, profile.RegexChain.ChainItems, token);
        return new
        {
            profileIndex = index, profileName = profile.HotkeyName, groupId = profile.GroupId,
            groupName = groups.FirstOrDefault(g => g.Id == profile.GroupId)?.Name,
            output, changed = output != input
        };
    }
}
