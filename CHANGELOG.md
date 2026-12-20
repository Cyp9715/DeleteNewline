# Changelog

## 4.0.4 — 2026-12-20

- Shortcuts now use Ctrl+C to capture selected text, preserving line breaks as copied by the source app.
- Settings are grouped by purpose. Choose Off, Silent (default), or With sound for shortcut notifications in Settings or the tray menu.
- The title bar follows the selected theme.
- New installations start with Windows and use Korean for South Korea or English elsewhere, based on the Windows region.

## 4.0.3 — 2026-12-20

- Fixed an intermittent issue where moving the mouse during a hotkey operation could leave the selected text unchanged.

## 4.0.2 — 2026-12-20

- Press **Ctrl+F** to find profiles and groups by name. Going back restores your search and scroll position.
- The orange line and gradient now follow the card edge you point to. Cards no longer show pop-ups on hover.

## 4.0.1 — 2026-12-19

- Supply transparent taskbar icons for both Windows themes in the Store package.
- Join Unicode line and paragraph breaks with **Alt+F1**. Update the original, unmodified 4.0.0 preset once and preserve custom rules and deleted presets.

## 4.0.0 — 2026-12-19

- Set up **Remove line breaks** on **Alt+F1** for new Windows users. Preserve existing settings, including empty or missing profile lists.
- Offer three read-only text tools at `/mcp/text` alongside the full `/mcp` catalog. Search profile and group names and descriptions. Copy either URL from Settings.
- Install the `delete-newline` skill only in `~/.agents/skills` and `~/.claude/skills`. Remove unmodified duplicate copies from the earlier preview and preserve user edits.
- Let agents discover profiles without loading saved samples or rules, request a single profile and skip the input echo in a test. Optional revision checks reject stale reads and edits after a reorder, another save or a restart.
- Reuse an MCP worker during bursts, release it after idle time and skip capture allocation for literal replacements. Keep the saved MCP preference when the port is temporarily unavailable at startup.
- Share saved profiles with the editor pipe writer so repeated edits no longer copy every sample into queued updates.
- Allow the desktop and MCP to save settings while the CLI reads an earlier snapshot. Keep the previous settings if another program blocks replacement.
- Show the editor process as GPUI in Task Manager. Keep the window title and tray host name as Delete Newline.
- Start with the saved theme or Dark on first launch. Use Microsoft Fluent 2 colors for the light theme, matching orange floating controls and rounded Lucide icons for settings, add and MCP copy.
- Left-align editor section headings and field labels. Center short regex patterns and replacements, with horizontal scrolling for long values. Restore shortcut guidance, shrink group and profile headers, and allow multiple lines in descriptions.
- Remove the outlines from the floating controls. Hide tooltips and floating captions while dragging cards or rules.
- Localize editor and Windows notifications, input menus and startup errors in English and Korean. Identify the failing rule in preview errors.
- Restore the 3.2.7 profile card layout, including descriptions and gray or red shortcuts.
- Assign or clear shortcuts directly above the regex chain. Keep group selection in the name and description dialog. Simplify the chain editor and remove the copy button. Keep group descriptions available on hover and through MCP.
- Mark dragged cards with a dashed orange outline. Widen both reorder zones and keep the orange insertion line between cards. Fade orange from the line to just past the center of the destination card. Outline the whole destination for grouping. Remove a group when its last member leaves. Keep Ungroup in the group context menu.
- Use Windows notifications for shortcut results and host warnings. Keep validation, recovery and confirmation controls in the editor.
- Read the selected text through Windows UI Automation or the editor. For apps with custom selection handling, request a single Ctrl+C after the shortcut is released and verify the copy source. Cancel a pending result if a newer copy or shortcut takes precedence.
- Suppress unintended menu activation for Alt and Windows shortcuts while keeping held modifiers available for the next shortcut.
- Restore window position, size and maximized state when reopening from the tray.
- Support mouse back and forward buttons. Drag rule rows by their blank space while retaining text selection inside inputs.
- Align the scroll thumb with the right edge, lighten dark text fields and float notifications over the bottom of the window. Remove the version from the window title and save silently.

- Show draggable scrollbars for overflowing profile lists, group lists, settings and editors. Keep two columns at minimum width.
- Widen the native side and bottom resize targets with DPI scaling. Preserve window stacking when refreshing settings during a resize.
- Open or restore the editor from the Start menu even when the saved login preference starts the app in the tray.

