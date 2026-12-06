using System.Drawing;
using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Text.Json;
using System.Xml.Linq;
using Delete_Newline.Contracts.Structures;
using Delete_Newline.Helpers;
using Delete_Newline.Services;
using Delete_Newline.Services.Mcp;
using Windows.Globalization;
using Windows.System;

namespace Delete_Newline.Tests;

public sealed class DeleteNewlineMcpToolServiceTests
{
    [Fact]
    public void ListTools_ExposesStandardMcpToolNames()
    {
        var regexRepository = new InMemoryRegexConfigurationRepository();
        var settingsRepository = new InMemoryMcpSettingsRepository();
        var service = new DeleteNewlineMcpToolService(regexRepository, settingsRepository);

        var toolNames = service.ListTools().Select(tool => tool.Name).ToArray();

        Assert.Contains("get_regex_profiles", toolNames);
        Assert.Contains("upsert_regex_profile", toolNames);
        Assert.Contains("insert_regex_chain_item", toolNames);
        Assert.Contains("update_regex_chain_item", toolNames);
        Assert.Contains("delete_regex_chain_item", toolNames);
        Assert.Contains("delete_regex_profile", toolNames);
        Assert.Contains("test_regex_chain", toolNames);
        Assert.Contains("get_app_settings", toolNames);
        Assert.Contains("set_app_setting", toolNames);
        Assert.Equal(14, toolNames.Length);
        Assert.Contains("apply_regex_profile", toolNames);
        Assert.All(toolNames, name => Assert.Matches("^[a-z0-9_]+$", name));
    }

    [Fact]
    public async Task UpsertRegexProfile_ReplacesExistingChainAndPersistsImmediately()
    {
        var existing = new RegexPageStructure
        {
            HotkeyName = "Browser cleanup",
            HotkeyComment = "old comment"
        };
        existing.RegexChain.ChainItems.Add(new ChainItem { RegexExpression = "old", Replace = "x" });

        var regexRepository = new InMemoryRegexConfigurationRepository(existing);
        var settingsRepository = new InMemoryMcpSettingsRepository();
        var service = new DeleteNewlineMcpToolService(regexRepository, settingsRepository);

        using var arguments = JsonDocument.Parse("""
        {
          "index": 0,
          "name": "Browser cleanup",
          "comment": "Normalize whitespace copied from browser",
          "chain": [
            { "regex": "\\s+", "replace": " " },
            { "regex": "^\\s+|\\s+$", "replace": "" }
          ]
        }
        """);

        var result = await service.ExecuteAsync("upsert_regex_profile", arguments.RootElement, CancellationToken.None);

        Assert.False(result.IsError, result.Text);
        Assert.Equal(1, regexRepository.SaveCount);
        Assert.Single(regexRepository.RegexConfigs);
        Assert.Equal("Normalize whitespace copied from browser", regexRepository.RegexConfigs[0].HotkeyComment);
        Assert.Equal(2, regexRepository.RegexConfigs[0].RegexChain.ChainItems.Count);
        Assert.Equal("\\s+", regexRepository.RegexConfigs[0].RegexChain.ChainItems[0].RegexExpression);
        Assert.Equal(" ", regexRepository.RegexConfigs[0].RegexChain.ChainItems[0].Replace);
    }

    [Fact]
    public async Task UpsertRegexProfile_AcceptsHotkeyAndInputTextAndPersistsImmediately()
    {
        var regexRepository = new InMemoryRegexConfigurationRepository();
        var settingsRepository = new InMemoryMcpSettingsRepository();
        var service = new DeleteNewlineMcpToolService(regexRepository, settingsRepository);

        using var arguments = JsonDocument.Parse("""
        {
          "name": "Quote cleanup",
          "comment": "Normalize quoted text",
          "inputText": "hello---world",
          "hotkey": {
            "modifiers": ["Control", "Shift"],
            "key": "Q"
          },
          "chain": [
            { "regex": "-+", "replace": " " }
          ]
        }
        """);

        var result = await service.ExecuteAsync("upsert_regex_profile", arguments.RootElement, CancellationToken.None);

        Assert.False(result.IsError, result.Text);
        Assert.Equal(1, regexRepository.SaveCount);
        Assert.Single(regexRepository.RegexConfigs);
        RegexPageStructure saved = regexRepository.RegexConfigs[0];
        Assert.Equal("hello---world", saved.InputText);
        Assert.Equal(VirtualKeyModifiers.Control | VirtualKeyModifiers.Shift, saved.Hotkey.Modifiers);
        Assert.Equal(VirtualKey.Q, saved.Hotkey.Key);
    }

