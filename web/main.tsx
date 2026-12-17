import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import icon from "../assets/app-icon/sanson.svg";
import windows from "../screenshots/windows-m0.png";
import mac from "../screenshots/macos/viewer.png";
import form from "../screenshots/macos/form.png";
import "./style.css";

const repo = "https://github.com/mauriville/sanson_pdf";
const releases = `${repo}/releases/latest`;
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
  function changeTheme() {
    const next = theme === "system" ? "light" : theme === "light" ? "dark" : "system";
    setTheme(next);
    document.documentElement.dataset.theme = next;
    try { localStorage.setItem("sanson-theme", next); } catch {}
  }
  return <button onClick={changeTheme} aria-label={`Theme: ${theme}. Click to switch theme.`}>Theme: {theme}</button>;
}

function Screenshot({ src, caption }: { src: string; caption: string }) {
  return <figure><img src={src} alt={caption} /><figcaption>{caption}</figcaption></figure>;
}

function Home() {
  return <div className="hero">
    <div>
      <h1>Your PDFs.<br />Your desk.</h1>
      <p className="lede">Read, edit, and sign PDFs on your computer. Sanson PDF is a free, open-source desktop app for Mac and Windows.</p>
      <a className="action" href="#/download">Download Sanson PDF</a>
      <p><a href={`${repo}/tree/main/releases`}>Browse the release folder</a></p>
    </div>
    <Screenshot src={mac} caption="Sanson PDF on macOS with page thumbnails and a draft watermark" />
  </div>;
}

function Features() {
  return <>
    <h1>Make the PDF yours.</h1>
    <div className="feature"><div><h2>Read and organize</h2><p>Browse thumbnails, zoom in, and rotate, reorder, extract, merge, or split pages.</p></div>
      <Screenshot src={windows} caption="Sanson PDF on Windows with a PDF open and floating zoom controls" /></div>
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

function Download() {
  const preferred = /^Mac/i.test(navigator.platform) && navigator.maxTouchPoints < 2 ? "mac"
    : /^Win/i.test(navigator.platform) ? "windows" : "";
  return <>
    <h1>Download Sanson PDF.</h1>
    <p><a href={`${repo}/tree/main/releases`}>Release folder</a> · <a href={releases}>Latest release and checksums</a></p>
    <div className="download-grid">
      <section className={preferred === "mac" ? "preferred" : undefined}>
        <h2>macOS</h2><p>macOS 14 or later · Apple Silicon and Intel</p>
        <a className="action" href={`${releases}/download/Sanson-PDF-mac-universal.dmg`}>Download DMG</a>
        <ol><li>Open the DMG and drag Sanson PDF to Applications.</li><li>Open Sanson PDF from Applications. If macOS blocks it, dismiss the alert.</li><li>Choose <strong>System Settings → Privacy &amp; Security → Open Anyway</strong> if the first launch was blocked.</li></ol>
      </section>
      <section className={preferred === "windows" ? "preferred" : undefined}>
        <h2>Windows</h2><p>Windows x64 · No admin rights required</p>
        <a className="action" href={`${releases}/download/Sanson-PDF-win-x64-setup.exe`}>Download installer</a>
        <ol><li>Run Setup. Windows may show a SmartScreen prompt because the installer is unsigned.</li><li>Open Sanson PDF from Start. Setup also includes <code>sanson-cli</code>.</li></ol>
        <p>To make Sanson PDF the default for <code>.pdf</code>, select the option at the end of Setup or choose <strong>File → Settings → Make Default…</strong> in the installed app, then confirm in Windows Settings.</p>
        <p><a href={`${releases}/download/Sanson-PDF-win-x64.zip`}>Portable ZIP</a> · Extract the entire ZIP and run <code>sanson-pdf.exe</code>.</p>
      </section>
    </div>
    <details><summary>Verify your download</summary>
      <p>Compare the resulting SHA-256 with the checksum on the <a href={releases}>latest release</a>.</p>
      <Code>shasum -a 256 Sanson-PDF-mac-universal.dmg</Code>
      <Code>{String.raw`Get-FileHash .\Sanson-PDF-win-x64-setup.exe`}</Code>
      <Code>{String.raw`Get-FileHash .\Sanson-PDF-win-x64.zip`}</Code>
    </details>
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
