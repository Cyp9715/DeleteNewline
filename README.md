# Delete Neline

Delete Newline runs repeatable text transformations locally. A profile is an ordered set of regular expression replacements. Create profiles to standardize identifiers in an export, rearrange fields in a report, mask parts of a log or fix line breaks in pasted text.

## Use a profile

New Windows users start with **Remove line breaks** on **Alt+F1**. Select text, press the shortcut and paste with **Ctrl+V**. Each run of line breaks becomes one space. You can edit or delete the preset. Updates keep your existing profiles and shortcuts.

- **On Windows**, build and test a chain in the GPUI editor. Assign a shortcut, select text in another app and press the shortcut. Paste the result from the clipboard. Closing the editor leaves only the tray host running.
- **For agents**, find a profile by purpose with `get_regex_profiles`, then run it with `apply_regex_profile`. For a one-off edit, `test_regex_chain` returns the transformed text without saving a profile. See the [agent guide](skill/DeleteNewline/SKILL.md) for examples.

Install the Windows app with the MSI or MSIX package. Shortcut results use Windows notifications. You can turn them off in **Settings → Notifications**. The selected text and the transformed text stay out of notifications.

Shortcuts read one selected range through Windows UI Automation or directly from the editor. They copy plain text, leave the source document untouched and cancel if the clipboard changes while processing. If an app cannot expose a selection, paste the text into **Test regex chain** and copy the result from the lower box. Password fields and multiple selections are skipped.

| Connection | Use it for |
|---|---|
| `DeleteNewline --mcp-stdio` | Launch a read-only MCP server without a window, tray icon or network listener. |
| `http://127.0.0.1:39333/mcp/text` | Use the same three read-only tools while the Windows app is running. |
| `http://127.0.0.1:39333/mcp` | Run transformations and manage shared profiles, groups, rules, card order and settings from a trusted local client. |

Changes saved through MCP appear in the open editor and survive restarts. People and agents can edit or delete the same profiles and groups. Removing a group keeps its profiles unless the client explicitly requests deletion of its contents. Shortcuts stay under desktop control. Running a profile or testing a chain leaves no history and never replaces a saved example.

Both HTTP addresses use the default port. The Rust engine, CLI and stdio server also run on Linux. Build them with `cargo build --locked --release -p delete-newline-host`. The CLI and stdio server accept `--data-dir` to select a folder containing `Settings.json`. The Windows desktop app always uses its installed settings.

## Windows performance

[WinUI 3 v3.2.7](https://github.com/Cyp9715/DeleteNewline/releases/tag/3.2.7) → **GPUI v4.0.0 preview** · Windows 11 · Ryzen 7 5700X3D

| Workload | Private RAM (MiB) | System CPU | Change with GPUI |
|:---|---:|---:|:---|
| 300 MCP transformations (8 KiB each, 30 s) | 109.7 → 1.6 | 0.215% → 0.016% | **98.5% less RAM** and **92.4% less CPU** (median) |
| Idle in the system tray | 62.8 → 1.3 | &lt;0.01% → &lt;0.01% | **98.0% less RAM** |
| Editor open and idle | 67.2 → 25.2 | &lt;0.01% → 0.05% | **62.5% less RAM**, higher idle CPU |

Values are medians of three runs. GPUI editor totals include the tray host. CPU usage during the MCP workload varied from 0.212% to 0.231% with WinUI 3 and from 0.003% to 0.117% with GPUI. Both builds returned the expected text for all 900 requests.