    [Fact]
    public async Task UpsertRegexProfile_TreatsDigitHotkeyStringAsKeyboardNumberKey()
    {
        var regexRepository = new InMemoryRegexConfigurationRepository();
        var settingsRepository = new InMemoryMcpSettingsRepository();
        var service = new DeleteNewlineMcpToolService(regexRepository, settingsRepository);

        using var arguments = JsonDocument.Parse("""
        {
          "name": "Numeric hotkey",
          "hotkey": "Alt+1",
          "chain": []
        }
        """);

        var result = await service.ExecuteAsync("upsert_regex_profile", arguments.RootElement, CancellationToken.None);

        Assert.False(result.IsError, result.Text);
        Assert.Equal(VirtualKeyModifiers.Menu, regexRepository.RegexConfigs[0].Hotkey.Modifiers);
        Assert.Equal(VirtualKey.Number1, regexRepository.RegexConfigs[0].Hotkey.Key);
        Assert.Equal("Alt + 1", regexRepository.RegexConfigs[0].Hotkey.DisplayText);
    }

    [Fact]
    public void ListTools_GuidesModelsToUseNamedNumberHotkeysInsteadOfRawIntegers()
    {
        var regexRepository = new InMemoryRegexConfigurationRepository();
        var settingsRepository = new InMemoryMcpSettingsRepository();
        var service = new DeleteNewlineMcpToolService(regexRepository, settingsRepository);

        McpToolDescriptor upsertTool = service.ListTools().Single(tool => tool.Name == "upsert_regex_profile");

        AssertHotkeyKeySchemaGuidesModelsToNamedAndCommonKeys(upsertTool);
    }

    [Fact]
    public async Task RegexChainTools_InsertUpdateAndDeleteSingleRulesWithoutRebuildingWholeProfile()
    {
        var existing = new RegexPageStructure
        {
            HotkeyName = "Cleanup",
            HotkeyComment = "profile used by MCP"
        };
        existing.RegexChain.ChainItems.Add(new ChainItem { RegexExpression = "one", Replace = "1" });
        existing.RegexChain.ChainItems.Add(new ChainItem { RegexExpression = "three", Replace = "3" });

        var regexRepository = new InMemoryRegexConfigurationRepository(existing);
        var settingsRepository = new InMemoryMcpSettingsRepository();
        var service = new DeleteNewlineMcpToolService(regexRepository, settingsRepository);

        using var insertArguments = JsonDocument.Parse("""
        {
          "profileIndex": 0,
          "chainIndex": 1,
          "regex": "two",
          "replace": "2"
        }
        """);
        McpToolResult insertResult = await service.ExecuteAsync("insert_regex_chain_item", insertArguments.RootElement, CancellationToken.None);

        Assert.False(insertResult.IsError, insertResult.Text);
        Assert.Equal(["one", "two", "three"], regexRepository.RegexConfigs[0].RegexChain.ChainItems.Select(item => item.RegexExpression));
        Assert.Equal(["1", "2", "3"], regexRepository.RegexConfigs[0].RegexChain.ChainItems.Select(item => item.Replace));

        using var updateArguments = JsonDocument.Parse("""
        {
          "profileIndex": 0,
          "chainIndex": 1,
          "regex": "two+",
          "replace": "TWO"
        }
        """);
        McpToolResult updateResult = await service.ExecuteAsync("update_regex_chain_item", updateArguments.RootElement, CancellationToken.None);

        Assert.False(updateResult.IsError, updateResult.Text);
        Assert.Equal("two+", regexRepository.RegexConfigs[0].RegexChain.ChainItems[1].RegexExpression);
        Assert.Equal("TWO", regexRepository.RegexConfigs[0].RegexChain.ChainItems[1].Replace);

        using var deleteArguments = JsonDocument.Parse("""
        {
          "profileIndex": 0,
          "chainIndex": 0
        }
        """);
        McpToolResult deleteResult = await service.ExecuteAsync("delete_regex_chain_item", deleteArguments.RootElement, CancellationToken.None);

        Assert.False(deleteResult.IsError, deleteResult.Text);
        Assert.Equal(["two+", "three"], regexRepository.RegexConfigs[0].RegexChain.ChainItems.Select(item => item.RegexExpression));
        Assert.Equal(3, regexRepository.SaveCount);
    }

