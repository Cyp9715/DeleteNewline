using System.Text.Json;
using Delete_Newline.Contracts.Structures;
using Delete_Newline.Core.Services;
using Delete_Newline.Services;
using Delete_Newline.Services.Mcp;
using Newtonsoft.Json.Linq;
using Windows.System;

namespace Delete_Newline.Tests;

public sealed class VersionFourTests
{
    [Fact]
    public async Task DragGroupsAllSelectedProfilesInOneWriteWithoutLosingData()
    {
        var data = new InMemoryRegexConfigurationRepository(Sample("First"), Sample("Second"), Sample("Third"), Sample("Last"));
        await RegexGroups.UpsertAsync(data, null, "그룹 1", default);
        int saves = data.SaveCount;
        var created = await RegexGroups.CombineAsync(data, [2, 0, 3], "그룹", default);
        Assert.Equal("그룹 2", created.Name);
        Assert.Equal(saves + 1, data.SaveCount);
        Assert.Equal(["First", "Second", "Third", "Last"], data.RegexConfigs.Select(p => p.HotkeyName));
        Assert.Null(data.RegexConfigs[1].GroupId);
        foreach (int i in new[] { 0, 2, 3 })
        {
            var p = data.RegexConfigs[i];
            Assert.Equal(created.Id, p.GroupId);
            Assert.Equal("Alt + F1", p.Hotkey.DisplayText);
            Assert.Equal("하나 둘", RegexTextProcessor.Transform(p.InputText, p.RegexChain.ChainItems));
        }
        await RegexGroups.AssignAsync(data, created.Id, [1], default);
        Assert.All(data.RegexConfigs, p => Assert.Equal(created.Id, p.GroupId));
        await RegexGroups.AssignAsync(data, null, [0], default);
        Assert.Null(data.RegexConfigs[0].GroupId);
        Assert.Equal(3, data.RegexConfigs.Count(p => p.GroupId == created.Id));
    }

    [Fact]
    public async Task InvalidOrStaleDragsCannotLeaveEmptyGroupsBehind()
    {
        var data = new InMemoryRegexConfigurationRepository(Sample("A"), Sample("B"), Sample("C"));
        var original = await RegexGroups.CombineAsync(data, [0, 1], "Group", default);
        foreach (int[] indices in new int[][] { [1, 2], [2], [2, 2], [2, 5], [-1, 2] })
            await Assert.ThrowsAsync<ArgumentException>(() => RegexGroups.CombineAsync(data, indices, "Group", default));
        Assert.Equal(original, Assert.Single(data.Groups));
        Assert.Equal(1, data.SaveCount);
        Assert.Null(data.RegexConfigs[2].GroupId);
    }

    [Fact]
    public void SharedEnginePreservesLookbehindAndPatternBackreferences()
    {
        var chain = new ChainItem[] { new() { RegexExpression = @"(?<=ID: )(\w+)-\1\b", Replace = "$1" } };
        Assert.Equal("ID: abc, xy-xy", RegexTextProcessor.Transform("ID: abc-abc, xy-xy", chain));
    }

    [Fact]
    public async Task InvalidGroupReferenceCannotStartMcpOrReplaceCurrentSettings()
    {
        var settings = new InMemoryMcpSettingsRepository();
        var repo = new InMemoryRegexConfigurationRepository(Sample("Keep"));
        var importer = new SettingsImportApplyService(settings, repo);
        var imported = new Dictionary<string, JToken>
        {
            ["McpEnabled"] = true, ["StartupTask"] = true,
            ["RegexCollection"] = new JArray(new JObject { ["GroupId"] = Guid.NewGuid() })
        };
        await Assert.ThrowsAsync<ArgumentException>(() => importer.ApplyAsync(imported));
        Assert.Equal(0, settings.SaveCount);
        Assert.Equal(0, repo.SaveCount);
        Assert.Equal("Keep", repo.RegexConfigs.Single().HotkeyName);
    }

