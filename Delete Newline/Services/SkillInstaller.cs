namespace Delete_Newline.Services;

internal static class SkillInstaller
{
    public static string Folder => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), ".agents", "skills", "DeleteNewline");

    public static bool Install(string source, string target)
    {
        // Publish the complete folder at once. Never replace an existing user skill.
        if (Directory.Exists(target)) return false;
        var parent = Directory.CreateDirectory(Path.GetDirectoryName(target)!);
        string temp = Path.Combine(parent.FullName, $".DeleteNewline-{Guid.NewGuid():N}");
        Directory.CreateDirectory(temp);
        try
        {
            File.Copy(Path.Combine(source, "SKILL.md"), Path.Combine(temp, "SKILL.md"));
            File.Copy(Path.Combine(source, "Invoke-DeleteNewline.ps1"), Path.Combine(temp, "Invoke-DeleteNewline.ps1"));
            Directory.Move(temp, target);
            return true;
        }
        finally
        {
            if (Directory.Exists(temp))
            {
                File.Delete(Path.Combine(temp, "SKILL.md"));
                File.Delete(Path.Combine(temp, "Invoke-DeleteNewline.ps1"));
                Directory.Delete(temp);
            }
        }
    }

    public static bool InstallBundled() => Install(Path.Combine(AppContext.BaseDirectory, "Skill"), Folder);

    public static string EnsureOnce(string stateDirectory)
    {
        try
        {
            string marker = Path.Combine(stateDirectory, "skill-v4.installed");
            if (!File.Exists(marker))
            {
                InstallBundled();
                File.WriteAllText(marker, "4");
            }
            return File.Exists(Path.Combine(Folder, "SKILL.md")) ? "installed" : "missing";
        }
        catch (Exception e) when (e is UnauthorizedAccessException or IOException)
        {
            // A read-only home or redirected profile must not block clipboard use.
            return "unavailable";
        }
    }
}
