import { readFileSync, statSync, writeFileSync } from "node:fs";
import { defineConfig } from "vite";

const repository = "https://github.com/mauriville/sanson_pdf";
const media = "https://media.githubusercontent.com/media/mauriville/sanson_pdf/main";
const cargo = readFileSync(new URL("../Cargo.toml", import.meta.url), "utf8");
const workspace = cargo.split("[workspace.package]")[1]?.split(/\r?\n\[/)[0];
const version = workspace?.match(/^version\s*=\s*"([^"]+)"/m)?.[1];
if (!version) throw new Error("Missing workspace version in Cargo.toml");

function download(platform, suffix) {
  const name = `Sanson-PDF-${version}-${suffix}`;
  const path = `releases/${platform}/${name}`;
  const file = new URL(`../${path}`, import.meta.url);
  const [checksum, filename] = readFileSync(new URL(`${file.href}.sha256`), "utf8").trim().split(/\s+/);
  if (!/^[a-f0-9]{64}$/i.test(checksum) || filename !== name) {
    throw new Error(`Invalid checksum file for ${path}`);
  }
  const size = statSync(file).size;
  // A checkout without LFS still has the pointer's SHA-256 and full binary size.
  const bytes = size < 1024
    ? Number(readFileSync(file, "utf8").match(/^size (\d+)\r?$/m)?.[1])
    : size;
  if (!Number.isSafeInteger(bytes) || bytes <= 0) throw new Error(`Invalid release size for ${path}`);
  return { name, url: `${media}/${path}`, checksum, bytes };
}

export default defineConfig({
  base: "/sanson_pdf/",
  define: {
    __RELEASE__: JSON.stringify({
      version,
      repository,
      mac: download("macos", "mac-universal.dmg"),
      windows: download("windows", "win-x64-setup.exe"),
      portable: download("windows", "win-x64.zip"),
    }),
  },
  build: {
    outDir: "../docs",
    emptyOutDir: true,
  },
  plugins: [{
    name: "github-pages",
    closeBundle() {
      const docs = new URL("../docs/", import.meta.url);
      writeFileSync(new URL(".nojekyll", docs), "");
    },
  }],
});
