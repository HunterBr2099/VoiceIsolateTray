using System.Text.Json;
using Microsoft.Win32;

namespace VoiceIsolateTray.Core;

internal sealed class Settings
{
    public string? InputId { get; set; }
    public string? OutputId { get; set; }
    public string? MonitorId { get; set; }
    public int Strength { get; set; } = 80;
    public bool Enabled { get; set; } = true;
    public bool SpeechFocus { get; set; }
    public bool ScreenShareSafe { get; set; } = true;
    public bool ResumeAudio { get; set; }
    public int BufferMs { get; set; } = 10;
    public string Theme { get; set; } = "auto";
    public string Language { get; set; } = "auto";
    public int Hotkey { get; set; } = (int)(Keys.Control | Keys.Alt | Keys.N);

    internal static readonly string DirectoryPath = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "VoiceIsolateTray");
    internal static string FilePath => Path.Combine(DirectoryPath, "settings.json");

    public static Settings Load()
    {
        try
        {
            var s = JsonSerializer.Deserialize<Settings>(File.ReadAllText(FilePath)) ?? new();
            s.Strength = Math.Clamp(s.Strength, 0, 100);
            if (s.BufferMs is not (10 or 20 or 40)) s.BufferMs = 10;
            if (s.Theme is not ("auto" or "light" or "dark")) s.Theme = "auto";
            if (s.Language is not ("auto" or "pt" or "en")) s.Language = "auto";
            return s;
        }
        catch (FileNotFoundException) { return new(); }
        catch (DirectoryNotFoundException) { return new(); }
        catch (Exception ex) when (ex is IOException or JsonException or UnauthorizedAccessException)
        {
            Log.Write("Settings could not be read; defaults loaded", ex);
            return new();
        }
    }

    public void Save()
    {
        Directory.CreateDirectory(DirectoryPath);
        var temporary = FilePath + ".tmp";
        File.WriteAllText(temporary, JsonSerializer.Serialize(this, new JsonSerializerOptions { WriteIndented = true }));
        File.Move(temporary, FilePath, true);
    }

    public static bool AutoStart
    {
        get
        {
            using var key = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Run");
            return key?.GetValue("VoiceIsolateTray") is string;
        }
        set
        {
            using var key = Registry.CurrentUser.CreateSubKey(@"Software\Microsoft\Windows\CurrentVersion\Run");
            if (value) key.SetValue("VoiceIsolateTray", $"\"{Environment.ProcessPath}\" --tray");
            else key.DeleteValue("VoiceIsolateTray", false);
        }
    }
}

internal static class Log
{
    public static void Write(string message, Exception? ex = null)
    {
        try
        {
            Directory.CreateDirectory(Settings.DirectoryPath);
            var path = Path.Combine(Settings.DirectoryPath, "app.log");
            if (File.Exists(path) && new FileInfo(path).Length > 256_000)
                File.Move(path, path + ".1", true);
            File.AppendAllText(path, $"{DateTimeOffset.Now:O} {message} {ex}\n");
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException) { }
    }
}
