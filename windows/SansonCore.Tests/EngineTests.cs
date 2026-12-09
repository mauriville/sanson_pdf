using Sanson.Core;
using Xunit;

namespace SansonCore.Tests;

public sealed class EngineFixture : IDisposable
{
    public PdfEngine Engine { get; } = new(null);
    public void Dispose() => Engine.Dispose();
}

public sealed class EngineTests(EngineFixture fixture) : IClassFixture<EngineFixture>
{
    [Fact]
    public async Task OpensAndRendersPdfThroughGeneratedBindings()
    {
        var engine = fixture.Engine;
        using var session = await engine.OpenSession(Fixture("sample.pdf"), null);
        var document = session.Info().Document;
        Assert.True(document.PageCount > 0);
        Assert.Equal(document.PageCount, (uint)document.PageSizes.Length);

        using var request = engine.BeginRender(document.Id, 0, new RenderOptions.Page(1));
        var bitmap = await request.Render();
        Assert.NotNull(bitmap);
        Assert.True(bitmap.Width > 0 && bitmap.Height > 0);
        Assert.Equal(bitmap.Width * bitmap.Height * 4, (uint)bitmap.Pixels.Length);

        using var thumbnail = engine.BeginRender(document.Id, 0, new RenderOptions.Thumbnail(128));
        var preview = await thumbnail.Render();
        Assert.NotNull(preview);
        Assert.InRange(Math.Max(preview.Width, preview.Height), 1u, 128u);
    }

    [Fact]
    public async Task CancelsAndSupersedesRendersInLongDocument()
    {
        var engine = fixture.Engine;
        using var session = await engine.OpenSession(Fixture("multipage-220.pdf"), null);
        var document = session.Info().Document;
        using var layout = new PageLayout(document.PageSizes, 1, 16);
        var frames = layout.Frames();
        Assert.Equal(220, frames.Length);
        var viewport = layout.VisiblePages(frames[200].Top, frames[200].Height);
        Assert.Equal(new VisiblePages(200, 1), viewport);

        using var canceled = engine.BeginRender(document.Id, 200, new RenderOptions.Page(1));
        canceled.Cancel();
        Assert.Null(await canceled.Render());

        using var stale = engine.BeginRender(document.Id, 200, new RenderOptions.Page(1));
        using var latest = engine.BeginRender(document.Id, 200, new RenderOptions.Page(2));
        Assert.Null(await stale.Render());
        Assert.NotNull(await latest.Render());
    }

    [Fact]
    public async Task ReportsPasswordRequiredAndOpensWithCorrectPassword()
    {
        string path = Path.Combine(Path.GetTempPath(), $"Sanson-{Guid.NewGuid():N}.pdf");
        try
        {
            var engine = fixture.Engine;
            using var source = await engine.OpenSession(Fixture("sample.pdf"), null);
            var permissions = new Permissions(true, true, true, true, true, true);
            engine.RunTool(new PdfTool.Protect("viewer-test", null, permissions), source, null, path);

            await Assert.ThrowsAsync<SansonException.PasswordRequired>(() => engine.OpenSession(path, null));
            await Assert.ThrowsAsync<SansonException.PasswordRequired>(() => engine.OpenSession(path, "wrong"));
            using var unlocked = await engine.OpenSession(path, "viewer-test");
            Assert.True(unlocked.Info().Document.Encrypted);
        }
        finally
        {
            File.Delete(path);
        }
    }

    private static string Fixture(string name) =>
        Path.Combine(AppContext.BaseDirectory, "Fixtures", name);
}
