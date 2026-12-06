using System.Text.Json;

namespace Delete_Newline.Services.Mcp;

public sealed partial class DeleteNewlineMcpToolService
{
    private static IEnumerable<McpToolDescriptor> GroupDescriptors()
    {
        yield return new()
        {
            Name = "get_regex_groups", Title = "List profile groups", ReadOnly = true,
            Description = "List stable group IDs, names and member profile indices. Ungrouped profiles have a null groupId.",
            InputSchema = Schema("""{"type":"object","properties":{},"additionalProperties":false}""")
        };
        yield return new()
        {
            Name = "upsert_regex_group", Title = "Create or rename a profile group", Destructive = true,
            Description = "Omit groupId to create a named group. Supply an existing groupId to rename it without changing shortcuts or rules.",
            InputSchema = Schema("""
                {"type":"object","properties":{"name":{"type":"string","minLength":1},"groupId":{"type":"string","format":"uuid"}},
                 "required":["name"],"additionalProperties":false}
                """)
        };
        yield return new()
        {
            Name = "assign_regex_group", Title = "Move profiles to a group", Destructive = true,
            Description = "Move profiles in one transaction. Use global zero-based profileIndices from get_regex_profiles and a groupId from get_regex_groups. Send null to ungroup.",
            InputSchema = Schema("""
                {"type":"object","properties":{"groupId":{"type":["string","null"],"format":"uuid"},
                 "profileIndices":{"type":"array","minItems":1,"uniqueItems":true,"items":{"type":"integer","minimum":0}}},
                 "required":["groupId","profileIndices"],"additionalProperties":false}
                """)
        };
        yield return new()
        {
            Name = "delete_regex_group", Title = "Remove a group and keep its profiles", Destructive = true,
            Description = "Delete only the named group. Its profiles become ungrouped and retain all rules and shortcuts.",
            InputSchema = Schema("""
                {"type":"object","properties":{"groupId":{"type":"string","format":"uuid"}},"required":["groupId"],"additionalProperties":false}
                """)
        };
    }

    private Guid? ReadGroup(JsonElement args, Guid? fallback = null, bool required = false, bool allowNull = true)
    {
        if (GetProperty(args, "groupId") is not { } value)
        {
            if (required) throw new ArgumentException("groupId is required.");
            return fallback;
        }
        if (value.ValueKind == JsonValueKind.Null && allowNull) return null;
        if (value.ValueKind != JsonValueKind.String || !value.TryGetGuid(out var id))
            throw new ArgumentException("Use a groupId from get_regex_groups.");
        return RegexGroups.Require(_regexRepository, id);
    }

    private object[] GroupList()
    {
        var members = _regexRepository.RegexConfigs.Select((p, i) => (p.GroupId, i)).ToLookup(x => x.GroupId, x => x.i);
        return _regexRepository.Groups.Select(g => new { groupId = g.Id, name = g.Name, profileIndices = members[g.Id].ToArray() }).ToArray();
    }

    private async Task<McpToolResult> GroupToolAsync(string tool, JsonElement args, CancellationToken token)
    {
        if (tool == "get_regex_groups")
            return JsonSuccess(new { groups = GroupList(), ungrouped = _regexRepository.RegexConfigs.Select((p,i) => (p,i)).Where(x => x.p.GroupId == null).Select(x => x.i).ToArray() });
        var id = ReadGroup(args, required: tool != "upsert_regex_group", allowNull: tool == "assign_regex_group");
        if (tool == "upsert_regex_group")
        {
            var group = await RegexGroups.UpsertAsync(_regexRepository, id, GetString(args, "name") ?? "", token);
            return JsonSuccess(new { saved = true, groupId = group.Id, name = group.Name });
        }
        if (tool == "delete_regex_group")
        {
            await RegexGroups.DeleteAsync(_regexRepository, id!.Value, token);
            return JsonSuccess(new { deleted = true, groupId = id, profilesPreserved = true });
        }
        if (GetProperty(args,"profileIndices") is not { ValueKind: JsonValueKind.Array } array)
            throw new ArgumentException("profileIndices must be an array.");
        int[] indices = array.EnumerateArray().Select(i => i.ValueKind == JsonValueKind.Number && i.TryGetInt32(out int n) ? n : -1).ToArray();
        await RegexGroups.AssignAsync(_regexRepository, id, indices, token);
        return JsonSuccess(new { saved = true, groupId = id, profileIndices = indices });
    }
}