    [Fact]
    public async Task AgentUsesSharedRulesWithoutChangingSamplesHotkeysOrStorage()
    {
        var data = new InMemoryRegexConfigurationRepository(Sample("Clean"), Sample("Clean"));
        var group = await RegexGroups.UpsertAsync(data, null, "Docs", default);
        await RegexGroups.AssignAsync(data, group.Id, [1], default);
        var mcp = new DeleteNewlineMcpToolService(data, new InMemoryMcpSettingsRepository());
        int writes = data.SaveCount;
        Assert.True(mcp.ListTools().Single(t => t.Name == "apply_regex_profile").ReadOnly);
        Assert.True((await Call(mcp, "apply_regex_profile", new { profileName = "Clean", input = "ambiguous" })).IsError);
        Assert.True((await Call(mcp, "apply_regex_profile", new { profileIndex = 0, groupId = group.Id, input = "wrong group" })).IsError);
        Assert.True((await Call(mcp, "apply_regex_profile", new { profileIndex = 1 })).IsError);
        var reply = await Call(mcp, "apply_regex_profile", new { profileName = "clean", groupName = "Docs", input = "가\r\n\n나" });
        Assert.False(reply.IsError, reply.Text);
        var result = reply.StructuredContent!.Value;
        Assert.Equal(1, result.GetProperty("profileIndex").GetInt32());
        Assert.Equal("가 나", result.GetProperty("output").GetString());
        Assert.False(result.TryGetProperty("input", out _));
        Assert.Equal(writes, data.SaveCount);
        Assert.Equal("하나\r\n둘", data.RegexConfigs[1].InputText);
        Assert.Equal("Alt + F1", data.RegexConfigs[1].Hotkey.DisplayText);
    }

    private static RegexPageStructure Sample(string name) => new()
    {
        HotkeyName = name, HotkeyComment = "description", InputText = "하나\r\n둘",
        Hotkey = new() { Key = VirtualKey.F1, Modifiers = VirtualKeyModifiers.Menu },
        RegexChain = new() { ChainItems = [new() { RegexExpression = @"[\r\n]+", Replace = " " }] }
    };

    private static Task<McpToolResult> Call(DeleteNewlineMcpToolService service, string name, object args)
        => service.ExecuteAsync(name, JsonSerializer.SerializeToElement(args), default);

    [Fact]
    public async Task AgentsCanOrganizeAndFilterWithoutRenumberingOrChangingRules()
    {
        var data = new InMemoryRegexConfigurationRepository(Sample("One"), Sample("Two"), Sample("Three"));
        var mcp = new DeleteNewlineMcpToolService(data, new InMemoryMcpSettingsRepository());
        var created = await Call(mcp, "upsert_regex_group", new { name = " 문서 " });
        Assert.False(created.IsError, created.Text);
        var groupId = created.StructuredContent!.Value.GetProperty("groupId").GetGuid();
        Assert.Equal("문서", data.Groups.Single().Name);
        Assert.False((await Call(mcp, "assign_regex_group", new { groupId, profileIndices = new[] { 1, 2 } })).IsError);
        var read = await Call(mcp, "get_regex_profiles", new { groupId });
        var profiles = read.StructuredContent!.Value.GetProperty("profiles");
        Assert.Equal(2, profiles.GetArrayLength());
        Assert.Equal(1, profiles[0].GetProperty("index").GetInt32());
        Assert.Equal("Two", profiles[0].GetProperty("name").GetString());
        Assert.False((await Call(mcp, "upsert_regex_group", new { groupId, name = "Documents" })).IsError);
        Assert.Equal(groupId, data.Groups.Single().Id);
        Assert.False((await Call(mcp, "upsert_regex_profile", new { index = 1, name = "New name" })).IsError);
        Assert.False((await Call(mcp, "insert_regex_chain_item", new { profileIndex = 1, chainIndex = 1, regex = "둘", replace = "two" })).IsError);
        Assert.Equal(groupId, data.RegexConfigs[1].GroupId);
        var groups = (await Call(mcp, "get_regex_groups", new { })).StructuredContent!.Value;
        Assert.Equal(2, groups.GetProperty("groups")[0].GetProperty("profileIndices").GetArrayLength());
        Assert.Equal(0, groups.GetProperty("ungrouped")[0].GetInt32());
        Assert.False((await Call(mcp, "delete_regex_group", new { groupId })).IsError);
        Assert.Empty(data.Groups);
        Assert.Equal(3, data.RegexConfigs.Count);
        Assert.All(data.RegexConfigs, p => Assert.Null(p.GroupId));
        var profile = data.RegexConfigs[1];
        Assert.Equal("하나 two", RegexTextProcessor.Transform(profile.InputText, profile.RegexChain.ChainItems));
        Assert.Equal("Alt + F1", profile.Hotkey.DisplayText);
    }