- Drop profiles onto one another to create a group, or onto a collapsed group to add them. Move several profiles in one operation. Remove the search and group creation controls.
- Reorder whole groups, empty groups and mixed selections by dragging. Show an insertion line for sorting and highlight the card for grouping. Persist group positions without changing profile indices when moving just a group. Scroll at the edges during a drag.
- Use short Import and Export labels. Keep the port and toggle visible on narrow settings pages. Enable the loopback MCP server by default and preserve existing preferences.
- Move the tray host, global hotkeys, clipboard, settings, MCP server and offline command to Rust. Remove the managed runtime from the installer. Check imported patterns for differences in .NET-only syntax and Unicode matching.
- Keep the original GPUI profile cards, editor and settings layout. Remove the sidebar and the redundant heading above the profile list.
- Match top and left margins around the fixed-width cards. Center group titles and keep deletion in the context menu and the Delete key. The Settings icon floats at the lower left and the add button at the lower right. Neither reserves space in the grid. Maintain the bundled Codex skill automatically without adding controls to Settings.
- Close the editor process when the window closes. Keep an event-driven Windows tray host for shortcuts and the optional local MCP server.
- Remove the screen capture and optical character recognition components, settings and MCP tools.
- Select groups and profiles together with Ctrl and Shift. Right-click a group to ungroup it or delete it with its profiles. Inside a group, right-click selected profiles to move them out or delete them. Confirm the total before deleting, and cancel the entire operation if membership changes.
- Add the bundled Codex skill, an offline JSON command and the read-only `apply_regex_profile` MCP tool. Keyboard shortcuts and agent requests share one catalog and one Rust regex engine.
- Build a per-user x64 MSI and a separate unsigned Store MSIX.

## 3.2.7 — 2026-11-05

- Match the MCP title, description, and right-side controls to the other Settings cards, with the copyable URL below the description.
- Use the shared description spacing and expand the English and Korean guidance for connecting an AI client on the same PC.
- Add regression coverage for the MCP card alignment and spacing.

## 3.2.6 — 2026-11-05

- Show the configured MCP server URL in a compact Settings card with a copy icon.
- Enable copying while the MCP server is on and show a disabled gray icon when it is off, including state changes made through MCP.
- Update the displayed URL when the port changes, tighten the card spacing, and provide a short connection hint in English and Korean.

## 3.2.5 — 2026-10-20

- Reduce memory use when repeatedly opening, cancelling, or completing text captures. Keep the frozen preview sharp and preserve OCR resolution.
- Release closed capture windows and their images promptly, and copy image pixels directly instead of creating large BMP streams for preview and recognition.
- Restore left-aligned regex profile cards with a consistent inset, as in 3.1.7. Keep their size and internal spacing stable when resizing, including fractional display scaling, and retain two columns at the minimum window width.
- Reduce temporary memory allocations when reading MCP requests and sending JSON responses. Reject an invalid explicit profile index instead of testing a different profile through a legacy alias.
- Clarify that MCP works with compatible AI clients, whether their models run locally or remotely.

## 3.2.4 — 2026-10-18

- Follow Windows language preferences on first use, with English as the fallback for unsupported languages. Preserve an explicitly saved interface language.
- Read Windows language preferences independently of the app's language override, so a previous override cannot change automatic system-language detection.
- Apply the selected language before creating the first screen so navigation, guidance, notifications, and the first-use starter profile use the correct language from startup.
- Keep the editable Alt+F1 starter and its `[\r\n]+` to single-space rule, including permanent deletion and saved-profile preservation.

## 3.2.3 — 2026-10-18

- Add a localized Remove line breaks starter profile on first use, assigned to Alt+F1. Its `[\r\n]+` pattern replaces CRLF, LF, CR, and consecutive line breaks with a single space.
- Create the starter only when no profile collection has been saved. Preserve existing profiles and explicitly empty collections, so deleting the starter remains effective after restarting.
- Persist the starter before registering its shortcut and complete initialization before showing the app. Keep existing shortcut conflict handling when Alt+F1 is already in use.
- Document the starter workflow and cover first use, saved edits, deletion, restart, and mixed line endings with regression tests.

## 3.2.2 — 2026-10-18

