import { useRef, useState } from "react";
import { animate } from "motion/mini";
import { useLayoutEffect } from "react";
import {
  Maximize2,
  FolderSearch,
  FilePlus2,
  ShieldCheck,
  FolderOutput,
  Folder,
  FileText,
  ArrowRight,
  Check,
} from "lucide-react";
import { Tabs, TabsList, TabsTrigger, TabsContent } from "@/components/ui/tabs";
import {
  Dialog,
  DialogContent,
  DialogTrigger,
  DialogDescription,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";

const steps = [
  [
    "browse",
    "Browse",
    "Browse files.",
    "Choose Open Archive, then double-click a folder or search across the archive.",
    FolderSearch,
  ],
  [
    "create",
    "Create",
    "Create an archive.",
    "Add files, choose ZIP and set a new .zip destination. Click Compress to open the finished archive.",
    FilePlus2,
  ],
  [
    "test",
    "Test",
    "Verify integrity.",
    "Choose Test → Start to read every file without extracting it. ZIP checks include CRC32 validation.",
    ShieldCheck,
  ],
  [
    "extract",
    "Extract",
    "Extract selected files.",
    "Select entries, choose Extract and set a destination. Existing files are skipped by default.",
    FolderOutput,
  ],
] as const;
const files = ["Cargo.toml", "README.md", "LICENSE"];
function Example({
  index,
  nested,
  toggle,
}: {
  index: number;
  nested: boolean;
  toggle: () => void;
}) {
  const [query, setQuery] = useState("");
  const [value, setValue] = useState(index === 1 ? 1 : 0);
  const [source, setSource] = useState(files[0]);
  const [dest, setDest] = useState("project");
  const [done, setDone] = useState(false);

  if (index === 0)
    return (
      <div className="example">
        <Button
          variant="ghost"
          className="exampleLink"
          onClick={() => {
            setQuery("");
            toggle();
          }}
        >
          <Folder />
          {nested ? "Back to archive" : "Open src folder"}
          <ArrowRight />
        </Button>
        <input
          placeholder="Search sample files"
          aria-label="Search sample files"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
        <small>
          {(nested ? ["extract.rs", "main.rs", "archive.rs"] : files)
            .filter((f) => f.toLowerCase().includes(query.toLowerCase()))
            .join(" · ") || "No matching file"}
        </small>
      </div>
    );
  if (index === 1)
    return (
      <div className="example">
        <select
          aria-label="Sample file"
          value={source}
          onChange={(e) => {
            setSource(e.target.value);
            setDone(false);
          }}
        >
          {files.map((f) => (
            <option key={f}>{f}</option>
          ))}
        </select>
        <div className="flex gap-2">
          {["Fast", "Normal", "Best"].map((item, i) => (
            <Button
              variant="outline"
              key={item}
              aria-pressed={value === i}
              onClick={() => {
                setValue(i);
                setDone(false);
              }}
            >
              {item}
            </Button>
          ))}
        </div>
        <div className="meter">
          <div style={{ width: [11, 67, 100][value] + "%" }} />
        </div>
        ZIP · Deflate · Level {[1, 6, 9][value]}
        <Button variant="outline" onClick={() => setDone(!done)}>
          {done ? "Reset preview" : "Create sample ZIP"}
        </Button>
        {done && <small role="status">{source} → project.zip</small>}
      </div>
    );
  if (index === 2)
    return (
      <div className="example">
        <Button variant="outline" onClick={() => setDone(!done)}>
          {done ? "Reset preview" : "Preview test"} <ShieldCheck size={16} />
        </Button>
        {done && <small role="status">Sample result · Archive OK</small>}
        {files.map((f, i) => (
          <div className="entry" key={f}>
            <FileText />
            {f}
            <span
              style={{
                opacity: done ? 1 : 0,
                transitionDelay: done ? i * 0.35 + "s" : "0s",
              }}
            >
              <Check /> CRC32
            </span>
          </div>
        ))}
      </div>
    );
  return (
    <div className="example">
      {files.map((f, i) => (
        <Button
          variant="outline"
          key={f}
          className="fileChoice"
          disabled={done}
          aria-pressed={value === i}
          onClick={() => setValue(i)}
          style={{
            transform: done && value === i ? "translateX(12px)" : "none",
            opacity: done && value !== i ? 0.35 : 1,
          }}
        >
          <FileText />
          {f}
          {value === i && <Check />}
        </Button>
      ))}
      <Button
        variant="ghost"
        className="exampleLink"
        onClick={() => setDone(!done)}
      >
        <FolderOutput />
        {done ? "Reset preview" : "Extract selected"}
      </Button>
      <select
        aria-label="Sample destination"
        disabled={done}
        value={dest}
        onChange={(e) => setDest(e.target.value)}
      >
        <option>project</option>
        <option>Documents</option>
      </select>
      {done && (
        <div role="status">
          {dest}/{files[value]}
        </div>
      )}
    </div>
  );
}
// Bounds in the original macOS screenshots, before zoom.
const controls = [
  [77.3, 17.6, 22.3, 5.2],
  [7.1, 16.7, 18.7, 5.2],
  [1.7, 33.6, 5.9, 5.3],
  [1.7, 42.3, 7.3, 5.5],
];
export function Showcase() {
  const [zoom, setZoom] = useState(false);
  const [selected, setSelected] = useState(0);
  const [nested, setNested] = useState(false);

  const section = useRef<HTMLElement>(null);
  const [file, label, title, body] = steps[selected];
  const [x, y, width, height] = controls[selected];
  const src =
    "/assets/app-" + (selected === 0 && nested ? "nested" : file) + ".png";
  useLayoutEffect(() => {
    const el = section.current!;
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const words = Array.from(
      el.querySelectorAll<HTMLElement>(".featureCopy h2 span"),
    );
    const animations = words.map((word, i) =>
      animate(
        word,
        { opacity: [0, 1], transform: ["translateY(10px)", "translateY(0px)"] },
        { duration: 0.22, delay: i * 0.045 },
      ),
    );
    animations.push(
      animate(
        el.querySelector<HTMLElement>(".capture")!,
        { opacity: [0.38, 1] },
        { duration: 0.28 },
      ),
    );
    return () => animations.forEach((animation) => animation.cancel());
  }, [src]);

  return (
    <section id="features" ref={section} className="wrap">
      <Tabs
        className="featureStage"
        value={String(selected)}
        onValueChange={(v) => setSelected(+v)}
      >
        <div className="featureHead">
          <div className="eyebrow">Inside CraftPack</div>
          <TabsList className="switches" aria-label="Archive features">
            {steps.map(([, name, , , Icon], i) => (
              <div className="step" key={name}>
                <TabsTrigger value={String(i)}>
                  <Icon />
                  {name}
                </TabsTrigger>
              </div>
            ))}
          </TabsList>
        </div>
        <TabsContent value={String(selected)} className="showcase">
          <div className="featureCopy" key={file}>
            <code>0{selected + 1} / 04</code>
            <h2>
              {title.split(" ").map((word, i) => (
                <span key={word} className="inline-block">
                  {word}
                  {i < title.split(" ").length - 1 ? "\u00a0" : ""}
                </span>
              ))}
            </h2>
            <p>{body}</p>
            <div className="sampleLabel">Try an example</div>
            <Example
              index={selected}
              nested={nested}
              toggle={() => setNested(!nested)}
            />
          </div>
          <div className={"frame " + file}>
            <Dialog onOpenChange={() => setZoom(false)}>
              <DialogTrigger asChild>
                <button aria-label={"Enlarge " + label + " screenshot"}>
                  <div className="capture" key={src}>
                    <div
                      className="crop"
                      style={{
                        transform:
                          "scale(" + [1, 1.42, 1.68, 1.48][selected] + ")",
                      }}
                    >
                      <img
                        loading="lazy"
                        decoding="async"
                        src={src}
                        width="1960"
                        height="1344"
                        alt={label + " in CraftPack for macOS"}
                      />
                      {!(selected === 0 && nested) && (
                        <i
                          className="target"
                          aria-hidden="true"
                          style={{
                            left: x + "%",
                            top: y + "%",
                            width: width + "%",
                            height: height + "%",
                          }}
                        />
                      )}
                    </div>
                  </div>
                  <span className="icon glass">
                    <Maximize2 />
                  </span>
                </button>
              </DialogTrigger>
              <DialogContent
                className="previewPanel"
                onCloseAutoFocus={(event) => {
                  event.preventDefault();
                  if (
                    document.activeElement === document.body ||
                    document.activeElement?.closest(".previewPanel")
                  ) {
                    section.current
                      ?.querySelector<HTMLButtonElement>(".frame button")
                      ?.focus({ preventScroll: true });
                  }
                }}
              >
                <DialogTitle className="sr-only">
                  {label} screenshot
                </DialogTitle>
                <DialogDescription className="sr-only">
                  CraftPack on macOS
                </DialogDescription>
                <div className="zoomViewport">
                  <button
                    className={zoom ? "magnified" : ""}
                    aria-pressed={zoom}
                    aria-label={"Zoom " + label + " screenshot"}
                    onClick={() => setZoom(!zoom)}
                  >
                    <img src={src} alt={label + " in CraftPack"} />
                  </button>
                </div>
              </DialogContent>
            </Dialog>
          </div>
        </TabsContent>
      </Tabs>
    </section>
  );
}
