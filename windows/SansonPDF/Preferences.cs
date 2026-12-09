using System.Text.Json;

namespace SansonPDF;

internal sealed record ReadingPosition(uint Page, float Zoom);
internal sealed record RecentDocument(string Path, ReadingPosition Position);

internal sealed class Preferences
{
    private static readonly string FilePath = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
        "SansonPDF", "windows-viewer.json");

    private readonly List<RecentDocument> documents;

    public Preferences()
    {
        try
        {
            documents = JsonSerializer.Deserialize<List<RecentDocument>>(File.ReadAllText(FilePath)) ?? [];
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or JsonException)
        {
            documents = [];
        }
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
            Directory.CreateDirectory(Path.GetDirectoryName(FilePath)!);
            string temporaryPath = FilePath + "." + Guid.NewGuid().ToString("N") + ".tmp";
            try
            {
                File.WriteAllText(temporaryPath, JsonSerializer.Serialize(documents));
                File.Move(temporaryPath, FilePath, overwrite: true);
            }
            finally
            {
                File.Delete(temporaryPath);
            }
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            System.Diagnostics.Debug.WriteLine(error);
        }
    }

    public static bool SamePath(string left, string right) =>
        StringComparer.OrdinalIgnoreCase.Equals(left, right);
}