- Restore global regex and OCR shortcuts when switching to another application while the shortcut recorder retains focus. Suspend shortcuts only while recording in the active app window, and restore them when the recorder unloads.
- Track configured and active native hotkeys separately to avoid duplicate registrations, preserve conflict detection during recording, and retry failed registrations on recovery. Read current keyboard modifiers when recording a shortcut so app switches cannot leave stale modifier keys.
- Fix clipboard transformations being skipped when another application's copied text is rendered on demand. Confirm the text against a stable clipboard version before transforming it, while retaining protection against overwriting a newer copy.
- Keep a single profile and incomplete rows in the first available column. Center the complete column grid with balanced outer margins while preserving fixed card dimensions and text positions during resizing.
- Restore the standard WinUI profile selection template and use a clear three-pixel accent border for multiple selection in both themes. Preserve native focus, drag, and reorder feedback.
- Add regression coverage for shortcut recording, window activation, native registration bookkeeping, delayed clipboard rendering, and newer clipboard changes.

## 3.2.1 — 2026-10-18

- Restore the original input/output layout in Test Regex Chain. Remove the line-ending selector and its extra guidance while keeping automatic newline correction and existing sample formats.
- Center the fixed-width regex profile grid so unused horizontal space is shared equally on both sides, while preserving card dimensions and text layout during resizing.
- Align Text capture with the regex editor's page margins, content width, and compact section headings. Move the introduction into the capture card and use the standard control height for Start capture.
- Share form layout and heading styles between capture and regex editing to keep their spacing and typography consistent.

## 3.2.0 — 2026-10-18

This release keeps text cleanup as the main workflow and improves the reliability of regex processing, optional OCR, and local MCP access.

### Text cleanup

- Bound regex execution with a 250 ms match timeout and a two-second chain budget. Invalid patterns, replacement escapes, and timeouts stop the chain without replacing copied text with an error message.
- Run transformations and debounced editor previews off the UI thread. Ignore stale previews and preserve newer clipboard content that arrives during processing.
- Fix the regex test editor's CR-only Enter behavior with explicit CRLF, LF, and CR input modes. Preserve the selected mode per profile, repair legacy CR-only samples when opened, and remove the obsolete workaround warning. Clipboard and MCP transformations continue to use their exact input.
- Support transformations whose valid result is an empty string. Leave unchanged clipboard data alone, including its other formats.
- Expire pending hotkey copy requests so failed copies do not transform unrelated clipboard changes later.
- Serialize settings writes and replace files atomically. Coalesce rapid profile edits and flush them before exiting from the tray.
- Keep page content centered when resizing the window. Restore the OCR page's viewport-sized Grid around its width-limited content, explicitly stretch vertical scroll content, and remove the settings footer's unnecessary fixed width.
- Use fixed-size regex profile cards that fit at least two columns at the minimum window width. Keep card contents, text wrapping, and spacing stable while resizing; allow additional columns in wider windows and show full truncated names in tooltips.
- Align OCR cards and the language manager with Settings: shared 15-pixel padding, five-pixel gaps, four-pixel corners, and matching dark surfaces. Hide closed language guidance from layout. Refresh light-theme page, card, input, and replacement-text colors throughout the app.

### OCR

- Keep OCR as an optional local capture tool. Give Start capture a prominent action button and group it with the recognition language. Keep shortcut settings compact and Windows language management collapsed by default.
- Add a shortcut clear button, accessible control names, a missing-language explanation, and progress feedback for language management.
- Recognize the selected area from the frozen screenshot, avoiding capture controls and changes to the live desktop.
- Fit large captures within Windows OCR limits before recognition, avoid unnecessary second passes, and preserve Windows' language-aware spacing.
- Keep screenshot ownership explicit and release it when capture ends. Ignore empty drag selections and use the final pointer position.

### MCP

- Return profile lists as `{ "profiles": [...] }` so `structuredContent` conforms to MCP's object requirement. Clients that read a top-level array should use the `profiles` field.
- Negotiate supported protocol versions instead of echoing arbitrary client versions. Support `2025-03-26`, `2025-06-18`, and `2025-11-25`.
- Use stateless Streamable HTTP JSON responses. Remove the fixed session identifier and placeholder SSE response; GET correctly returns 405.
- Validate JSON-RPC requests, UTF-8, HTTP framing, request size, Host and Origin, tool arguments, and existing profile indexes. Support chunked HTTP request bodies.
- Close active sockets on shutdown, bound concurrent connections and I/O waits, and serialize tool calls. Dispatch app state access to the UI thread.
- Reject invalid MCP regex edits before saving and return regex test failures as tool errors.

### Maintenance

- Correct the README's newline pattern, document optional OCR and MCP setup, and add Windows test/build CI for x64 and ARM64.
- Preserve the existing package identity for updates. Microsoft Store submission remains a separate distribution step.
