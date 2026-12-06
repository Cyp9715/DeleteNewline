# Delete Newline 4.0

[![Microsoft Store](https://img.shields.io/badge/Microsoft_Store-listing-blue?logo=microsoft)](https://apps.microsoft.com/detail/9nc17sl0vv5s)
[![XERJ Corpus Hub contributor](https://hub.xerj.org/contributors/Cyp9715/badge.svg)](https://hub.xerj.org/contributors/Cyp9715)
[![License: MIT](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)

Delete Newline applies ordered regular expressions in Rust to text. Select text in a Windows app, press a profile's shortcut, then paste. An agent can send text to the same profile and receive the result directly. Both paths share the saved profiles and the transformation engine.

## CPU와 메모리 사용량 비교 (임시)

2026년 12월 7일, [WinUI 3 기반 3.2.7](https://github.com/Cyp9715/DeleteNewline/releases/tag/3.2.7)과 [GPUI 기반 4.0.0](https://github.com/Cyp9715/DeleteNewline/commit/6b58eda90f0338cb3f0812917a3b430a684a80c1)을 같은 PC에서 비교했습니다. 두 버전 모두 x64 Release 빌드입니다.

| 상태 | WinUI 3 CPU | GPUI CPU | WinUI 3 전용 RAM | GPUI 전용 RAM | RAM 감소율 |
|---|---:|---:|---:|---:|---:|
| 편집기에서 대기 | &lt;0.01% | 0.06% | 69.1 MiB | 26.5 MiB | 61.7% |
| 창을 닫고 트레이에서 대기 | &lt;0.01% | &lt;0.01% | 65.0 MiB | 1.4 MiB | 97.8% |
| 트레이에서 MCP 변환 300회 | 0.24% | 0.07% | 111.3 MiB | 1.5 MiB | 98.7% |

편집기를 열어 둔 상태에서는 4.0의 CPU 사용률이 더 높았습니다. 트레이 대기 시 4.0은 전용 RAM을 63.6 MiB 덜 사용했습니다. 3.2.7은 창을 숨기고, 4.0은 편집기 프로세스를 종료해 트레이 호스트만 남깁니다.

<details>
<summary>측정 조건과 범위</summary>

- Windows 11 Pro 26300.9974, Ryzen 7 5700X3D(논리 프로세서 16개), RAM 32 GiB, 배율 150%에서 측정했습니다. 3.2.7은 릴리스 태그 소스를 그대로 빌드해 테스트 전용 패키지로 등록했고, 4.0은 MSI에서 추출한 실행 파일을 사용했습니다.
- 두 앱을 각각 별도의 비활성 Windows 데스크톱에서 동시에 실행했습니다. 창 내부 크기 1590 × 1101px, 다크 테마, 프로필 12개, 단축키 미지정, 알림 끔, MCP 켬으로 맞췄습니다. 창을 열거나 닫은 뒤 10초간 기다렸습니다.
- 앱을 매번 새로 실행해 각 구간을 30초씩 3회 측정하고 중앙값을 표시했습니다. 4.0은 편집기가 열려 있을 때 호스트와 편집기를 합산했습니다.
- [CPU 시간](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocesstimes)은 사용자 모드와 커널 모드의 합을 경과 시간과 논리 프로세서 수로 나눠 PC 전체 용량 대비 사용률로 표시했습니다. 0.01% 미만의 차이는 구분하지 않았습니다.
- [전용 RAM](https://learn.microsoft.com/en-us/windows/win32/api/psapi/ns-psapi-process_memory_counters_ex2)은 1초마다 측정한 전용 작업 집합(`PrivateWorkingSetSize`)의 구간 중앙값입니다. 공유 메모리와 GPU 메모리는 제외했습니다. 감소율은 반올림 전 수치로 계산했습니다.
- MCP는 `Alpha\r\nBeta\t\t42\n`을 512번 반복한 8 KiB 입력에서 줄바꿈과 연속된 공백·탭을 각각 공백 하나로 바꿨습니다. 워밍업 20회 후 `test_regex_chain`을 초당 10회씩 호출하고 매번 결과를 대조했습니다. 세 번의 측정에서 CPU 사용률 범위는 WinUI 3가 0.21–0.32%, GPUI가 0.03–0.11%였습니다. 시작 속도와 직접 편집할 때의 성능은 측정하지 않았습니다.

</details>

## Windows에서 테스트하기

1. 이전 버전이 실행 중이면 트레이 메뉴에서 **종료**를 누릅니다. 필요하면 먼저 설정을 내보내 백업합니다.
2. Windows 11 24H2 이상 x64에서 `DeleteNewline-4.0.0-x64.msi`를 실행합니다. 로컬 테스트용 서명 전 빌드이며 기존 4.0.0 MSI와 같은 버전으로 교체할 수 있습니다.
3. 기존 4.0.0 MSI의 프로필과 설정은 유지됩니다. 설정은 왼쪽 아래 톱니바퀴로 엽니다. Store 버전에서 내보낸 설정은 **가져오기**로 불러옵니다.
4. 새로 시작하면 텍스트 두 줄을 선택하고 **Alt+F1**을 누른 뒤 붙여넣어 보세요. 줄바꿈이 공백 한 칸으로 바뀝니다.
5. 오른쪽 아래 **+**로 프로필을 만들고 카드를 두 번 클릭해 편집합니다. 프로필을 다른 카드 중앙으로 끌어 카드 전체가 강조될 때 놓으면 그룹이 생기거나 기존 그룹에 추가됩니다. 원래 자리는 주황색 점선, 놓을 곳은 주황색 실선으로 표시됩니다. 카드 가장자리의 굵은 선은 순서를 바꿀 위치입니다. 그룹 자체를 끌면 구성원을 유지한 채 이동합니다. 목록 위아래 가장자리로 끌면 자동으로 스크롤됩니다. Esc로 드래그를 취소합니다. 정규식과 그룹은 한 번 클릭해 선택하고 두 번 클릭해 엽니다. 정규식 화면 상단에서 단축키를 지정하거나 해제하면 바로 저장됩니다. 연필 아이콘으로 **정규식 편집**을 열어 이름, 설명, 그룹을 변경합니다. 등록에 실패한 단축키는 카드 오른쪽 위에 빨간색으로 표시됩니다. 그룹 안에서 선택한 프로필을 우클릭한 뒤 **그룹에서 꺼내기**를 누르면 미분류로 돌아갑니다. 마지막 프로필을 옮기거나 삭제하면 빈 그룹도 사라집니다. **삭제**는 선택한 프로필을 지웁니다.
6. 프로필과 그룹을 함께 선택하려면 **Ctrl+클릭**으로 항목을 추가하거나 빼고, **Shift+클릭**으로 화면에 보이는 순서대로 범위를 선택합니다. **Ctrl+Shift+클릭**은 기존 선택에 범위를 더합니다. 선택한 카드를 우클릭하거나 **Delete**를 누르면 확인 후 한꺼번에 삭제합니다.
7. 그룹을 우클릭해 **그룹 해제**를 선택하면 프로필과 단축키가 유지됩니다. **그룹 삭제**를 선택하면 그룹 안의 프로필과 단축키도 삭제됩니다.
8. 편집 창을 닫아도 트레이에서 단축키가 작동합니다. 다시 열면 이전 위치와 크기, 최대화 상태가 복원됩니다. 완전히 종료하려면 트레이 메뉴의 종료를 사용합니다.

단축키에는 왼쪽 또는 오른쪽 **Win**을 다른 키와 함께 사용할 수 있습니다. Win+R 같은 시스템 조합과 다른 프로필에 지정된 조합은 거부합니다. Windows의 전역 단축키 등록이 실패하면 변경 전 단축키가 유지됩니다. 기존 설정을 열 때 등록에 실패한 단축키는 카드에 빨간색으로 표시됩니다. 다른 앱의 자체 키보드 훅이나 앱 안에서만 쓰는 단축키는 이 검사로 모두 감지할 수 없습니다.

**트레이에서 시작**은 기본적으로 꺼져 있습니다. 이전 설정이 켜져 있어도 시작 메뉴에서 Delete Newline을 열면 편집기가 나타납니다. Windows 로그인 자동 실행과 인자 없는 실행은 저장한 설정을 따릅니다.

프로필 목록, 그룹, 설정, 편집 화면과 그룹 이동 목록에서 내용이 화면보다 길면 오른쪽에 스크롤 막대가 표시됩니다. 마우스 휠을 사용하거나 막대를 끌어서 이동할 수 있습니다. 마우스 옆 버튼으로 뒤로 가거나 앞으로 갈 수 있습니다. 정규식 체인은 입력란 바깥의 빈 곳을 끌어 순서를 바꿉니다. 변경 사항은 자동 저장됩니다.

## Profiles and rules

Use **+** in the lower right to create a profile. Double-click a profile to edit its name, description, shortcut, rules and test input. Drag a blank part of a rule row to reorder it. Changes save automatically. Mouse side buttons navigate back and forward. An orange dashed outline marks the cards being dragged. Drop profiles on the middle 60% of a card to create or join a group. The outer 20% on either side moves the selection before or after it. A vertical orange line between cards shows the insertion point. A solid outline and shading around the whole card indicate grouping. Drag a whole group or a mixed selection to move it without changing membership. Inside a group, dragging reorders members. Hold near the top or bottom of a long list to scroll, or press Esc to cancel a drag. Double-click a group to open it. Assign or clear the shortcut directly above the regex chain. The pencil opens a dialog for the name, description and group. Press Enter in a profile or group description to add a line. The field expands from three to six lines, then scrolls. Profile cards show the description and mark unavailable shortcuts in red. Hover over a group to see its description. Tooltips stay hidden while dragging. Inside a group, right-click one or more selected profiles and choose **Remove from group** to keep them as ungrouped profiles or **Delete** to delete them after confirmation. Moving or deleting the last member removes its group. Ungrouping preserves every rule and shortcut. Each profile belongs to at most one group. Applying a profile runs only its own rules.

Either Windows key can be used as a modifier. The editor checks for profile duplicates and the host reserves each new binding through [RegisterHotKey](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registerhotkey) before saving it. Windows reserves some combinations. App-local shortcuts and low-level keyboard hooks can also intercept keys without registering a global binding.

The main grid wraps fixed-width cards as the window changes size. Ctrl-click toggles profiles and groups. Shift-click selects a range in visible order and Ctrl+Shift-click adds that range. Right-click a selected card or press Delete to remove the selection after confirmation. **Delete group** also removes its profiles and shortcuts. **Ungroup** keeps them, as does the existing MCP tool `delete_regex_group`.

When content overflows, drag the scrollbar on the right or use the mouse wheel. The editor restores its last position, size and maximized state from the local Window.json file. Sign-in and launches without arguments honor **Start in the tray**, which defaults to off.

On first use, the starter profile replaces `[\r\n]+` with a single space. An explicitly empty profile list stays empty after restart. The editor follows the Windows language preference on first launch, supports English and Korean and starts in dark mode. Selecting System or Light saves that preference for future launches and updates. Input menus and warnings use the selected language. Regex preview errors identify the rule by its position in the chain.

| Task | Pattern | Replacement |
|---|---|---|
| Join wrapped lines | `[\r\n]+` | One space |
| Collapse repeated horizontal whitespace | `[ \t]{2,}` | One space |
| Format a date | `(\d{4})/(\d{2})/(\d{2})` | `$1-$2-$3` |
| Remove paired bold markers | `\*\*(.+?)\*\*` | `$1` |

The Rust engine uses `fancy-regex` with multiline anchors, lookarounds and backreferences. Replacements support escapes such as `\n` and `\t`, capture references such as `$1`, `${name}` and `$&`, and `$$` for a literal dollar sign. Empty patterns are skipped and a valid result can be empty. The editor preserves sample line endings and uses CRLF for new samples. Hotkeys and agent calls process the supplied text directly.

Test imported rules on examples before use. The engine matches Unicode scalar values, so patterns such as `.` may differ from UTF-16 matching for emoji. Some .NET-specific syntax, including balancing groups, is unsupported. There is no automatic fallback. Errors stop the chain before clipboard publication. Limits include 500,000 backtracking steps per search and a 64 MiB result size. The engine checks the 250 ms search and two-second chain budgets between operations. These checks cannot interrupt an individual running search.

## Codex and local automation

The MSI installs [the bundled skill](skill/DeleteNewline/SKILL.md) in `%USERPROFILE%\.agents\skills\DeleteNewline`. First launch also checks the skill once. An upgrade refreshes the previous unmodified 4.0 guide. Personal edits are preserved. Skill maintenance runs in the background. To restore a removed folder manually, run the installed executable with `--install-skill`. The installer does not change the user's MCP client configuration.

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

### Icon attribution

The editor embeds three unmodified SVGs from [lucide-static 1.88.0](https://www.npmjs.com/package/lucide-static/v/1.88.0) for [Settings](https://lucide.dev/icons/settings), [Plus](https://lucide.dev/icons/plus) and [Copy](https://lucide.dev/icons/copy). Both installers include the [Lucide ISC and Feather MIT notices](src/icons/lucide/LICENSE) in `ThirdPartyNotices.txt`. No icon font or network access is required for these buttons.

The light palette uses [Microsoft Fluent 2 tokens](https://fluent2.microsoft.design/design-tokens) from [webLightTheme](https://github.com/microsoft/fluentui/tree/6f67915833ad9ddcf03655133dd8d9c9f4806579/packages/tokens/src) in the editor and tray notifications. The two floating buttons use the shared Fluent orange ramp in both themes. [Selected sRGB values](src/fluent.rs) are compiled into the app without a JavaScript runtime.
