# Delete Newline 4.0

[![Microsoft Store](https://img.shields.io/badge/Microsoft_Store-listing-blue?logo=microsoft)](https://apps.microsoft.com/detail/9nc17sl0vv5s)
[![XERJ Corpus Hub contributor](https://hub.xerj.org/contributors/Cyp9715/badge.svg)](https://hub.xerj.org/contributors/Cyp9715)
[![License: MIT](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)

Delete Newline applies an ordered set of .NET regular expressions to text. Select text in a Windows app, press a profile's shortcut, then paste. An agent can send text to the same profile and receive the result directly. Both paths share the saved profiles and the transformation engine.

## Windows에서 테스트하기

1. Windows 11 24H2 이상 x64에서 `DeleteNewline-4.0.0-x64.msi`를 설치합니다. 이번 로컬 빌드는 서명하지 않았습니다.
2. 이전 버전에서 사용하던 규칙이 있다면 **설정 → 설정 내보내기**로 백업합니다. 단축키 충돌을 막으려면 이전 앱을 트레이에서 종료합니다.
3. 시작 메뉴에서 **Delete Newline**을 엽니다. MSI 버전은 별도 저장소를 사용합니다. 기존 설정은 **설정 → 설정 가져오기**로 옮길 수 있습니다. 그룹이 없던 프로필은 미분류로 표시됩니다.
4. 새로 시작하면 텍스트 두 줄을 선택하고 **Alt+F1**을 누른 뒤 붙여넣어 보세요. 줄바꿈이 공백 한 칸으로 바뀝니다. 다른 앱이 단축키를 사용 중이라면 프로필을 두 번 클릭해 변경합니다.
5. **그룹 추가**로 용도별 그룹을 만듭니다. 카드를 선택하고 그룹으로 이동합니다. Ctrl 또는 Shift로 여러 카드를 선택할 수 있습니다. 그룹을 삭제하면 프로필과 단축키는 유지됩니다.
6. 편집 창을 닫아도 트레이에서 단축키가 작동합니다. 완전히 종료하려면 트레이 메뉴의 종료를 사용합니다.

## Profiles and rules

Double-click a profile card to edit its name, description, shortcut, group, rules and test input. Drag rules to change their order. Use Ctrl+F to filter profiles by name. In the unfiltered **All** view, drag cards to reorder profiles. Right-click a selection to manage it. Each profile belongs to at most one group. A group is a category and does not run all its profiles together.

On first use, the starter profile replaces `[\r\n]+` with a single space. An explicitly empty profile list stays empty after restart. The editor follows the Windows language preference on first launch, supports English and Korean and offers system, light and dark themes.

| Task | Pattern | Replacement |
|---|---|---|
| Join wrapped lines | `[\r\n]+` | One space |
| Collapse repeated horizontal whitespace | `[ \t]{2,}` | One space |
| Format a date | `(\d{4})/(\d{2})/(\d{2})` | `$1-$2-$3` |
| Remove paired bold markers | `\*\*(.+?)\*\*` | `$1` |

Rules run in sequence with `RegexOptions.Multiline`. Replacements pass through `Regex.Unescape` and support captures such as `$1`, tabs and newlines. Empty patterns are skipped. The engine uses a 250 ms match timeout and checks a two-second budget between rules. A failure leaves the copied source text intact. A valid empty result is allowed. The editor preserves the sample's line endings and uses CRLF for new samples. Hotkeys and agent calls process the supplied text directly.

## Codex and local automation

The MSI installs [the bundled skill](skill/DeleteNewline/SKILL.md) in `%USERPROFILE%\.agents\skills\DeleteNewline`. First launch also checks the skill once. The installer leaves existing skill directories untouched. Use **Settings → Codex skill** to restore it after removing the folder. The installer does not change the user's MCP client configuration.

The PowerShell helper uses UTF-8 JSON over redirected standard input and output. It works with the desktop app closed. The saved profile catalog includes names, comments, groups, indices and rule counts. The helper never sends keystrokes or writes to the clipboard.

```powershell
$dn = Join-Path $env:USERPROFILE '.agents\skills\DeleteNewline\Invoke-DeleteNewline.ps1'
$catalog = & $dn -List
$catalog.profiles
# Substitute actual names from the catalog.
& $dn -GroupName '문서' -ProfileName '줄바꿈 정리' -Text "첫째 줄`n둘째 줄"
& $dn -Text '2026/12/06' -Chain @(@{regex='(\d{4})/(\d{2})/(\d{2})'; replace='$1-$2-$3'})
```

For another client, run `DeleteNewline.exe --profiles` to list saved profiles or `DeleteNewline.exe --transform` with a UTF-8 JSON request on stdin. Capture stdout and check the exit code. The CLI returns JSON with `output` on success or `error` and exit code 2 on a failed request. It reads saved profiles from disk and can run an inline `chain` without opening the settings file.

### Optional MCP connection

Turn on **Settings → MCP server** in the desktop app. Copy the displayed URL into a trusted local client's Streamable HTTP configuration. The default is `http://127.0.0.1:39333/mcp`. Change the port while the server is off. The server defaults to off, listens only on loopback and has no authentication. A local client with access can read samples, change profiles or change app settings. Requests are capped at 1 MiB. Browser GET requests return 405.

| Operation | Tools |
|---|---|
| Discover shared profiles and groups | `get_regex_groups`, `get_regex_profiles` |
| Transform without editing | `apply_regex_profile`, `test_regex_chain` |
| Manage groups | `upsert_regex_group`, `assign_regex_group`, `delete_regex_group` |
| Manage profiles | `upsert_regex_profile`, `delete_regex_profile` |
| Edit individual rules | `insert_regex_chain_item`, `update_regex_chain_item`, `delete_regex_chain_item` |
| App settings | `get_app_settings`, `set_app_setting` |

For `apply_regex_profile` and the offline CLI, supply `input` and one of `profileName` or `profileIndex`. Narrow the choice with `groupName` or `groupId`. A null `groupId` selects ungrouped profiles. Ambiguous names produce an error. Stable group IDs survive a rename. Profile indices are zero-based across the entire collection and can change after a reorder or deletion.

```json
{"groupName":"문서","profileName":"줄바꿈 정리","input":"첫째 줄\r\n둘째 줄"}
```

Only management calls change stored profiles. Read the catalog again before editing. Omit `index` for a new profile. Test inline rules with `test_regex_chain` before saving.

## Implementation and distribution

- The event-driven Windows host owns the tray, system hotkeys, settings, clipboard and optional MCP listener. It rechecks the clipboard sequence inside the write lock so a newer copy wins. Settings are saved through a temporary file and atomic replacement.
- The Rust GPUI editor communicates with the host over inherited pipes. Closing the editor releases its process and GPU resources. The .NET 10 engine is shared by keyboard shortcuts, previews, MCP and CLI requests.
- A per-user MSI installs under `%LOCALAPPDATA%\Programs\CypSoft\DeleteNewline`. Its settings are in `%LOCALAPPDATA%\CypSoft\DeleteNewline\Settings.json`. The Store package uses its own LocalState. Export a backup before importing settings or switching channels.
- The unsigned x64 MSIX retains the Store identity and startup task from the existing package. Verify Partner Center identity, signing, clean-install and upgrade behavior, full-trust capability and Windows App Certification Kit results before distribution. The MSI is the local test installer.

## Build and test

Use Windows 11 x64, PowerShell 7, .NET 10 SDK, stable Rust for x86_64-pc-windows-msvc, Visual Studio C++ tools with the x64 redistributable files, Windows SDK 26100 and WiX 4. The build script runs the .NET and Rust tests, publishes a self-contained host, adds the editor and skill, generates notices and creates both packages under `dist`. The solution file builds the managed portion only.

```powershell
dotnet tool install wix --version 4.0.6 --tool-path .\stage\tools
.\packaging\Build.ps1 -Wix (Resolve-Path .\stage\tools\wix.exe)
$stage = Get-ChildItem .\stage -Directory | Where-Object { Test-Path "$_\app\DeleteNewline.exe" } |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1
python .\packaging\smoke.py "$($stage.FullName)\app\DeleteNewline.exe"
```

The optional Python 3 integration check uses an isolated temporary profile directory, a temporary loopback port and profiles without shortcuts. It compares both agent paths, verifies disk contents, restarts the host and checks shutdown. To inspect a development build interactively, run its `DeleteNewline.exe --data-dir <empty-directory>`. An isolated interactive instance still registers the shortcuts configured in its own directory.

Licensed under the [MIT license](LICENSE).