    [Fact]
    public async Task FailedGroupMutationsLeaveEveryMemberAndSaveCountIntact()
    {
        var data = new InMemoryRegexConfigurationRepository(Sample("A"), Sample("B"));
        var mcp = new DeleteNewlineMcpToolService(data, new InMemoryMcpSettingsRepository());
        var group = await RegexGroups.UpsertAsync(data, null, "PDF", default);
        Assert.True((await Call(mcp, "upsert_regex_group", new { name = " pdf " })).IsError);
        Assert.True((await Call(mcp, "upsert_regex_group", new { groupId = Guid.NewGuid(), name = "Unknown" })).IsError);
        Assert.True((await Call(mcp, "assign_regex_group", new { groupId = group.Id, profileIndices = new[] { 1, 99 } })).IsError);
        Assert.True((await Call(mcp, "assign_regex_group", new { profileIndices = new[] { 1 } })).IsError);
        Assert.True((await Call(mcp, "delete_regex_group", new { groupId = (Guid?)null })).IsError);
        Assert.True((await Call(mcp, "upsert_regex_profile", new { index = 1, groupId = "missing" })).IsError);
        Assert.Equal(1, data.SaveCount);
        Assert.All(data.RegexConfigs, p => Assert.Null(p.GroupId));
    }

    [Fact]
    public async Task NewProfileAndExplicitUngroupUseTheSameStableId()
    {
        var data = new InMemoryRegexConfigurationRepository();
        var mcp = new DeleteNewlineMcpToolService(data, new InMemoryMcpSettingsRepository());
        var group = await RegexGroups.UpsertAsync(data, null, "Web", default);
        var create = await Call(mcp, "upsert_regex_profile", new { name = "URL", chain = Array.Empty<object>(), groupId = group.Id });
        Assert.False(create.IsError, create.Text);
        Assert.Equal(group.Id, data.RegexConfigs.Single().GroupId);
        Assert.False((await Call(mcp, "upsert_regex_profile", new { index = 0, groupId = (Guid?)null })).IsError);
        Assert.Null(data.RegexConfigs.Single().GroupId);
        Assert.Single(data.Groups);
    }

