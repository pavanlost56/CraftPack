import {
  Dialog,
  DialogTitle,
  DialogDescription,
  DialogContent,
  DialogTrigger,
} from "@/components/ui/dialog";
import { useState, lazy, Suspense, useEffect } from "react";
import { Button } from "@/components/ui/button";
import { Tabs, TabsList, TabsTrigger, TabsContent } from "@/components/ui/tabs";
import {
  Accordion,
  AccordionItem,
  AccordionTrigger,
  AccordionContent,
} from "@/components/ui/accordion";
const CopyNotice = lazy(() => import("./CopyNotice"));
import { Skeleton } from "@/components/ui/skeleton";
import { Separator } from "@/components/ui/separator";
const Search = lazy(() => import("./Search"));
const RepoInfo = lazy(() => import("./RepoInfo"));
import {
  Check,
  Copy,
  Terminal,
  SearchIcon,
  ArrowUpRight,
  FolderPlus,
  SlidersHorizontal,
  KeyRound,
  FileWarning,
  Gauge,
  Laptop,
  Monitor,
  ArrowUp,
} from "lucide-react";

import { distribution, platform, version } from "../config/site";
import { systems, labels } from "@/config/distribution";
import { Brand } from "../components/Header";

import { Kbd } from "@/components/ui/kbd";
const platformIcons = [Monitor, Laptop, Terminal];
const guideIcons = [
  FolderPlus,
  Laptop,
  FolderPlus,
  SlidersHorizontal,
  SlidersHorizontal,
  KeyRound,
  Gauge,
  FolderPlus,
  FileWarning,
  Gauge,
  Monitor,
  Terminal,
];
const platforms = [
  [
    "Windows",
    "Use the MSVC Rust toolchain. Install Desktop development with C++ and a Windows SDK in Visual Studio Build Tools. Run in PowerShell.",
    "cargo build --locked\ncargo run --locked",
  ],
  [
    "macOS",
    "Run the app with Cargo. To build an unsigned, unnotarized app bundle in target/CraftPack.app, run the packaging script.",
    "cargo run --locked\nscripts/package-macos.sh release",
  ],
  [
    "Linux",
    "The project checks run on Ubuntu in continuous integration. Run from a graphical session with the native build tools for your distribution.",
    "cargo run --locked",
  ],
];
function Install() {
  const [notice, setNotice] = useState(0);
  const [os, setOs] = useState(() =>
    systems.indexOf(platform ?? distribution.assets[0]?.os ?? "Windows"),
  );
  const { release, packages, assets } = distribution;
  const hasDistribution = !!release || packages.length > 0;
  const [status, setStatus] = useState("");
  const [, text, command] = platforms[os];
  async function copy() {
    try {
      await navigator.clipboard.writeText(command);
      setStatus("Copied");
      setNotice((n) => n + 1);
    } catch {
      setStatus("Select the commands to copy manually.");
    }
  }
  return (
    <section className="install" id="install">
      {notice > 0 && (
        <Suspense fallback={null}>
          <CopyNotice count={notice} />
        </Suspense>
      )}
      <div className="wrap blockSpace split">
        <div>
          <div className="eyebrow">Installation · Source v{version}</div>
          <h2>{hasDistribution ? "Get CraftPack." : "Build CraftPack."}</h2>
          <p>
            {!hasDistribution &&
              "No verified downloads or packages are available yet. "}
            {assets.some((a) => a.os === "macOS" && a.arch === "arm64")
              ? "The Mac preview requires Apple Silicon and macOS 12 or later. Open the DMG and drag CraftPack to Applications. This preview is ad hoc signed and has not been notarized. Gatekeeper may block it."
              : "Choose your platform for installation instructions."}
          </p>
          {release && (
            <a className="inlineLink" href={release.notes}>
              Release notes · v{release.version}
              <ArrowUpRight />
            </a>
          )}
          {assets.length > 0 && (
            <p className="note">
              Downloads available for{" "}
              {[...new Set(assets.map((a) => a.os + " " + a.arch))].join(", ")}.
            </p>
          )}
        </div>
        <div>
          <Tabs
            value={String(os)}
            onValueChange={(value) => {
              setOs(Number(value));
              setStatus("");
            }}
          >
            <TabsList className="flex platforms" aria-label="Build platform">
              {platforms.map(([name], i) => {
                const Icon = platformIcons[i];
                return (
                  <TabsTrigger key={name} value={String(i)}>
                    <Icon />
                    {name}
                  </TabsTrigger>
                );
              })}
            </TabsList>
            <TabsContent value={String(os)}>
              {hasDistribution && (
                <Suspense fallback={<Skeleton className="h-20 w-full" />}>
                  <RepoInfo key={os} system={systems[os]} />
                </Suspense>
              )}
              <div key={os} className="buildInfo">
                {hasDistribution && (
                  <h3 className="sourceTitle">Build from source</h3>
                )}
                <p>{text} Use stable Rust with edition 2024 support in the folder containing Cargo.toml and Cargo.lock.</p>
                {distribution.links.Repository && (
                  <a className="inlineLink" href={distribution.links.Repository + "#build-and-test"}>
                    Build instructions on GitHub <ArrowUpRight />
                  </a>
                )}
                <div className="command">
                  <div className="flex items-center justify-between">
                    <span className="shell">
                      <i />
                      {os === 0 ? "PowerShell" : "Shell"}
                    </span>
                    <Button
                      variant="ghost"
                      aria-label={
                        status === "Copied"
                          ? "Copied commands"
                          : "Copy commands"
                      }
                      onClick={copy}
                    >
                      <span key={status} className="flex gap-2 items-center">
                        {status === "Copied" ? (
                          <>
                            <Check /> Copied
                          </>
                        ) : (
                          <>
                            <Copy /> Copy
                          </>
                        )}
                      </span>
                    </Button>
                  </div>
                  <pre>
                    <ShellCode text={command} />
                  </pre>
                </div>
              </div>
              <small
                className={status === "Copied" ? "sr-only" : ""}
                role="status"
              >
                {status}
              </small>
            </TabsContent>
          </Tabs>
        </div>
      </div>
    </section>
  );
}
function ShellCode({ text }: { text: string }) {
  return (
    <code>
      {text.split(/(\s+)/).map((word, i) => (
        <span
          key={i}
          className={
            word.startsWith("-")
              ? "option"
              : word === "cargo" || word.startsWith("scripts/")
                ? "binary"
                : ""
          }
        >
          {word}
        </span>
      ))}
    </code>
  );
}
function CopyCode({ text }: { text: string }) {
  const [feedback, setFeedback] = useState("Copy");
  return (
    <Button
      variant="ghost"
      aria-label={feedback}
      onClick={async () => {
        try {
          await navigator.clipboard.writeText(text);
          setFeedback("Copied");
        } catch {
          setFeedback("Select code manually");
        }
      }}
    >
      <Copy />
      <span role="status">{feedback}</span>
    </Button>
  );
}
const checks = `cargo fmt --check\ncargo clippy --locked --all-targets -- -D warnings\ncargo test --locked --all-targets`;
const docs = [
  [
    "Getting started",
    "Choose Open Archive or drop a ZIP, 7Z or TAR file on the window. Double-click a folder to enter it. Search matches entries across folders.",
  ],
  [
    "Installation from source",
    "Use a stable Rust toolchain supporting edition 2024. Choose your platform in Installation and run the commands from the folder containing Cargo.toml and Cargo.lock.",
  ],
  [
    "Create your first archive",
    "Choose New Archive or Compress. Drag in files, choose a format and set a new destination with a matching extension. Click Compress to open the finished archive and compare sizes.",
  ],
  [
    "Supported archive formats",
    "Open and create ZIP, 7Z, TAR and TAR wrapped with gzip, bzip2, XZ or Zstandard. Plain TAR groups files without compressing them.",
  ],
  [
    "Choose a format and compression level",
    "For ZIP, choose Store, Deflate, Bzip2 or Zstandard. Start with Deflate at Normal for sharing. For 7Z, use LZMA2. TAR can be uncompressed or wrapped with gzip, bzip2, XZ or Zstandard.",
  ],
  [
    "Open a password-protected file",
    "Right-click the entry in a ZIP or 7Z archive, choose Decrypt and enter the password to extract it. For new password-protected archives, select 7Z and enable AES-256.",
  ],
  [
    "Integrity testing",
    "Choose Test and then Start. CraftPack reads the files without extracting them and validates CRC32 checksums for ZIP. Archive OK shows the verified file count.",
  ],
  [
    "Extraction and destinations",
    "Choose Extract and set a destination. Select all entries or just the current selection. Extract into folder creates a subfolder named after the archive.",
  ],
  [
    "Troubleshoot skipped files",
    "Check for existing files at the destination. Enable Overwrite existing files only if you intend to replace them. Symbolic links and special files are skipped. Unsafe paths are rejected.",
  ],
  [
    "Understand extraction limits",
    "Default limits are 100,000 entries, 4 GiB per file and 16 GiB total. ZIP64 does not increase these limits. Standalone compressed streams must contain a TAR archive.",
  ],
  [
    "Contributing",
    "Run the project checks below before sharing changes. For issues, include the operating system, format and steps to reproduce the problem.",
  ],
  [
    "Run from the terminal",
    "From the directory containing Cargo.toml, run the application using the dependency versions recorded in Cargo.lock.",
  ],
];
const essentials = [0, 2, 5, 7, 11];
function Reader({
  topic,
  choose,
  find,
}: {
  topic: number;
  choose: (topic: number) => void;
  find: () => void;
}) {
  const [title, body] = docs[topic];
  const code = topic === 10 ? checks : topic === 11 ? "cargo run --locked" : "";
  const image = ["browse", "", "create", "", "create", "", "test", "extract"][
    topic
  ];
  return (
    <DialogContent className="reader">
      <DialogTitle className="sr-only">CraftPack documentation</DialogTitle>
      <DialogDescription className="sr-only">
        Choose a topic or search the guide.
      </DialogDescription>
      <div className="readerTop">
        <span>CraftPack / Docs</span>
        <Button variant="outline" onClick={find}>
          <SearchIcon />
          Search<Kbd>Ctrl K</Kbd>
        </Button>
      </div>
      <nav aria-label="Guide topics">
        {docs.map(([label], i) => (
          <Button
            key={label}
            variant="ghost"
            aria-current={i === topic ? "page" : undefined}
            onClick={() => choose(i)}
          >
            {label}
          </Button>
        ))}
      </nav>
      <select
        className="topicPicker"
        aria-label="Guide topic"
        value={topic}
        onChange={(e) => choose(+e.target.value)}
      >
        {docs.map(([label], i) => (
          <option key={label} value={i}>
            {label}
          </option>
        ))}
      </select>
      <article key={topic} tabIndex={0}>
        <div className="eyebrow">
          Guide / {String(topic + 1).padStart(2, "0")}
        </div>
        <h2>{title}</h2>
        <p>{body}</p>
        {image && (
          <img
            src={"/assets/app-" + image + ".png"}
            alt={image + " view in CraftPack for macOS"}
          />
        )}
        {topic === 1 &&
          platforms.map(([name, info, commands]) => (
            <div key={name}>
              <h3>{name}</h3>
              <p>{info}</p>
              <div className="command">
                <CopyCode text={commands} />
                <pre>
                  <ShellCode text={commands} />
                </pre>
              </div>
            </div>
          ))}
        {code && (
          <div className="command">
            <CopyCode text={code} />
            <pre>
              <ShellCode text={code} />
            </pre>
          </div>
        )}
        {topic === 3 && (
          <dl>
            {[
              ["ZIP", "Store, Deflate, Bzip2 or Zstandard"],
              ["7Z", "LZMA2 with optional AES-256"],
              ["TAR", "Plain or wrapped with gzip, bzip2, XZ or Zstandard"],
            ].map(([name, value]) => (
              <div key={name}>
                <dt>{name}</dt>
                <dd>{value}</dd>
              </div>
            ))}
          </dl>
        )}
        <div className="readerNav">
          <Button
            variant="outline"
            disabled={!topic}
            onClick={() => choose(topic - 1)}
          >
            Previous
          </Button>
          <Button
            disabled={topic === docs.length - 1}
            onClick={() => choose(topic + 1)}
          >
            Next topic
          </Button>
        </div>
      </article>
    </DialogContent>
  );
}
const topicHashes = docs.map(([title]) =>
  "#docs/" + title.toLowerCase().replace(/[^a-z0-9]+/g, "-"),
);
function QuickGuide() {
  const [topic, setTopic] = useState(() => topicHashes.indexOf(location.hash));
  const reader = topic >= 0;
  function openTopic(index: number) {
    history[reader ? "replaceState" : "pushState"](null, "", topicHashes[index]);
    setTopic(index);
  }
  function toggleReader(open: boolean) {
    if (open) return openTopic(0);
    history.replaceState(null, "", "#docs");
    setTopic(-1);
    document.getElementById("docs")?.scrollIntoView();
  }
  useEffect(() => {
    const sync = () => setTopic(topicHashes.indexOf(location.hash));
    window.addEventListener("hashchange", sync);
    return () => window.removeEventListener("hashchange", sync);
  }, []);
  const [article, setArticle] = useState("");
  const [search, setSearch] = useState(false);
  useEffect(() => {
    function key(e: KeyboardEvent) {
      if (
        (e.metaKey || e.ctrlKey) &&
        e.key.toLowerCase() === "k" &&
        (reader || !document.querySelector("[role=dialog]"))
      ) {
        e.preventDefault();
        setSearch(true);
      }
    }
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [reader]);
  function select(key: string) {
    if (reader || !essentials.includes(+key)) {
      openTopic(+key);
      setSearch(false);
      return;
    }
    setArticle(key);
    setSearch(false);
    requestAnimationFrame(() => {
      const item = document.querySelector<HTMLButtonElement>(
        '[data-topic="' + key + '"]',
      );
      item?.focus({ preventScroll: true });
      item?.scrollIntoView({ block: "center" });
    });
  }
  return (
    <section className="wrap blockSpace split" id="docs">
      <div>
        <div className="eyebrow">Documentation</div>
        <h2>Quick guide.</h2>
        <Button
          variant="outline"
          className="searchBtn"
          onClick={() => setSearch(true)}
        >
          <SearchIcon />
          Search documentation<Kbd>Ctrl K</Kbd>
        </Button>
        <Dialog open={reader} onOpenChange={toggleReader}>
          <DialogTrigger asChild>
            <Button variant="link" className="inlineLink px-0">
              Read full documentation <ArrowUpRight />
            </Button>
          </DialogTrigger>
          {reader && (
            <Reader
              topic={topic}
              choose={openTopic}
              find={() => setSearch(true)}
            />
          )}
        </Dialog>
        {distribution.links.Repository && (
          <>
            <a className="inlineLink" href={distribution.links.Repository + "#get-started"}>
              User guide on GitHub <ArrowUpRight />
            </a>
            <a className="inlineLink" href={distribution.links.Repository + "/blob/main/docs/compression.md"}>
              Compression settings <ArrowUpRight />
            </a>
          </>
        )}
        {search && (
          <Suspense fallback={<span role="status">Loading search…</span>}>
            <Search
              docs={docs}
              onSelect={select}
              close={() => setSearch(false)}
            />
          </Suspense>
        )}
      </div>
      <Accordion
        type="single"
        collapsible
        value={article}
        onValueChange={setArticle}
      >
        {essentials.map((i) => {
          const [title, body] = docs[i];
          const Icon = guideIcons[i];
          return (
            <AccordionItem key={title} value={String(i)}>
              <AccordionTrigger data-topic={i}>
                <Icon />
                {title}
              </AccordionTrigger>
              <AccordionContent>
                <p>{body}</p>
                {i === docs.length - 1 && (
                  <div className="command">
                    <CopyCode text="cargo run --locked" />
                    <pre>
                      <ShellCode text="cargo run --locked" />
                    </pre>
                  </div>
                )}
              </AccordionContent>
            </AccordionItem>
          );
        })}
      </Accordion>
    </section>
  );
}
export function Guide() {
  return (
    <>
      <Install />
      <QuickGuide />
      <Separator className="wrap" />
      <section className="wrap blockSpace split" id="source">
        <div>
          <div className="eyebrow">Open source</div>
          <h2>Built with Rust.</h2>
          <p>
            CraftPack pairs a Rust archive engine with an egui desktop
            interface.
          </p>

          <a className="inlineLink" href="/docs/LICENSE.txt">
            MIT license <ArrowUpRight />
          </a>
        </div>
        <div>
          <p>
            Run these checks from your local copy before sharing changes. For
            bug reports, include your OS, archive format and steps to reproduce
            the problem.
          </p>
          <div className="command">
            <div className="shell">
              <i />
              Project checks <CopyCode text={checks} />
            </div>
            <pre>
              <ShellCode text={checks} />
            </pre>
          </div>
          {Object.keys(distribution.links).length ? (
            <div className="releaseLinks">
              {labels.map(
                (label) =>
                  distribution.links[label] && (
                    <a
                      key={label}
                      href={distribution.links[label]}
                      className="inlineLink"
                    >
                      {label} <ArrowUpRight />
                    </a>
                  ),
              )}
            </div>
          ) : (
            <p className="note">
              Public contributions and issue reporting will be available once
              the repository is published.
            </p>
          )}
        </div>
      </section>
    </>
  );
}
export function Footer() {
  return (
    <footer className="wrap">
      <div className="footLinks">
        <div>
          <Brand />
          <p>Archives on your own terms.</p>
        </div>
        <div>
          <a href="#features">Features</a>
          <a href="#workflow">Workflow</a>
          <a href="#install">Installation</a>
          <a href="#docs">Documentation</a>
        </div>
        <div>
          <a href="#source">Open source</a>
          <a href="/docs/LICENSE.txt">MIT license</a>
          <a href="/docs/Geist.txt">Geist by Vercel</a>
        </div>
        <a className="icon glass" aria-label="Back to top" href="#home">
          <ArrowUp />
        </a>
      </div>
      <div className="wordmark" aria-hidden="true">
        CraftPack<b>.</b>
      </div>
    </footer>
  );
}
