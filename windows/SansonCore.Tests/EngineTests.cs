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

    [Fact]
    public async Task EditsFormsAndPagesAndExportsTheUnsavedSession()
    {
        var engine = fixture.Engine;
        string folder = Path.Combine(Path.GetTempPath(), $"Sanson-{Guid.NewGuid():N}");
        Directory.CreateDirectory(folder);
        try
        {
            using var session = await engine.OpenSession(Fixture("form-sample.pdf"), null);
            var original = session.Info();
            var name = Assert.Single(original.Fields, field => field.Name == "Name");
            var filled = session.SetField(name.Id, new FieldValue.Text("Sanson Windows"));
            Assert.True(filled.Document.Dirty);
            Assert.Equal("Sanson Windows", Assert.Single(filled.Fields, field => field.Id == name.Id).Value);
            var rotated = session.Apply(new PageEdit.Rotate([0], 90));
            Assert.Equal(original.Document.PageSizes[0].HeightPt, rotated.Document.PageSizes[0].WidthPt);
            Assert.Equal(original.Document.PageSizes[0], session.Undo().Document.PageSizes[0]);
            Assert.Equal(rotated.Document.PageSizes[0], session.Redo().Document.PageSizes[0]);
            session.Undo();

            string output = Path.Combine(folder, "watermarked.pdf");
            var watermark = new PdfTool.Watermark("DRAFT", 32, 0.25f, -45);
            var exported = engine.RunTool(watermark, session, Fixture("form-sample.pdf"), output);
            Assert.Equal(output, Assert.Single(exported.Paths));
            Assert.True(session.Info().Document.Dirty);
            using var exportedSession = await engine.OpenSession(output, null);
            Assert.Equal("Sanson Windows", Assert.Single(exportedSession.Info().Fields, field => field.Name == "Name").Value);

            string saved = Path.Combine(folder, "saved.pdf");
            Assert.False(session.Save(saved).Document.Dirty);
            using var reopened = await engine.OpenSession(saved, null);
            Assert.Equal("Sanson Windows", Assert.Single(reopened.Info().Fields, field => field.Name == "Name").Value);
            Assert.Empty(session.FlattenForms().Fields);
            Assert.NotEmpty(session.Undo().Fields);
        }
        finally { Directory.Delete(folder, recursive: true); }
    }

    [Fact]
    public async Task ReportsUncheckedRadioGroupAndFixtureDefaults()
    {
        using var session = await fixture.Engine.OpenSession(Fixture("form-sample.pdf"), null);
        var fields = session.Info().Fields;
        var radios = fields.Where(field => field.Kind == FormFieldKind.RadioButton).ToArray();
        Assert.Equal(2, radios.Length);
        Assert.All(radios, radio => Assert.False(radio.Checked));
        var name = Assert.Single(fields, field => field.Name == "Name");
        Assert.Equal("Initial", name.Value);
        var region = Assert.Single(fields, field => field.Name == "Region");
        Assert.Equal(2, region.Options.Length);
        var checkedRadio = session.SetField(radios[0].Id, new FieldValue.Checked(true));
        var after = checkedRadio.Fields.Where(field => field.Kind == FormFieldKind.RadioButton).ToArray();
        Assert.True(after[0].Checked);
        Assert.False(after[1].Checked);
    }
}
