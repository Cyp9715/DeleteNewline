using Windows.System;

namespace Delete_Newline.Helpers;

// RegisterHotKey reserves IDs above 0xbfff. A VK and four modifier bits fit
// without collisions, allocations or a cryptographic hash.
public static class HotkeyHasher
{
    public static int GenerateHotkeyHash((VirtualKeyModifiers Modifiers, VirtualKey Key) hotkey)
        => ((int)hotkey.Modifiers << 8) | (int)hotkey.Key;
}