    [Fact]
    public void ListTools_DescribesIndexSafeRegexChainEditingWorkflow()
    {
        var regexRepository = new InMemoryRegexConfigurationRepository();
        var settingsRepository = new InMemoryMcpSettingsRepository();
        var service = new DeleteNewlineMcpToolService(regexRepository, settingsRepository);

        var tools = service.ListTools();
        string[] toolNames = tools.Select(tool => tool.Name).ToArray();

        Assert.Contains("insert_regex_chain_item", toolNames);
        Assert.Contains("update_regex_chain_item", toolNames);
        Assert.Contains("delete_regex_chain_item", toolNames);

        McpToolDescriptor insertTool = tools.Single(tool => tool.Name == "insert_regex_chain_item");
        Assert.Contains("shifts", insertTool.Description, StringComparison.OrdinalIgnoreCase);
        Assert.Contains("get_regex_profiles", insertTool.Description);
        Assert.Contains("test_regex_chain", insertTool.Description);
        Assert.Contains("profileIndex", insertTool.InputSchema.GetRawText());
        Assert.Contains("chainIndex", insertTool.InputSchema.GetRawText());
    }

    [Fact]
    public async Task TestRegexChain_UsesSameReplacementSemanticsAsRuntimeRegexService()
    {
        var regexRepository = new InMemoryRegexConfigurationRepository();
        var settingsRepository = new InMemoryMcpSettingsRepository();
        var service = new DeleteNewlineMcpToolService(regexRepository, settingsRepository);

        using var arguments = JsonDocument.Parse("""
        {
          "input": "first,second",
          "chain": [
            { "regex": ",", "replace": "\\n" }
          ]
        }
        """);

        McpToolResult result = await service.ExecuteAsync("test_regex_chain", arguments.RootElement, CancellationToken.None);

        Assert.False(result.IsError, result.Text);
        Assert.Equal("first\nsecond", result.StructuredContent!.Value.GetProperty("output").GetString());
    }

    [Fact]
    public async Task SetAppSetting_AcceptsMcpPortAndStringSettings()
    {
        var regexRepository = new InMemoryRegexConfigurationRepository();
        var settingsRepository = new InMemoryMcpSettingsRepository();
        var service = new DeleteNewlineMcpToolService(regexRepository, settingsRepository);

        using var portArguments = JsonDocument.Parse("""
        {
          "key": "McpPort",
          "value": 40333
        }
        """);
        using var themeArguments = JsonDocument.Parse("""
        {
          "key": "Theme",
          "value": "Dark"
        }
        """);

        var portResult = await service.ExecuteAsync("set_app_setting", portArguments.RootElement, CancellationToken.None);
        var themeResult = await service.ExecuteAsync("set_app_setting", themeArguments.RootElement, CancellationToken.None);

        Assert.False(portResult.IsError, portResult.Text);
        Assert.False(themeResult.IsError, themeResult.Text);
        Assert.Equal(40333, settingsRepository.GetValue<int>("McpPort"));
        Assert.Equal("Dark", settingsRepository.GetValue<string>("Theme"));
        Assert.Equal(2, settingsRepository.SaveCount);
    }

    [Theory]
    [InlineData("{\"key\":\"McpPort\",\"value\":0}")]
    [InlineData("{\"key\":\"McpPort\",\"value\":65536}")]
    [InlineData("{\"key\":\"McpPort\",\"value\":12.5}")]
    [InlineData("{\"key\":\"McpPort\",\"value\":\"40333\"}")]
    public async Task SetAppSetting_RejectsInvalidMcpPortValues(string json)
    {
        var regexRepository = new InMemoryRegexConfigurationRepository();
        var settingsRepository = new InMemoryMcpSettingsRepository();
        var service = new DeleteNewlineMcpToolService(regexRepository, settingsRepository);

        using var arguments = JsonDocument.Parse(json);

        var result = await service.ExecuteAsync("set_app_setting", arguments.RootElement, CancellationToken.None);

        Assert.True(result.IsError);
        Assert.Contains("McpPort", result.Text);
        Assert.Null(settingsRepository.GetValue("McpPort"));
    }

