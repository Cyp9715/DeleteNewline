---
name: delete-newline
description: Use Delete Newline 4 on Windows to normalize text or syntax with ordered regex replacements in its Rust engine, test a cleanup on examples, or organize reusable hotkey profiles into purpose-based groups. Use for requests such as 줄바꿈 정리, 구문 정형화, 반복 텍스트 변환, 정규식 프로필과 그룹 관리. Skip structural code refactors that need a language parser.
---

# Delete Newline

## Run a saved profile

The desktop and agents use the same saved profiles and ordered rules. For supplied text, use the read-only agent path. Do not simulate a hotkey, read the clipboard, change a test sample or create another profile just to run one.

With the MCP server connected, find the intended group and profile with `get_regex_groups` and `get_regex_profiles`. Call `apply_regex_profile` with `input` and either `profileName` or a fresh global `profileIndex`. Pass `groupName` or `groupId` to narrow the choice. If several profiles still match, ask which one to run. Return `output`, preserving whitespace and empty strings.

For direct calls, run `DeleteNewline.exe --profiles` or `DeleteNewline.exe --transform` with redirected pipes. Feed UTF-8 JSON such as `{"input":"a\nb","chain":[{"regex":"[\\r\\n]+","replace":" "}]}` to `--transform` on stdin. Read the JSON `output` only on exit code 0. A saved rule uses `profileName` or `profileIndex` in place of `chain`. The MSI installs the executable in `%LOCALAPPDATA%\Programs\CypSoft\DeleteNewline`.

The optional PowerShell helper can also list and run the same profiles without a server. Use `-List` for names, group names, indices and comments. This avoids loading unrelated test samples into the chat.

```powershell
$format = Join-Path $env:USERPROFILE '.agents\skills\DeleteNewline\Invoke-DeleteNewline.ps1'
$catalog = & $format -List
# Use the group and profile actually selected from the catalog.
$result = & $format -GroupName '문서' -ProfileName '줄바꿈 정리' -Text $inputText
```

## Format text locally

Identify the text that may change and the punctuation, whitespace, line endings and literal characters that must survive. Test the smallest ordered chain on representative examples, including a case that should stay unchanged. Use the results to adjust the pattern. For a one-off request, return the transformed text without saving a profile.

Use the bundled PowerShell helper with the user's input as data. It calls the installed Delete Newline engine through UTF-8 JSON over redirected stdin. It works with the editor closed and MCP disabled. An empty output can be valid. Treat a failed invocation as an error and keep the original input.

```powershell
$format = Join-Path $env:USERPROFILE '.agents\skills\DeleteNewline\Invoke-DeleteNewline.ps1'
$rules = @(
    @{ regex = '[\r\n]+'; replace = ' ' }
    @{ regex = '[ \t]{2,}'; replace = ' ' }
)
$result = & $format -Text ("첫째 줄" + [Environment]::NewLine + "둘째  줄") -Chain $rules
if ($result -cne '첫째 줄 둘째 줄') { throw 'Unexpected result' }
```

For an unpacked build pass `-Executable` with the absolute path to `DeleteNewline.exe`. Pass the actual input through a variable or read the requested file as a single string. Avoid embedding untrusted text in a command. Keep private samples local and out of saved profiles unless requested.

Rules run in order with multiline matching in the Rust engine. Replacement escapes are decoded before capture substitution. Lookarounds, pattern backreferences, numbered captures and `${name}` replacements are supported. Test imported patterns on examples, especially .NET-specific constructs such as balancing groups. Matching works on Unicode scalar values. In single-quoted PowerShell strings, use `'$1'` for a capture, `'$$'` for a literal dollar, `'\t'` for a tab and `'\\'` for a literal backslash. A pattern such as `'(?m)^(\d{4})-(\d{2})-(\d{2})(?=\r?$)'` with replacement `'$2/$3/$1'` reformats date-only lines without consuming CRLF. Keep matches within 250 ms and the chain within two seconds.

## Reusable profiles and groups

Use the connected Delete Newline MCP tools for persistent changes. The optional local Streamable HTTP endpoint is shown in Settings and defaults to `http://127.0.0.1:39333/mcp`. When a connector is unavailable, use a local MCP client against the configured endpoint. If it is off, keep one-off work local and tell the user which proposed profile still needs saving. Do not enable the server or edit the live settings file as a side effect of formatting.

- Read `get_regex_groups` and `get_regex_profiles` before changing state. Group IDs survive renames. Profile indices are global, zero-based and can change after removal or reordering. Re-read after changes.
- For an explicitly requested group, reuse the matching group or create it with `upsert_regex_group` and a unique `name`. Include its `groupId` when renaming. Use `assign_regex_group` with `profileIndices` and `groupId` to move profiles together. A null group ID removes membership. `delete_regex_group` keeps profiles and their shortcuts.
- Run `test_regex_chain` with `input` and `chain` or `profileIndex`. For example, the JSON rule `{"regex":"[\\r\\n]+","replace":" "}` replaces a run of line breaks with one space.
- For a requested new profile, call `upsert_regex_profile` with `name`, `chain`, optional `comment`, `groupId` and a requested free `hotkey` such as `Ctrl+Shift+M`. Omit `index` for creation. Update an existing profile by its current index. Omit fields that should stay unchanged. Use the individual chain-item tools for a single-rule edit.
- Read back the saved profile and test again. Report its group, shortcut, and how to use it by selecting text, pressing the shortcut, then pasting. A group organizes profiles and does not execute them together.
