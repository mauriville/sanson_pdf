using System.Text.Json;
using System.Text.Json.Serialization;
using System.Text.Json.Serialization.Metadata;

namespace SansonPDF;

internal sealed record ReadingPosition(uint Page, float Zoom);
internal sealed record RecentDocument(string Path, ReadingPosition Position);
internal sealed record ViewerSettings(bool FitWidth = true, bool HighlightFields = true,
    bool ShowSidebar = true, int ThumbnailWidth = 110, string? SignatureFolder = null);

[JsonSerializable(typeof(List<RecentDocument>))]
[JsonSerializable(typeof(ViewerSettings))]
internal sealed partial class PreferencesJsonContext : JsonSerializerContext;

internal sealed class Preferences
{
    private static readonly string FilePath = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
        "SansonPDF", "windows-viewer.json");

    private readonly List<RecentDocument> documents;
    private static readonly string SettingsPath = Path.Combine(Path.GetDirectoryName(FilePath)!, "windows-settings.json");
    public ViewerSettings Settings { get; private set; } = new();

    public Preferences()
    {
        try
        {
            documents = JsonSerializer.Deserialize(
                File.ReadAllText(FilePath), PreferencesJsonContext.Default.ListRecentDocument) ?? [];
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or JsonException)
        {
            documents = [];
        }
        try
        {
            var settings = JsonSerializer.Deserialize(
                File.ReadAllText(SettingsPath), PreferencesJsonContext.Default.ViewerSettings);
            if (settings is not null)
                Settings = settings with { ThumbnailWidth = Math.Clamp(settings.ThumbnailWidth, 80, 140) };
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or JsonException)
        {
            System.Diagnostics.Debug.WriteLine(error);
        }
    }

    public void UpdateSettings(ViewerSettings settings)
    {
        WriteJson(SettingsPath, settings, PreferencesJsonContext.Default.ViewerSettings);
        Settings = settings;
    }

    public IEnumerable<RecentDocument> Recent => documents.Take(12);

    public ReadingPosition? PositionFor(string path) =>
        documents.Find(document => SamePath(document.Path, path))?.Position;

    public void Remember(string path, ReadingPosition position)
    {
        documents.RemoveAll(document => SamePath(document.Path, path));
        documents.Insert(0, new RecentDocument(path, position));
        if (documents.Count > 100)
            documents.RemoveRange(100, documents.Count - 100);

        try
        {
            WriteJson(FilePath, documents, PreferencesJsonContext.Default.ListRecentDocument);
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            System.Diagnostics.Debug.WriteLine(error);
        }
    }

    private static void WriteJson<T>(string path, T data, JsonTypeInfo<T> typeInfo)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        string temporaryPath = path + "." + Guid.NewGuid().ToString("N") + ".tmp";
        try
        {
            File.WriteAllText(temporaryPath, JsonSerializer.Serialize(data, typeInfo));
            File.Move(temporaryPath, path, overwrite: true);
        }
        finally { File.Delete(temporaryPath); }
    }

    public static bool SamePath(string left, string right) =>
        StringComparer.OrdinalIgnoreCase.Equals(left, right);
}