    [Fact]
    public async Task SetAppSetting_RejectsUnsupportedSettingKeys()
    {
        var regexRepository = new InMemoryRegexConfigurationRepository();
        var settingsRepository = new InMemoryMcpSettingsRepository();
        var service = new DeleteNewlineMcpToolService(regexRepository, settingsRepository);

        using var arguments = JsonDocument.Parse("""
        {
          "key": "UnexpectedSetting",
          "value": true
        }
        """);

        var result = await service.ExecuteAsync("set_app_setting", arguments.RootElement, CancellationToken.None);

        Assert.True(result.IsError);
        Assert.Contains("Unsupported setting key", result.Text);
        Assert.Null(settingsRepository.GetValue("UnexpectedSetting"));
    }

    [Fact]
    public async Task SetAppSetting_RejectsMcpPortChangeWhenMcpServerIsEnabled()
    {
        var regexRepository = new InMemoryRegexConfigurationRepository();
        var settingsRepository = new InMemoryMcpSettingsRepository();
        var service = new DeleteNewlineMcpToolService(regexRepository, settingsRepository);
        await settingsRepository.SetBooleanAsync("McpEnabled", true, CancellationToken.None);
        await settingsRepository.SetValueAsync("McpPort", 39333, CancellationToken.None);

        using var arguments = JsonDocument.Parse("""
        {
          "key": "McpPort",
          "value": 40333
        }
        """);

        var result = await service.ExecuteAsync("set_app_setting", arguments.RootElement, CancellationToken.None);

        Assert.True(result.IsError);
        Assert.Contains("disabled", result.Text, StringComparison.OrdinalIgnoreCase);
        Assert.Equal(39333, settingsRepository.GetValue<int>("McpPort"));
    }

    [Fact]
    public async Task SetAppSetting_ChangesMcpEnabledAndPersistsImmediately()
    {
        var regexRepository = new InMemoryRegexConfigurationRepository();
        var settingsRepository = new InMemoryMcpSettingsRepository();
        var service = new DeleteNewlineMcpToolService(regexRepository, settingsRepository);

        using var arguments = JsonDocument.Parse("""
        {
          "key": "McpEnabled",
          "value": true
        }
        """);

        var result = await service.ExecuteAsync("set_app_setting", arguments.RootElement, CancellationToken.None);

        Assert.False(result.IsError, result.Text);
        Assert.True(settingsRepository.GetBoolean("McpEnabled"));
        Assert.Equal(1, settingsRepository.SaveCount);
    }

    [Fact]
    public void HotkeyStructure_NotifiesDisplayTextWhenHotkeyPartsChange()
    {
        HotkeyStructure hotkey = new();
        List<string?> changedProperties = [];
        hotkey.PropertyChanged += (_, e) => changedProperties.Add(e.PropertyName);

        hotkey.Modifiers = VirtualKeyModifiers.Control | VirtualKeyModifiers.Shift;
        hotkey.Key = VirtualKey.S;

        Assert.Equal("Ctrl + Shift + S", hotkey.DisplayText);
        Assert.Contains(nameof(HotkeyStructure.DisplayText), changedProperties);
        Assert.True(changedProperties.Count(propertyName => propertyName == nameof(HotkeyStructure.DisplayText)) >= 2);
    }

    [Theory]
    [InlineData(VirtualKey.Number1, "Ctrl + 1")]
    [InlineData(VirtualKey.Back, "Ctrl + Backspace")]
    [InlineData(VirtualKey.Left, "Ctrl + Left Arrow")]
    [InlineData(VirtualKey.Up, "Ctrl + Up Arrow")]
    [InlineData(VirtualKey.Right, "Ctrl + Right Arrow")]
    [InlineData(VirtualKey.Down, "Ctrl + Down Arrow")]
    [InlineData(VirtualKey.PageUp, "Ctrl + Page Up")]
    [InlineData(VirtualKey.PageDown, "Ctrl + Page Down")]
    [InlineData(VirtualKey.Space, "Ctrl + Space")]
    [InlineData(VirtualKey.Enter, "Ctrl + Enter")]
    public void HotkeyFormatter_DisplaysCommonKeysIntuitively(VirtualKey key, string expectedDisplayText)
    {
        Assert.Equal(expectedDisplayText, HotkeyFormatter.GetDisplayText(VirtualKeyModifiers.Control, key));
    }

