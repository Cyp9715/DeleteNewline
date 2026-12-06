using Delete_Newline.Contracts.Structures;

namespace Delete_Newline.Services.Mcp;

public static class RegexGroups
{
    public static void Validate(IReadOnlyList<RegexGroup> groups, IReadOnlyList<RegexPageStructure> profiles)
    {
        var ids = new HashSet<Guid>();
        var names = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var group in groups)
        {
            if (group == null || group.Id == Guid.Empty || !ids.Add(group.Id))
                throw new ArgumentException("Missing or duplicate group ID.");
            if (string.IsNullOrWhiteSpace(group.Name) || !names.Add(group.Name.Trim()))
                throw new ArgumentException("Choose a non-empty, unique group name.");
        }
        if (profiles.Any(p => p.GroupId is Guid id && !ids.Contains(id)))
            throw new ArgumentException("Unknown group. Read get_regex_groups and use an existing groupId.");
    }

    public static Guid Require(IMcpRegexConfigurationRepository repo, Guid id) =>
        repo.Groups.Any(g => g.Id == id) ? id : throw new ArgumentException($"Group '{id}' does not exist.");

    // Create the group and change its members in a single catalog write. A
    // stale drag must not detach a profile that another client already moved.
    public static async Task<RegexGroup> CombineAsync(IMcpRegexConfigurationRepository repo, int[] indices,
        string prefix, CancellationToken token)
    {
        token.ThrowIfCancellationRequested();
        if (indices.Length < 2 || indices.Distinct().Count() != indices.Length ||
            indices.Any(i => (uint)i >= repo.RegexConfigs.Count || repo.RegexConfigs[i].GroupId != null))
            throw new ArgumentException("Group at least two different ungrouped profiles.");
        var names = repo.Groups.Select(g => g.Name.Trim()).ToHashSet(StringComparer.OrdinalIgnoreCase);
        int suffix = 1;
        while (names.Contains($"{prefix} {suffix}")) suffix++;
        var group = new RegexGroup(Guid.NewGuid(), $"{prefix} {suffix}");
        var profiles = repo.RegexConfigs.ToArray();
        foreach (int index in indices) profiles[index] = profiles[index].WithGroup(group.Id);
        await repo.ReplaceCatalogAsync([.. repo.Groups, group], profiles, token);
        return group;
    }

    public static async Task<RegexGroup> UpsertAsync(IMcpRegexConfigurationRepository repo, Guid? id, string name, CancellationToken token)
    {
        var group = new RegexGroup(id.HasValue ? Require(repo, id.Value) : Guid.NewGuid(), name.Trim());
        var groups = repo.Groups.ToList();
        if (id.HasValue) groups[groups.FindIndex(g => g.Id == id)] = group;
        else groups.Add(group);
        Validate(groups, repo.RegexConfigs);
        await repo.ReplaceCatalogAsync(groups, repo.RegexConfigs, token);
        return group;
    }

    public static Task AssignAsync(IMcpRegexConfigurationRepository repo, Guid? id, int[] indices, CancellationToken token)
    {
        if (id.HasValue) Require(repo, id.Value);
        if (indices.Length == 0 || indices.Any(i => (uint)i >= repo.RegexConfigs.Count))
            throw new ArgumentException("Specify one or more existing profile indices.");
        var profiles = repo.RegexConfigs.ToArray();
        foreach (var index in indices.Distinct()) profiles[index] = profiles[index].WithGroup(id);
        return repo.ReplaceCatalogAsync(repo.Groups, profiles, token);
    }

    public static Task DeleteAsync(IMcpRegexConfigurationRepository repo, Guid id, CancellationToken token)
    {
        Require(repo, id);
        var groups = repo.Groups.Where(g => g.Id != id).ToArray();
        var profiles = repo.RegexConfigs.Select(p => p.GroupId == id ? p.WithGroup(null) : p).ToArray();
        return repo.ReplaceCatalogAsync(groups, profiles, token);
    }
}
