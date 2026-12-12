# Delete Neline

We're rebuilding Delete Newline with GPUI.

## Windows performance

[WinUI 3 (v3.2.7)](https://github.com/Cyp9715/DeleteNewline/releases/tag/3.2.7) → **GPUI (v4.0.0 preview)**

| Task | Private RAM (MiB) | CPU usage | Change with GPUI |
|:---|---:|---:|:---|
| 300 MCP text transformations in the tray | 110.1 → 1.5 | 0.19% → 0.10% | **98.7% less RAM** and **44.8% less CPU** |
| Idle in the system tray | 63.4 → 1.3 | &lt;0.01% for both | **98.0% less RAM** |
| Editor open and idle | 67.8 → 26.6 | &lt;0.01% → 0.07% | **60.8% less RAM**, higher CPU usage |