    [Theory]
    [InlineData(0xBA, "Ctrl + ;", "Semicolon")]
    [InlineData(0xBB, "Ctrl + =", "Equals")]
    [InlineData(0xBC, "Ctrl + ,", "Comma")]
    [InlineData(0xBD, "Ctrl + -", "Minus")]
    [InlineData(0xBE, "Ctrl + .", "Period")]
    [InlineData(0xBF, "Ctrl + /", "Slash")]
    [InlineData(0xC0, "Ctrl + `", "Backtick")]
    [InlineData(0xDB, "Ctrl + [", "LeftBracket")]
    [InlineData(0xDC, "Ctrl + \\", "Backslash")]
    [InlineData(0xDD, "Ctrl + ]", "RightBracket")]
    [InlineData(0xDE, "Ctrl + '", "Quote")]
    public void HotkeyFormatter_DisplaysOemKeysAsConciseSymbols(int keyValue, string expectedDisplayText, string expectedKeyText)
    {
        VirtualKey key = (VirtualKey)keyValue;

        Assert.Equal(expectedDisplayText, HotkeyFormatter.GetDisplayText(VirtualKeyModifiers.Control, key));
        Assert.Equal(expectedKeyText, HotkeyFormatter.GetKeyText(key));
    }

    [Fact]
    public async Task McpHotkeyDtos_FormatRawVirtualKeyCodesThroughUnifiedKeyText()
    {
        var existing = new RegexPageStructure
        {
            HotkeyName = "Backtick profile",
            Hotkey = new HotkeyStructure
            {
                Modifiers = VirtualKeyModifiers.Control,
                Key = (VirtualKey)0xC0
            }
        };
        var regexRepository = new InMemoryRegexConfigurationRepository(existing);
        var settingsRepository = new InMemoryMcpSettingsRepository();
        var service = new DeleteNewlineMcpToolService(regexRepository, settingsRepository);

        using var arguments = JsonDocument.Parse("{}");

        McpToolResult result = await service.ExecuteAsync("get_regex_profiles", arguments.RootElement, CancellationToken.None);

        Assert.False(result.IsError, result.Text);
        JsonElement hotkey = result.StructuredContent!.Value.GetProperty("profiles")[0].GetProperty("hotkey");
        Assert.Equal("Ctrl + `", hotkey.GetProperty("display").GetString());
        Assert.Equal("Backtick", hotkey.GetProperty("key").GetString());
        Assert.Equal(0xC0, hotkey.GetProperty("keyValue").GetInt32());
    }

    [Fact]
    public void McpHotkeyParsing_UsesTheSharedHotkeyFormatterSolution()
    {
        string mcpToolService = File.ReadAllText(LocateSourceFile("Delete Newline", "Services", "Mcp", "DeleteNewlineMcpToolService.cs"));

        Assert.Contains("HotkeyFormatter.ParseHotkeyText", mcpToolService);
        Assert.Contains("HotkeyFormatter.ParseKeyText", mcpToolService);
        Assert.DoesNotContain("NormalizeVirtualKeyText", mcpToolService);
    }

    [Fact]
    public void McpPortPolicy_DefaultsMcpServerOffAndUsesBlankPortDisplayUntilExplicitlyConfigured()
    {
        Assert.False(McpPortPolicy.DefaultEnabled);
        Assert.True(double.IsNaN(McpPortPolicy.ToDisplayPortValue(McpPortPolicy.DefaultPort, isMcpEnabled: false, hasExplicitPort: false)));
        Assert.Equal(McpPortPolicy.DefaultPort, McpPortPolicy.ToDisplayPortValue(McpPortPolicy.DefaultPort, isMcpEnabled: true, hasExplicitPort: false));
        Assert.Equal(McpPortPolicy.DefaultPort, McpPortPolicy.ToDisplayPortValue(McpPortPolicy.DefaultPort, isMcpEnabled: false, hasExplicitPort: true));
    }

    [Fact]
    public void RegexProfileFilter_FiltersByHotkeyNameCaseInsensitivelyAndRestoresAllForEmptySearch()
    {
        RegexPageStructure[] profiles =
        [
            new() { HotkeyName = "Markdown Cleanup" },
            new() { HotkeyName = "URL Cleaner" },
            new() { HotkeyName = "URL Normalize" }
        ];

        string[] matchedNames = RegexProfileFilter.FilterByName(profiles, "mark")
            .Select(profile => profile.HotkeyName)
            .ToArray();
        string[] allNames = RegexProfileFilter.FilterByName(profiles, string.Empty)
            .Select(profile => profile.HotkeyName)
            .ToArray();

        Assert.Equal(["Markdown Cleanup"], matchedNames);
        Assert.Equal(["Markdown Cleanup", "URL Cleaner", "URL Normalize"], allNames);
    }

