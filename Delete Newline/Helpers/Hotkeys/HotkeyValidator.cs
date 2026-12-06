using Windows.System;

namespace Delete_Newline.Helpers;

public static class HotkeyValidator
{
    public static bool IsSystemHotkey(VirtualKeyModifiers modifiers, VirtualKey key)
    {
        switch (modifiers)
        {
            case VirtualKeyModifiers.Control:
                return key switch
                {
                    VirtualKey.C or VirtualKey.V or VirtualKey.X or
                    VirtualKey.Z or VirtualKey.Y or VirtualKey.A or
                    VirtualKey.S or VirtualKey.O or VirtualKey.P or
                    VirtualKey.N or VirtualKey.F or VirtualKey.H => true,
                    _ => false
                };

            case VirtualKeyModifiers.Windows:
                return key switch
                {
                    VirtualKey.L or VirtualKey.R or VirtualKey.D or
                    VirtualKey.E or VirtualKey.I or VirtualKey.X or
                    VirtualKey.Tab => true,
                    _ => false
                };

            case VirtualKeyModifiers.Menu:
                return key switch
                {
                    VirtualKey.Tab or VirtualKey.F4 => true,
                    _ => false
                };

        }

        return false;
    }
}