    [Fact]
    public async Task GroupAndProfileRoundTripInOneAtomicSettingsDocument()
    {
        var directory = Directory.CreateTempSubdirectory("DeleteNewline-");
        try
        {
            var file = new SettingsFileService(new FileService(), directory.FullName);
            await file.InitializeAsync();
            var group = new RegexGroup(Guid.NewGuid(), "발행일");
            var profile = Sample("2026-12-06T00:00:00Z").WithGroup(group.Id);
            await file.SaveSettingAsync("TopMost", true);
            await file.SaveCatalogAsync([group], [profile]);
            string path = Path.Combine(directory.FullName, "Settings.json");
            byte[] before = await File.ReadAllBytesAsync(path);
            var args = JsonSerializer.Serialize(new { profileName = profile.HotkeyName, groupName = group.Name, input = "가\n나" });
            using var cli = JsonDocument.Parse(TransformCommand.Transform(args, path));
            Assert.Equal("가 나", cli.RootElement.GetProperty("output").GetString());
            using var listing = JsonDocument.Parse(TransformCommand.Transform("", path, list: true));
            var listed = listing.RootElement.GetProperty("profiles")[0];
            Assert.Equal(group.Id, listed.GetProperty("groupId").GetGuid());
            Assert.False(listed.TryGetProperty("inputText", out _));
            Assert.Equal(before, await File.ReadAllBytesAsync(path));
            var second = new SettingsFileService(new FileService(), directory.FullName);
            await second.InitializeAsync();
            Assert.True(second.ReadSetting<bool>("TopMost"));
            Assert.Equal(group, second.ReadSetting<RegexGroup[]>("RegexGroups")!.Single());
            var saved = second.ReadSetting<RegexPageStructure[]>("RegexCollection")!.Single();
            Assert.Equal(group.Id, saved.GroupId);
            Assert.Equal(profile.HotkeyName, saved.HotkeyName);
            Assert.Equal(profile.InputText, saved.InputText);
            Assert.Equal(profile.Hotkey.DisplayText, saved.Hotkey.DisplayText);
            var repo = new InMemoryRegexConfigurationRepository();
            var importer = new SettingsImportApplyService(new InMemoryMcpSettingsRepository(), repo);
            await importer.ApplyAsync(second.GetAllSettingsSnapshot());
            Assert.Equal(group.Id, repo.RegexConfigs.Single().GroupId);
            await importer.ApplyAsync(new Dictionary<string,JToken> { ["RegexCollection"] = JArray.Parse("""[{"HotkeyName":"Legacy"}]""") });
            Assert.Empty(repo.Groups);
            Assert.Null(repo.RegexConfigs.Single().GroupId);
        }
        finally { directory.Delete(true); }
    }

    [Fact]
    public void SkillInstallerIsIdempotentAndPreservesUserEdits()
    {
        var directory = Directory.CreateTempSubdirectory("DeleteNewline-");
        try
        {
            string target = Path.Combine(directory.FullName, "skills", "DeleteNewline");
            File.WriteAllText(Path.Combine(directory.FullName, "SKILL.md"), "bundled");
            File.WriteAllText(Path.Combine(directory.FullName, "Invoke-DeleteNewline.ps1"), "# helper");
            Assert.True(SkillInstaller.Install(directory.FullName, target));
            File.WriteAllText(Path.Combine(target, "SKILL.md"), "my changes");
            Assert.False(SkillInstaller.Install(directory.FullName, target));
            Assert.Equal("my changes", File.ReadAllText(Path.Combine(target, "SKILL.md")));
            Assert.Equal("# helper", File.ReadAllText(Path.Combine(target, "Invoke-DeleteNewline.ps1")));
        }
        finally { directory.Delete(true); }
    }

    [Theory]
    [InlineData("제목\r\n본문|셋", @"[\r\n]+", " ", "제목 본문|셋")]
    [InlineData("a1 b2", @"([a-z])(\d)", @"$2\t$1", "1\ta 2\tb")]
    [InlineData("test", ".*", "", "")]
    public void SkillUsesDesktopRegexSemantics(string input, string regex, string replace, string expected)
    {
        string json = JsonSerializer.Serialize(new { input, chain = new[] { new { regex, replace } } });
        using var output = JsonDocument.Parse(TransformCommand.Transform(json));
        Assert.Equal(expected, output.RootElement.GetProperty("output").GetString());
    }

    [Fact]
    public void SkillDoesNotReturnErrorsAsTransformedText()
    {
        Assert.ThrowsAny<ArgumentException>(() => TransformCommand.Transform("""{"input":"abc","chain":[{"regex":"a","replace":"b"},{"regex":"("}]}"""));
    }
}