    [Fact]
    public async Task LocalHttpServer_HandlesInitializeAndToolsListOverMcpJsonRpc()
    {
        var regexRepository = new InMemoryRegexConfigurationRepository();
        var settingsRepository = new InMemoryMcpSettingsRepository();
        var toolService = new DeleteNewlineMcpToolService(regexRepository, settingsRepository);
        var server = new LocalMcpHttpServerService(toolService);
        int port = GetFreeTcpPort();

        await server.StartAsync(port);
        try
        {
            using HttpClient client = new()
            {
                Timeout = TimeSpan.FromSeconds(5)
            };

            using JsonDocument initialize = await PostJsonRpcAsync(client, port, """
            {
              "jsonrpc": "2.0",
              "id": 1,
              "method": "initialize",
              "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "delete-newline-tests", "version": "1.0" }
              }
            }
            """);

            JsonElement initializeResult = initialize.RootElement.GetProperty("result");
            Assert.Equal("2025-06-18", initializeResult.GetProperty("protocolVersion").GetString());
            Assert.Equal("delete-newline", initializeResult.GetProperty("serverInfo").GetProperty("name").GetString());
            Assert.True(initializeResult.GetProperty("capabilities").TryGetProperty("tools", out _));

            string instructions = initializeResult.GetProperty("instructions").GetString()!;
            Assert.Contains("system-wide hotkey tool", instructions);
            Assert.Contains("selected text", instructions);
            Assert.Contains("regex rules", instructions);
            Assert.Contains("clipboard", instructions);
            Assert.Contains("Suggested workflow", instructions);
            Assert.Contains("get_regex_profiles", instructions);
            Assert.Contains("test_regex_chain", instructions);
            Assert.Contains("insert_regex_chain_item", instructions);
            Assert.DoesNotContain("recommendedTool", instructions);
            Assert.Contains("McpPort", instructions);
            Assert.Contains("UTF-8", instructions);
            Assert.Contains("PowerShell", instructions);
            Assert.Contains("ANSI", instructions);
            Assert.Contains("Number0", instructions);
            Assert.Contains("Number9", instructions);
            Assert.Contains("Do not send JSON numbers", instructions);

            using JsonDocument tools = await PostJsonRpcAsync(client, port, """
            {
              "jsonrpc": "2.0",
              "id": 2,
              "method": "tools/list",
              "params": {}
            }
            """);

            JsonElement[] listedTools = tools.RootElement
                .GetProperty("result")
                .GetProperty("tools")
                .EnumerateArray()
                .ToArray();
            string[] toolNames = listedTools.Select(tool => tool.GetProperty("name").GetString()!).ToArray();

            Assert.Contains("get_regex_profiles", toolNames);
            Assert.Contains("set_app_setting", toolNames);

            JsonElement getProfilesAnnotations = listedTools.Single(tool => tool.GetProperty("name").GetString() == "get_regex_profiles").GetProperty("annotations");
            Assert.True(getProfilesAnnotations.GetProperty("readOnlyHint").GetBoolean());
            Assert.False(getProfilesAnnotations.GetProperty("destructiveHint").GetBoolean());
            Assert.True(getProfilesAnnotations.GetProperty("idempotentHint").GetBoolean());
            Assert.False(getProfilesAnnotations.GetProperty("openWorldHint").GetBoolean());

            JsonElement upsertAnnotations = listedTools.Single(tool => tool.GetProperty("name").GetString() == "upsert_regex_profile").GetProperty("annotations");
            Assert.False(upsertAnnotations.GetProperty("readOnlyHint").GetBoolean());
            Assert.True(upsertAnnotations.GetProperty("destructiveHint").GetBoolean());
        }
        finally
        {
            await server.StopAsync();
        }
    }

    [Fact]
    public async Task LocalHttpServer_CleansResourcesWhenStartFails()
    {
        var regexRepository = new InMemoryRegexConfigurationRepository();
        var settingsRepository = new InMemoryMcpSettingsRepository();
        var toolService = new DeleteNewlineMcpToolService(regexRepository, settingsRepository);
        var server = new LocalMcpHttpServerService(toolService);

        TcpListener blocker = new(IPAddress.Loopback, 0);
        blocker.Start();
        int port = ((IPEndPoint)blocker.LocalEndpoint).Port;

        await Assert.ThrowsAsync<SocketException>(() => server.StartAsync(port));
        Assert.False(server.IsRunning);

        blocker.Stop();
        await server.StartAsync(port);
        try
        {
            Assert.True(server.IsRunning);
        }
        finally
        {
            await server.StopAsync();
        }
    }

