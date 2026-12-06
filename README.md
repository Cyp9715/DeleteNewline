# Delete Newline 4.0

[![Microsoft Store](https://img.shields.io/badge/Microsoft_Store-listing-blue?logo=microsoft)](https://apps.microsoft.com/detail/9nc17sl0vv5s)
[![XERJ Corpus Hub contributor](https://hub.xerj.org/contributors/Cyp9715/badge.svg)](https://hub.xerj.org/contributors/Cyp9715)
[![License: MIT](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)

Delete Newline applies ordered regular expressions in Rust to text. Select text in a Windows app, press a profile's shortcut, then paste. An agent can send text to the same profile and receive the result directly. Both paths share the saved profiles and the transformation engine.

## Windows에서 테스트하기

1. 이전 버전이 실행 중이면 트레이 메뉴에서 **종료**를 누릅니다. 필요하면 먼저 설정을 내보내 백업합니다.
2. Windows 11 24H2 이상 x64에서 `DeleteNewline-4.0.0-x64.msi`를 실행합니다. 로컬 테스트용 서명 전 빌드이며 기존 4.0.0 MSI와 같은 버전으로 교체할 수 있습니다.
3. MSI로 설치한 4.0.0의 프로필과 설정은 그대로 사용합니다. Store 버전에서 옮길 때는 **설정 → 가져오기**를 사용합니다.
4. 새로 시작하면 텍스트 두 줄을 선택하고 **Alt+F1**을 누른 뒤 붙여넣어 보세요. 줄바꿈이 공백 한 칸으로 바뀝니다.
5. 프로필 카드를 다른 카드 중앙에 놓으면 그룹이 생깁니다. 기존 그룹 카드에도 놓을 수 있습니다. Ctrl 또는 Shift로 여러 장을 선택해 함께 옮기거나 카드 좌우 가장자리로 끌어 순서만 바꿀 수 있습니다. 그룹을 클릭해 열고 연필 아이콘으로 이름을 바꿉니다. 프로필을 **전체**로 끌어 꺼내거나 **그룹 해제**로 멤버 전체를 꺼냅니다.
6. 편집 창을 닫아도 트레이에서 단축키가 작동합니다. 완전히 종료하려면 트레이 메뉴의 종료를 사용합니다.

## Profiles and rules

Double-click a profile to edit its name, description, shortcut, rules and test input. Drag rules to reorder them. Drop one profile onto another to group them, or onto a group card to join it. Ctrl and Shift allow multi-selection. Drop on the left or right edge of a profile to reorder it. Click a group to open it, rename it with the pencil, or drag members to **All** to move them out. Ungrouping preserves every rule and shortcut. Each profile belongs to at most one group. Applying a profile runs only its own rules.

On first use, the starter profile replaces `[\r\n]+` with a single space. An explicitly empty profile list stays empty after restart. The editor follows the Windows language preference on first launch, supports English and Korean and offers system, light and dark themes.

| Task | Pattern | Replacement |
|---|---|---|
| Join wrapped lines | `[\r\n]+` | One space |
| Collapse repeated horizontal whitespace | `[ \t]{2,}` | One space |
| Format a date | `(\d{4})/(\d{2})/(\d{2})` | `$1-$2-$3` |
| Remove paired bold markers | `\*\*(.+?)\*\*` | `$1` |

The Rust engine uses `fancy-regex` with multiline anchors, lookarounds and backreferences. Replacement strings support escapes such as `\n` and `\t`, numbered and named captures (`$1`, `${name}`), `$` and `Rules run in sequence with `RegexOptions.Multiline`. Replacements pass through `Regex.Unescape` and support captures such as `$1`, tabs and newlines. Empty patterns are skipped. The engine uses a 250 ms match timeout and checks a two-second budget between rules. A failure leaves the copied source text intact. A valid empty result is allowed. The editor preserves the sample's line endings and uses CRLF for new samples. Hotkeys and agent calls process the supplied text directly.`. Empty patterns are skipped and a valid result can be empty. The editor preserves sample line endings and uses CRLF for new samples. Hotkeys and agent calls process the supplied text directly.

Test imported rules on examples before use. The engine matches Unicode scalar values, so patterns such as `.` may differ from UTF-16 matching for emoji. Some .NET-specific syntax, including balancing groups, is unsupported. There is no automatic fallback. Errors stop the chain before clipboard publication. Limits include 500,000 backtracking steps per search and a 64 MiB result size. The engine checks the 250 ms search and two-second chain budgets between operations. These checks cannot interrupt an individual running search.

## Codex and local automation

The MSI installs [the bundled skill](skill/DeleteNewline/SKILL.md) in `%USERPROFILE%\.agents\skills\DeleteNewline`. First launch also checks the skill once. An upgrade refreshes the previous unmodified 4.0 guide. Personal edits are preserved. Use **Settings → Codex skill** to restore it after removing the folder. The installer does not change the user's MCP client configuration.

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

Open **Settings → MCP server** in the desktop app. Copy the displayed URL into a trusted local client's Streamable HTTP configuration. The default is `http://127.0.0.1:39333/mcp`. Change the port while the server is off. New installations enable MCP by default. An existing on/off choice is kept, including a saved off value from an earlier build. The server listens only on loopback and has no authentication. A local client with access can read samples, change profiles or change app settings. Requests are capped at 1 MiB. Browser GET requests return 405.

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
- The Rust GPUI editor communicates with the host over inherited pipes. Closing the editor releases its process and GPU resources. Both executables are native Rust. Keyboard shortcuts, previews, MCP and offline requests share one engine. The installed application needs no .NET runtime. The optional PowerShell wrapper uses the same native command.
- A per-user MSI installs under `%LOCALAPPDATA%\Programs\CypSoft\DeleteNewline`. Its settings are in `%LOCALAPPDATA%\CypSoft\DeleteNewline\Settings.json`. The Store package uses its own LocalState. Export a backup before importing settings or switching channels.
- The unsigned x64 MSIX retains the Store identity and startup task from the existing package. Verify Partner Center identity, signing, clean-install and upgrade behavior, full-trust capability and Windows App Certification Kit results before distribution. The MSI is the local test installer.

## Build and test

Use Windows 11 x64, PowerShell 7, stable Rust for x86_64-pc-windows-msvc, Visual Studio C++ tools with the x64 redistributable files, Windows SDK 26100 and WiX 4. `cargo build --workspace --release --locked` builds the application without a .NET SDK. The packaging script tests both Rust binaries, bundles the skill and notices, and creates the MSI and MSIX in `dist`. The example installs WiX as a build-time .NET tool. You can pass an existing `wix.exe` instead.

```powershell
dotnet tool install wix --version 4.0.6 --tool-path .\stage\tools
.\packaging\Build.ps1 -Wix (Resolve-Path .\stage\tools\wix.exe)
$stage = Get-ChildItem .\stage -Directory | Where-Object { Test-Path "$_\app\DeleteNewline.exe" } |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1
python .\packaging\smoke.py "$($stage.FullName)\app\DeleteNewline.exe"
python .\packaging\compat.py "$($stage.FullName)\app\DeleteNewline.exe"
```

The optional Python 3 integration check uses an isolated temporary profile directory, a temporary loopback port and profiles without shortcuts. It compares both agent paths, verifies disk contents, restarts the host and checks shutdown. To inspect a development build interactively, run its `DeleteNewline.exe --data-dir <empty-directory>`. An isolated interactive instance still registers the shortcuts configured in its own directory.

Licensed under the [MIT license](LICENSE).
