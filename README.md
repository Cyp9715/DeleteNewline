# Delete Newline

[Microsoft Store](https://apps.microsoft.com/detail/9nc17sl0vv5s) · [Agent guide](skill/DeleteNewline/SKILL.md) · [MIT license](LICENSE)

Turn a recurring text edit into a reusable regular expression profile. Run it on selected text with a keyboard shortcut, or ask an AI agent to use the same rules on a document, export, or log.

The Rust engine runs locally. Closing the GPUI editor leaves a small tray process available for shortcuts and the optional local MCP server.

![Delete Newline showing example profiles, keyboard shortcuts, and profile groups](docs/images/profiles.png)

## Try it on Windows

Install or update Delete Newline through the [Microsoft Store](https://apps.microsoft.com/detail/9nc17sl0vv5s) on Windows 11 version 24H2 or later.

1. Open Delete Newline. On a fresh installation, **Remove line breaks** is assigned to **Alt+F1**. The other profiles in the screenshot are examples.
2. Select a few lines of text in another app. Press **Alt+F1** and release the keys.
3. Press **Ctrl+V** where you want the result. Each run of line breaks becomes one space. The original selection stays in place until you paste over it.

After the first launch, new installations start with Windows and show shortcut notifications silently. Change either preference under **Settings → General**.

If the shortcut appears in red, double-click the profile and choose another combination under **Shortcut settings**. Some apps restrict access to selected text or copying. You can also paste the text into **Test regex chain** and copy the result from the lower box.

## Create a profile

Suppose a schedule uses US dates. You want `04/18/2027    Choose a venue` to become `2027-04-18    Choose a venue`.

1. Select **+**, then use the pencil icon to name the profile **Format dates**.
2. Under **Regex chain**, enter `(\d{2})/(\d{2})/(\d{4})` in **Regular expression** and `$3-$1-$2` in **Replace with**.
3. Paste a sample into **Test regex chain**. Check that the dates change and the task names stay intact. This pattern assumes two-digit months and days and does not validate calendar dates.
4. Assign a shortcut if you want one. Changes are saved automatically.

Each rule receives the previous rule's output. Use **Add regex item** to add a step, or drag the empty space in a row to change the order.

Press **Ctrl+F** to search by name. Double-click a matching group to see the results inside it. Go back to restore your previous search.

Drag a profile to the center of another card to group them, or to either edge to reorder it. The orange line marks the drop position. Right-click for actions such as **Remove from group** and **Ungroup**.

## Use an AI agent

Open Delete Newline once, then start a new session in your agent. Select the [`delete-newline` skill](skill/DeleteNewline/SKILL.md), describe the edit, and paste your text.

| Client | How to select the skill |
| --- | --- |
| [ChatGPT desktop](https://learn.chatgpt.com/docs/skills-and-plugins) | Type `@` and select `delete-newline` from the suggestions. |
| [Codex](https://developers.openai.com/codex/skills/) | Type `$delete-newline`. In the CLI or IDE, you can also use `/skills`. |
| [Claude Code](https://code.claude.com/docs/en/skills) | Type `/delete-newline` in a local session. |
| [Claude Cowork](https://code.claude.com/docs/en/skills#use-skills-in-cowork-and-cloud-sessions) | Enable the skill in your Claude account first. Start a new task, then type `/` or open `+` to [browse available skills](https://support.claude.com/en/articles/13837440-use-plugins-in-claude). |

Try this in Codex with a line from the schedule above.

> `$delete-newline` Convert the US dates to YYYY-MM-DD. Keep task names and order. Run once without saving a profile.
>
> `04/18/2027    Choose a venue`

The result is `2027-04-18    Choose a venue`.

The Windows app installs the skill in `~/.agents/skills/delete-newline` and `~/.claude/skills/delete-newline`. Cowork does not read these local folders. If the skill is missing, [upload it to your Claude account](https://support.claude.com/en/articles/12512180-use-skills-in-claude). To run transformations, the agent also needs access to the local Delete Newline executable or a compatible MCP connection.

![A one-off agent run showing the request, original schedule and verified output](docs/images/agent-example.png)

For recurring work, ask the agent to save the tested chain under a descriptive name using the full MCP connection. Changes appear in the editor and remain available in later sessions. Assign shortcuts yourself in the desktop app. One-off runs leave the profile library unchanged.

### Connect over MCP

In **Settings**, check **MCP server** and copy the address into your client's MCP configuration. The app listens on this PC only. These are the default addresses.

| Connection | Access |
| --- | --- |
| `http://127.0.0.1:39333/mcp/text` | Find profiles, apply one, or test a temporary chain. |
| `http://127.0.0.1:39333/mcp` | Also create, edit, reorder, and delete shared profiles and groups, and change settings. Use with trusted clients. |
| `DeleteNewline --mcp-stdio` | Run the read-only tools without the editor, tray, or HTTP listener. |

Agents can call `get_regex_profiles` with a search term, then `apply_regex_profile` by name and group. For a one-off edit, use `test_regex_chain`. Agent runs take text directly and leave the clipboard alone. Your choice of AI client determines where the prompts you send to it are processed.

### Use the command line

With the executable on your path, run `DeleteNewline --profiles` to list saved profiles. For a single transformation, pass one JSON object on standard input. This PowerShell example reformats a date.

```powershell
'{"input":"04/18/2027","chain":[{"regex":"([0-9]{2})/([0-9]{2})/([0-9]{4})","replace":"$3-$1-$2"}]}' | DeleteNewline --transform | Out-String
```

Read `output` on success. The Windows [PowerShell helper](skill/DeleteNewline/Invoke-DeleteNewline.ps1) can locate the installed executable for you.

## Upgrading from WinUI 3

- Store updates keep your saved profiles and shortcuts. Use **Settings → Export** to back them up. **Import** can replace existing profiles.
- The engine now uses Rust's `fancy-regex`. Retest important patterns, especially those relying on .NET-specific syntax or Unicode behavior.
### Why we removed OCR

Windows 11 now includes text recognition in [Snipping Tool](https://support.microsoft.com/en-us/windows/apps/use-snipping-tool-to-capture-screenshots). We removed our own OCR feature to focus on what we built Delete Newline for — **transforming text with regular expressions**.

To work with text in an image, press **Win+Shift+S**, capture the area, and choose **Text actions**. Copy the text into your editor, select it, and run a Delete Newline profile.

## Build from source

For Windows development, use stable Rust with the x64 MSVC toolchain, Visual Studio C++ build tools, and the Windows SDK. Run `cargo test --workspace --release --locked` to test the workspace and `cargo build --workspace --release --locked` to build the desktop app.

For the engine, CLI, and stdio MCP server on Linux, run `cargo build --release --locked -p delete-newline-host`.