    [Fact]
    public async Task SettingsImportApplyService_RejectsInvalidMcpPortBeforeChangingRuntimeState()
    {
        var regexRepository = new InMemoryRegexConfigurationRepository();
        var settingsRepository = new InMemoryMcpSettingsRepository();
        await settingsRepository.SetValueAsync("McpEnabled", true, CancellationToken.None);
        await settingsRepository.SetValueAsync("McpPort", 39333, CancellationToken.None);
        var service = new SettingsImportApplyService(settingsRepository, regexRepository);

        var importedSettings = Newtonsoft.Json.Linq.JObject.Parse("""
        {
          "McpPort": 70000,
          "McpEnabled": true
        }
        """).ToObject<Dictionary<string, Newtonsoft.Json.Linq.JToken>>()!;

        await Assert.ThrowsAsync<ArgumentOutOfRangeException>(() => service.ApplyAsync(importedSettings, CancellationToken.None));
        Assert.True(settingsRepository.GetBoolean("McpEnabled"));
        Assert.Equal(39333, settingsRepository.GetValue<int>("McpPort"));
    }

    [Fact]
    public async Task SettingsImportApplyService_AppliesImportedSettingsToRuntimeRepositoriesWithoutRestart()
    {
        var oldProfile = new RegexPageStructure
        {
            HotkeyName = "Old profile",
            HotkeyComment = "before import"
        };
        oldProfile.RegexChain.ChainItems.Add(new ChainItem { RegexExpression = "old", Replace = "" });

        var regexRepository = new InMemoryRegexConfigurationRepository(oldProfile);
        var settingsRepository = new InMemoryMcpSettingsRepository();
        await settingsRepository.SetValueAsync("McpEnabled", true, CancellationToken.None);
        await settingsRepository.SetValueAsync("McpPort", 39333, CancellationToken.None);
        var service = new SettingsImportApplyService(settingsRepository, regexRepository);

        var importedSettings = Newtonsoft.Json.Linq.JObject.Parse("""
        {
          "Notification": false,
          "StartOnTray": true,
          "TopMost": true,
          "AppBackgroundRequestedTheme": "Dark",
          "Localization": "ko-KR",
          "McpPort": 40333,
          "McpEnabled": true,
          "RegexCollection": [
            {
              "HotkeyName": "Imported cleanup",
              "HotkeyComment": "after import",
              "InputText": "hello---world",
              "Hotkey": { "Modifiers": "Control, Shift", "Key": "Q" },
              "RegexChain": {
                "ChainItems": [
                  { "RegexExpression": "-+", "Replace": " " }
                ]
              }
            }
          ]
        }
        """).ToObject<Dictionary<string, Newtonsoft.Json.Linq.JToken>>()!;

        await service.ApplyAsync(importedSettings, CancellationToken.None);

        Assert.False(settingsRepository.GetBoolean("Notification"));
        Assert.True(settingsRepository.GetBoolean("StartOnTray"));
        Assert.True(settingsRepository.GetBoolean("TopMost"));
        Assert.Equal("Dark", settingsRepository.GetValue<string>("AppBackgroundRequestedTheme"));
        Assert.Equal("ko-KR", settingsRepository.GetValue<string>("Localization"));
        Assert.Equal(40333, settingsRepository.GetValue<int>("McpPort"));
        Assert.True(settingsRepository.GetBoolean("McpEnabled"));

        RegexPageStructure importedProfile = Assert.Single(regexRepository.RegexConfigs);
        Assert.Equal("Imported cleanup", importedProfile.HotkeyName);
        Assert.Equal("hello---world", importedProfile.InputText);
        Assert.Equal(VirtualKeyModifiers.Control | VirtualKeyModifiers.Shift, importedProfile.Hotkey.Modifiers);
        Assert.Equal(VirtualKey.Q, importedProfile.Hotkey.Key);
        ChainItem importedChainItem = Assert.Single(importedProfile.RegexChain.ChainItems);
        Assert.Equal("-+", importedChainItem.RegexExpression);
        Assert.Equal(" ", importedChainItem.Replace);

        Assert.Equal(1, regexRepository.SaveCount);
    }

