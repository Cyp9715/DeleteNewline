using System.Runtime.InteropServices;
using Delete_Newline.Services;

namespace Delete_Newline;

internal static class Program
{
    [DllImport("kernel32", CharSet = CharSet.Unicode)]
    private static extern int GetCurrentPackageFullName(ref uint length, nint buffer);

    [STAThread]
    private static int Main(string[] args)
    {
        if (args is ["--remove-login-entry"])
        {
            try { Services.Mcp.AppMcpSettingsRepository.RemoveLoginEntry(); return 0; }
            catch (IOException) { return 2; }
            catch (UnauthorizedAccessException) { return 2; }
        }
        if (args is ["--install-skill"])
        {
            try { SkillInstaller.InstallBundled(); return File.Exists(Path.Combine(SkillInstaller.Folder, "SKILL.md")) ? 0 : 2; }
            catch (IOException) { return 2; }
            catch (UnauthorizedAccessException) { return 2; }
        }
        try
        {
            uint length = 0;
            bool packaged = GetCurrentPackageFullName(ref length, 0) == 122;
            string folder = packaged ? Windows.Storage.ApplicationData.Current.LocalFolder.Path :
                Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "CypSoft", "DeleteNewline");
            // An isolated local data directory lets integration tests run without altering personal profiles.
            if (!packaged && args is ["--data-dir", var path, ..]) folder = Path.GetFullPath(path);
            if (args.LastOrDefault() is "--transform" or "--profiles")
                return TransformCommand.Run(Path.Combine(folder, "Settings.json"), args[^1] == "--profiles");
            string id = Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(
                System.Text.Encoding.UTF8.GetBytes(folder.ToUpperInvariant())))[..16];
            string title = $"CypSoft.DeleteNewline.{id}";
            using var mutex = new Mutex(true, @"Local\" + title, out bool first);
            if (!first) { DesktopWindow.Activate(title); return 0; }
            using var window = new DesktopWindow(title);
            var host = new DesktopHost(window, folder, packaged, args is not ["--data-dir", _]);
            window.Post(async _ =>
            {
                try { await host.StartAsync(); }
                catch (Exception ex) { DesktopWindow.Alert(ex.Message); DesktopWindow.Stop(); }
            }, null);
            window.Run();
            GC.KeepAlive(host);
            return 0;
        }
        catch (Exception ex) { DesktopWindow.Alert(ex.Message); return 1; }
    }
}
