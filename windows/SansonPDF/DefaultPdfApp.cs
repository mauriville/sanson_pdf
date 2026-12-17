using Microsoft.Win32;
using System.Runtime.InteropServices;
using Windows.System;

namespace SansonPDF;

internal static partial class DefaultPdfApp
{
    private const string RegisteredName = "Sanson PDF (WinUI)";
    private const string Capabilities = @"Software\SansonPDF\WinUI\Capabilities";
    private const string PdfProgId = "SansonPDF.WinUI.PDF";
    private const uint AssocStrExecutable = 2;
    private const int BufferRequired = 1; // S_FALSE

    internal static bool IsRegistered()
    {
        using var apps = Registry.CurrentUser.OpenSubKey(@"Software\RegisteredApplications");
        using var types = Registry.CurrentUser.OpenSubKey($@"{Capabilities}\FileAssociations");
        using var command = Registry.CurrentUser.OpenSubKey($@"Software\Classes\{PdfProgId}\shell\open\command");
        return Matches(apps?.GetValue(RegisteredName) as string, Capabilities) &&
            Matches(types?.GetValue(".pdf") as string, PdfProgId) &&
            Matches(command?.GetValue("") as string, $"\"{Environment.ProcessPath}\" \"%1\"");
    }

    internal static unsafe bool IsDefault()
    {
        uint length = 0;
        if (AssocQueryString(0, AssocStrExecutable, ".pdf", "open", null, ref length) != BufferRequired ||
            length == 0)
            return false;

        var executable = new char[checked((int)length)];
        fixed (char* buffer = executable)
        {
            return AssocQueryString(0, AssocStrExecutable, ".pdf", "open", buffer, ref length) == 0 &&
                Matches(new string(buffer), Environment.ProcessPath);
        }
    }

    internal static async Task<bool> OpenSettingsAsync() =>
        await Launcher.LaunchUriAsync(new Uri(
            $"ms-settings:defaultapps?registeredAppUser={Uri.EscapeDataString(RegisteredName)}"));

    private static bool Matches(string? left, string? right) =>
        string.Equals(left, right, StringComparison.OrdinalIgnoreCase);

    [LibraryImport("shlwapi.dll", EntryPoint = "AssocQueryStringW", StringMarshalling = StringMarshalling.Utf16)]
    private static unsafe partial int AssocQueryString(uint flags, uint str, string association,
        string extra, char* output, ref uint length);
}
