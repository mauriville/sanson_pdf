import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import icon from "../assets/app-icon/sanson.svg";
import windows from "../screenshots/windows/viewer.png";
import mac from "../screenshots/macos/viewer.png";
import form from "../screenshots/macos/form.png";
import "./style.css";

type DownloadFile = { name: string; url: string; checksum: string; bytes: number };
declare const __RELEASE__: {
  repository: string; version: string; mac: DownloadFile; windows: DownloadFile; portable: DownloadFile;
};
const release = __RELEASE__;
const repo = release.repository;
const releaseFiles = `${repo}/tree/main/releases`;
const sections = { home: "Home", features: "Features", download: "Download", cli: "CLI" };
type Route = keyof typeof sections;
type Theme = "system" | "light" | "dark";

function route(): Route {
  const name = location.hash.slice(2);
  return Object.hasOwn(sections, name) ? name as Route : "home";
}

function startingTheme(): Theme {
  const theme = document.documentElement.dataset.theme;
  return theme === "light" || theme === "dark" ? theme : "system";
}

function ThemeButton() {
  const [theme, setTheme] = useState(startingTheme);
  function changeTheme(next: Theme) {
    setTheme(next);
    document.documentElement.dataset.theme = next;
    try { localStorage.setItem("sanson-theme", next); } catch {}
  }
  return <label className="theme"><span>Theme</span>
    <select value={theme} onChange={event => changeTheme(event.target.value as Theme)}>
      <option value="system">System</option><option value="light">Light</option><option value="dark">Dark</option>
    </select>
  </label>;
}

function Screenshot({ src, caption, eager = false }: { src: string; caption: string; eager?: boolean }) {
  return <figure><img src={src} alt={caption} loading={eager ? "eager" : "lazy"} /><figcaption>{caption}</figcaption></figure>;
}

function platform() {
  if (/^Mac/i.test(navigator.platform) && navigator.maxTouchPoints < 2) return "mac";
  if (/^Win/i.test(navigator.platform)) return "windows";
}

function size(file: DownloadFile) {
  return `${(file.bytes / 2 ** 20).toFixed(1)} MiB`;
}

const features = [
  { icon: "▤", title: "Read & organize", description: "Browse thumbnails, reorder pages, and merge, split, or rotate PDFs." },
  { icon: "✎", title: "Fill & sign", description: "Complete interactive forms and place reusable visual signatures." },
  { icon: "◇", title: "Prepare & protect", description: "Preview crops and watermarks, add page numbers, or password-protect a copy." },
  { icon: "⇄", title: "Convert & export", description: "Make PDFs from images, export pages, or extract text." },
  { icon: "›_", title: "Command line", description: "Run repeatable PDF tasks from your terminal." },
];

function Home() {
  const os = platform();
  const file = os && release[os];
  return <>
    <section className="hero">
      <div>
        <p className="eyebrow">The offline PDF desk</p>
        <h1>Your PDFs.<br />Your desk.</h1>
        <p className="lede">Read, edit, and sign PDFs right on your computer. A free, open-source desktop app for Mac and Windows.</p>
        <div className="actions">
          <a className="action" href={file ? file.url : "#/download"}>{os === "windows" ? "Download for Windows" : os === "mac" ? "Download for Mac" : "Choose a download"} ↓</a>
          {file && <a href="#/download">Other downloads</a>}
        </div>
        <p className="metadata">Version {release.version}{file && ` · ${size(file)}`}</p>
      </div>
      <div className={`preview-stack${os === "mac" ? " mac-first" : ""}`} aria-label="Sanson PDF on Windows and macOS">
        <Screenshot src={windows} caption="Windows viewer with a multipage PDF and thumbnail sidebar" eager />
        <Screenshot src={mac} caption="macOS viewer with page thumbnails and a draft watermark" eager />
      </div>
    </section>
    <ul className="highlights"><li>Free & open source</li><li>Works offline</li><li>No account</li><li>Mac & Windows</li></ul>
    <section className="overview">
      <p className="eyebrow">Everyday PDF tools</p>
      <h2>From first read to final copy.</h2>
      <ul className="feature-grid">{features.map(feature => <li key={feature.title}>
        <span className="feature-icon" aria-hidden="true">{feature.icon}</span>
        <h3>{feature.title}</h3><p>{feature.description}</p>
      </li>)}</ul>
      <a href="#/features">Explore the features →</a>
    </section>
  </>;
}

function Features() {
  return <>
    <p className="eyebrow">Features</p>
    <h1>Make the PDF yours.</h1>
    <div className="feature"><div><h2>Read and organize</h2><p>Browse thumbnails, zoom in, and rotate, reorder, extract, merge, or split pages.</p></div>
      <Screenshot src={windows} caption="Sanson PDF on Windows with the thumbnail sidebar and floating zoom controls" /></div>
    <div className="feature"><div><h2>Fill and sign</h2><p>Fill interactive forms and place reusable visual signatures drawn in the app or imported from an image. Signatures are image stamps, not certificate-based signatures.</p></div>
      <Screenshot src={form} caption="Interactive PDF form fields on macOS" /></div>
    <div className="feature"><div><h2>Prepare and protect</h2><p>Preview crop, watermark, and page number changes. Convert images into PDFs, export pages, or password-protect a copy.</p></div></div>
  </>;
}

function Code({ children }: { children: string }) {
  const [message, setMessage] = useState("");
  async function copy() {
    try {
      await navigator.clipboard.writeText(children);
      setMessage("Copied");
    } catch { setMessage("Select the command to copy it."); }
  }
  return <div className="command">
    <pre><code>{children}</code></pre>
    <button onClick={copy} aria-label="Copy command">Copy</button>
    <small role="status">{message}</small>
  </div>;
}