    [Fact]
    public void ProjectVersion_MatchesPackageIdentity()
    {
        XDocument project = XDocument.Load(LocateSourceFile("Delete Newline", "Delete Newline.csproj"));
        XDocument manifest = XDocument.Load(LocateSourceFile("Delete Newline", "Package.appxmanifest"));

        string version = project.Descendants("Version").Single().Value;
        Assert.True(Version.TryParse(version, out _));
        Assert.Equal(version + ".0", project.Descendants("AssemblyVersion").Single().Value);
        Assert.Equal(version + ".0", project.Descendants("FileVersion").Single().Value);

        XNamespace packageNamespace = "http://schemas.microsoft.com/appx/manifest/foundation/windows10";
        XElement identity = manifest.Root!.Element(packageNamespace + "Identity")!;
        Assert.Equal(version + ".0", identity.Attribute("Version")!.Value);
        Assert.Equal("62164CypSoft.DeleteNewline", identity.Attribute("Name")!.Value);
        Assert.Equal("CN=0EB9F685-7CC3-4B9F-8F3E-BA45BA39030A", identity.Attribute("Publisher")!.Value);
    }

    private static void AssertHotkeyKeySchemaGuidesModelsToNamedAndCommonKeys(McpToolDescriptor tool)
    {
        JsonElement hotkeySchema = tool.InputSchema
            .GetProperty("properties")
            .GetProperty("hotkey");
        string hotkeyDescription = hotkeySchema.GetProperty("description").GetString()!;
        Assert.Contains("Number0", hotkeyDescription);
        Assert.Contains("Number9", hotkeyDescription);
        Assert.Contains("Do not send JSON numbers", hotkeyDescription);
        Assert.Contains("Backspace", hotkeyDescription);
        Assert.Contains("Left Arrow", hotkeyDescription);
        Assert.Contains("Page Up", hotkeyDescription);
        Assert.Contains("Backtick", hotkeyDescription);
        Assert.Contains("Semicolon", hotkeyDescription);
        Assert.DoesNotContain("Backtick (`)", hotkeyDescription);
        Assert.DoesNotContain("Bracket ([ ])", hotkeyDescription);

        JsonElement keySchema = hotkeySchema
            .GetProperty("oneOf")[1]
            .GetProperty("properties")
            .GetProperty("key");
        Assert.True(keySchema.TryGetProperty("type", out JsonElement keyType), keySchema.GetRawText());
        Assert.Equal("string", keyType.GetString());

        string keyDescription = keySchema.GetProperty("description").GetString()!;
        Assert.Contains("Number1", keyDescription);
        Assert.Contains("JSON numbers", keyDescription);
        Assert.Contains("Backspace", keyDescription);
        Assert.Contains("Spacebar", keyDescription);
        Assert.Contains("Del", keyDescription);
        Assert.Contains("Backtick", keyDescription);
        Assert.Contains("Slash", keyDescription);
        Assert.DoesNotContain("Backtick (`)", keyDescription);
        Assert.DoesNotContain("Bracket ([ ])", keyDescription);
    }

    private static async Task<JsonDocument> PostJsonRpcAsync(HttpClient client, int port, string json)
    {
        using StringContent content = new(json, Encoding.UTF8, "application/json");
        using HttpResponseMessage response = await client.PostAsync($"http://127.0.0.1:{port}/mcp", content);
        string body = await response.Content.ReadAsStringAsync();

        Assert.Equal(HttpStatusCode.OK, response.StatusCode);
        return JsonDocument.Parse(body);
    }

    private static string LocateSourceFile(params string[] relativePathSegments)
    {
        DirectoryInfo? directory = new(AppContext.BaseDirectory);
        while (directory != null)
        {
            string candidate = Path.Combine(new[] { directory.FullName }.Concat(relativePathSegments).ToArray());
            if (File.Exists(candidate))
            {
                return candidate;
            }

            directory = directory.Parent;
        }

        throw new FileNotFoundException($"Could not locate source file: {Path.Combine(relativePathSegments)}");
    }

    private static int GetFreeTcpPort()
    {
        TcpListener listener = new(IPAddress.Loopback, 0);
        listener.Start();
        try
        {
            return ((IPEndPoint)listener.LocalEndpoint).Port;
        }
        finally
        {
            listener.Stop();
        }
    }
}
