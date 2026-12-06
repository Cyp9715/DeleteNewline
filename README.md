# Delete Newline

We're rebuilding Delete Newline with GPUI.

## Windows benchmark

We compared [3.2.7 (WinUI 3)](https://github.com/Cyp9715/DeleteNewline/releases/tag/3.2.7) and [4.0.0 (GPUI)](https://github.com/Cyp9715/DeleteNewline/commit/6b58eda90f0338cb3f0812917a3b430a684a80c1) on the same PC. Each value is the median of three 30-second runs.

| Scenario | WinUI 3 CPU | GPUI CPU | WinUI 3 private RAM | GPUI private RAM | RAM reduction |
|---|---:|---:|---:|---:|---:|
| Editor open, idle | &lt;0.01% | 0.06% | 69.1 MiB | 26.5 MiB | 61.7% |
| In the tray, idle | &lt;0.01% | &lt;0.01% | 65.0 MiB | 1.4 MiB | 97.8% |
| In the tray, 300 MCP transformations | 0.24% | 0.07% | 111.3 MiB | 1.5 MiB | 98.7% |

With the editor open, the GPUI build used less memory but more CPU at idle. Closing the window hides the WinUI 3 editor. In the GPUI build, it shuts down the editor process and leaves only the tray host running.

<details>
<summary>Test setup and methodology</summary>

- **System** — Windows 11 Pro 26300.9974, Ryzen 7 5700X3D (16 logical processors), 32 GiB RAM, 150% display scaling. Tested on December 7, 2026.
- **Builds** — Both were x64 Release builds. We built 3.2.7 from the release tag and registered it under a temporary package identity. We extracted 4.0.0 from the MSI.
- **Setup** — The apps ran simultaneously on separate inactive Windows desktops. Both used a 1590 × 1101 px client area, dark mode, 12 profiles, no assigned hotkeys, notifications off and MCP on.
- **Sampling** — We restarted both apps for each run and waited 10 seconds after opening or closing the window. GPUI figures include both the host and editor while the window was open.
- **CPU** — We divided [user and kernel CPU time](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocesstimes) by elapsed time and the number of logical processors. Percentages reflect total system capacity.
- **Memory** — We sampled the [private working set](https://learn.microsoft.com/en-us/windows/win32/api/psapi/ns-psapi-process_memory_counters_ex2) once per second and took the median for each run. This excludes shared and GPU memory. We calculated reductions before rounding.
- **MCP workload** — Each request processed 8 KiB of text (`Alpha\r\nBeta\t\t42\n` repeated 512 times). Two rules replaced line breaks and runs of spaces or tabs with single spaces. After 20 warm-up calls, we ran `test_regex_chain` 10 times per second and verified every result. CPU usage ranged from 0.21% to 0.32% for WinUI 3 and from 0.03% to 0.11% for GPUI across the three runs.

These tests cover idle resource use and MCP transformations. They exclude startup and interactive editing.

</details>