function DownloadLink({ file, label, primary = true }: { file: DownloadFile; label: string; primary?: boolean }) {
  return <div className="download-link">
    <a className={primary ? "action" : undefined} href={file.url}>{label}{primary && " ↓"}</a>
    <span className="metadata">{size(file)}</span>
  </div>;
}

function Download() {
  const preferred = platform();
  return <>
    <p className="eyebrow">Version {release.version}</p>
    <h1>Get Sanson PDF.</h1>
    <p className="lede">Choose your platform and start working with PDFs offline.</p>
    <div className="download-grid">
      <section className={`download-card${preferred === "mac" ? " preferred" : ""}`}>
        <p className="eyebrow">{preferred === "mac" ? "For this device" : "Desktop app"}</p>
        <h2>macOS</h2><p>macOS 14 or later · Apple Silicon and Intel</p>
        <DownloadLink file={release.mac} label="Download DMG" />
        <ol><li>Open the DMG and drag Sanson PDF to Applications.</li><li>Open Sanson PDF from Applications. If macOS blocks the first launch, see the FAQ below.</li></ol>
      </section>
      <section className={`download-card${preferred === "windows" ? " preferred" : ""}`}>
        <p className="eyebrow">{preferred === "windows" ? "For this device" : "Desktop app"}</p>
        <h2>Windows</h2><p>Windows 10 (2004) or later · x64 · No admin rights</p>
        <DownloadLink file={release.windows} label="Download installer" />
        <ol><li>Run Setup, then open Sanson PDF from Start.</li><li>To make it your default PDF app, select the option at the end of Setup or use <strong>File → Settings → Make Default…</strong>.</li></ol>
        <DownloadLink file={release.portable} label="Download portable ZIP" primary={false} />
        <p className="metadata">Extract the entire ZIP and run <code>sanson-pdf.exe</code>.</p>
      </section>
    </div>
    <details><summary>Verify a download (SHA-256)</summary>
      <p>Run the command for your file and compare the result with the checksum below.</p>
      {([["mac", release.mac], ["windows", release.windows], ["portable", release.portable]] as const).map(([key, file]) =>
        <div key={file.name} className="checksum">
          <h3>{file.name}</h3>
          <Code>{key === "mac" ? `shasum -a 256 ${file.name}` : `Get-FileHash .\\${file.name}`}</Code>
          <Code>{file.checksum}</Code>
        </div>)}
    </details>
    <section className="faq">
      <p className="eyebrow">Good to know</p><h2>Frequently asked questions</h2>
      <details><summary>Why does Windows show a SmartScreen warning?</summary><p>Setup is unsigned, so Windows may warn when you first run it. You can verify the download against the SHA-256 checksum above.</p></details>
      <details><summary>What if macOS blocks the first launch?</summary><p>The app is ad-hoc signed and isn't notarized. After attempting to open it, go to <strong>System Settings → Privacy &amp; Security</strong> and choose <strong>Open Anyway</strong> for Sanson PDF.</p></details>
      <details><summary>Are signatures certificate-based?</summary><p>No. Sanson PDF places a visual stamp from a drawn or imported signature. It does not create a certificate-based digital signature.</p></details>
      <details><summary>Where are my settings, and how do I uninstall?</summary><p>Settings and saved signatures are stored in your user profile. To uninstall on Windows, choose Sanson PDF in <strong>Settings → Apps</strong>; your settings and signatures stay in place. On macOS, move Sanson PDF from Applications to the Trash.</p></details>
    </section>
    <p><a href={releaseFiles}>Browse release files on GitHub →</a></p>
  </>;
}

function Cli() {
  return <>
    <h1>PDF tools in your terminal.</h1>
    <p className="lede">Run batch operations from a clone of the repository with Rust and PDFium set up.</p>
    <h2>Extract text as Markdown</h2>
    <Code>cargo run -p sanson-cli -- text input.pdf extracted.md --format markdown</Code>
    <h2>Number pages</h2>
    <Code>cargo run -p sanson-cli -- page-numbers input.pdf numbered.pdf --position bottom-right</Code>
    <p><a href={`${repo}#build-from-source`}>Build instructions on GitHub</a></p>
  </>;
}

function App() {
  const [page, setPage] = useState(route);
  useEffect(() => {
    function navigate() {
      setPage(route());
      window.scrollTo(0, 0);
      document.querySelector("main")?.focus({ preventScroll: true });
    }
    window.addEventListener("hashchange", navigate);
    return () => window.removeEventListener("hashchange", navigate);
  }, []);
  useEffect(() => { document.title = `${sections[page]} | Sanson PDF`; }, [page]);
  const content = { home: Home, features: Features, download: Download, cli: Cli };
  const Page = content[page];
  return <>
    <header className="wrap">
      <a className="brand" href="#/"><img src={icon} alt="" />Sanson PDF</a>
      <nav aria-label="Main navigation">
        {(Object.keys(sections) as Route[]).filter(key => key !== "home").map(key =>
          <a key={key} href={`#/${key}`} aria-current={page === key ? "page" : undefined}>{sections[key]}</a>)}
      </nav>
      <ThemeButton />
    </header>
    <main className="wrap" tabIndex={-1}><Page /></main>
    <footer className="wrap"><span>Sanson PDF · MIT license</span><a href={repo}>Source on GitHub</a></footer>
  </>;
}

createRoot(document.getElementById("root")!).render(<App />);
