import { Parcel } from "@/components/Parcel";
import { archiveMotion } from "@/components/archiveMotion";
import {
  useImperativeHandle,
  memo,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import gsap from "gsap";
import {
  Archive,
  FolderOutput,
  ShieldCheck,
  RotateCcw,
  Play,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import {
  Select,
  SelectTrigger,
  SelectContent,
  SelectItem,
  SelectValue,
} from "@/components/ui/select";
import { Progress } from "@/components/ui/progress";
import {
  Tooltip,
  TooltipTrigger,
  TooltipContent,
} from "@/components/ui/tooltip";

const formats = { ZIP: "Deflate", "7Z": "LZMA2", TAR: "Uncompressed" };
type Format = keyof typeof formats;
const items = ["Brief.pdf", "Cover.png", "Notes.txt", "Assets"];
const ends = [0, 3, 4.8, 8.5];
const icons = [Archive, ShieldCheck, FolderOutput];
const Scene = memo(function Scene({ vertical }: { vertical: boolean }) {
  const [sx, sy, cx, cy, dx, dy] = vertical
    ? [263, 113, 261, 338, 261, 563]
    : [165, 172, 540, 172, 915, 172];
  const size = vertical ? 0.405 : 0.63;
  return (
    <svg
      className="scene"
      viewBox={vertical ? "0 0 430 685" : "0 0 1080 345"}
      aria-hidden="true"
    >
      <defs>
        <linearGradient id="steel" x2="0.25" y2="1">
          <stop stopColor="#686868" />
          <stop offset=".48" stopColor="#313131" />
          <stop offset="1" stopColor="#141414" />
        </linearGradient>
        <linearGradient id="paper" x2=".6" y2="1">
          <stop stopColor="white" />
          <stop offset="1" stopColor="#aaa" />
        </linearGradient>
      </defs>

      <g stroke="currentColor" opacity=".4" strokeWidth="1.5" fill="none">
        <path
          d={
            vertical
              ? "M148 112H99V562H148M99 338H144M93 221L99 227L105 221M93 453L99 459L105 453"
              : "M305 172H389M380 164L389 172L380 180M694 172H773M764 164L773 172L764 180"
          }
        />
      </g>
      <g
        className="demoCube"
        transform={`translate(${cx - size * 320} ${cy - size * 290}) scale(${size})`}
      >
        <Parcel compact />
        <g className="scan" opacity="0">
          <path d="M119 120H521" stroke="white" strokeWidth="5" />
          <path
            d="M119 106H521"
            stroke="#effaff"
            opacity=".33"
            strokeWidth="24"
          />
        </g>
        <g className="verified" opacity="0">
          <circle
            cx="477"
            cy="390"
            r="49"
            fill="white"
            stroke="black"
            strokeWidth="4"
          />
          <path
            d="M451 388L470 408L502 372"
            fill="none"
            stroke="#111"
            strokeWidth="9"
          />
        </g>
      </g>
      <g transform={`translate(${dx} ${dy})`}>
        <path
          d="M-117 85V-73Q-117 -88 -100 -88H-46L-23 -63H101Q117 -63 117 -46V85Z"
          fill="url(#steel)"
          stroke="#999"
          strokeWidth="2"
        />
      </g>
      {[0, 1, 2, 3].map((i) => (
        <g
          key={i}
          transform={`translate(${sx + (i % 2) * 113 - 56} ${sy + Math.floor(i / 2) * 109 - 54}) rotate(${i % 2 ? 6 : -6}) scale(${vertical ? 0.46 : 0.55})`}
          opacity=".18"
        >
          <use href={"#sample-art-" + i} />
        </g>
      ))}
      {items.map((name, i) => (
        <g
          key={name}
          className="sample"
          transform={`translate(${sx + (i % 2) * 113 - 56} ${sy + Math.floor(i / 2) * 109 - 54}) rotate(${i % 2 ? 6 : -6}) scale(${vertical ? 0.46 : 0.55})`}
        >
          <g id={"sample-art-" + i} transform="translate(-78 -96)">
            <path
              d={
                i === 3
                  ? "M0 176V46Q0 30 16 30H65L85 49H142Q156 49 156 64V176Q156 192 140 192H16Q0 192 0 176Z"
                  : "M0 16Q0 0 16 0H113L156 43V176Q156 192 140 192H16Q0 192 0 176Z"
              }
              fill="url(#paper)"
              stroke="#777"
              strokeWidth="2"
            />
            {i !== 3 && <path d="M113 0V30Q113 43 126 43H156" fill="#999" />}
            {i === 1 ? (
              <>
                <circle cx="52" cy="72" r="14" fill="#777" />
                <path d="M18 132L61 90L78 108L109 78L141 132Z" fill="#444" />
              </>
            ) : i === 3 ? (
              <path
                d="M0 176L-7 78H163L156 176Q156 192 140 192H16Q0 192 0 176Z"
                fill="#aaa"
                stroke="#888"
              />
            ) : (
              <path
                d={
                  i === 0
                    ? "M23 52H77M23 79H133M23 95H122M23 111H94"
                    : "M24 60H129M24 78H107M24 96H128M24 114H105"
                }
                stroke="#555"
                strokeWidth="7"
              />
            )}
            <text
              x="78"
              y="165"
              textAnchor="middle"
              style={{ font: "21px Mono" }}
              fill="#151515"
            >
              {name}
            </text>
          </g>
        </g>
      ))}

      <g transform={`translate(${dx} ${dy})`}>
        <g className="folderFace">
          <path
            d="M-117 78L-130 -28Q-131 -43 -115 -43H115Q131 -43 130 -28L117 78Q115 94 97 94H-97Q-115 94 -117 78Z"
            fill="url(#steel)"
            stroke="#bbb"
            strokeWidth="2"
          />
          <text
            y="40"
            textAnchor="middle"
            fill="white"
            style={{ font: "22px Mono" }}
          >
            project/
          </text>
        </g>
      </g>
    </svg>
  );
});

function makeScene(root: HTMLElement, tar: boolean, vertical: boolean) {
  const q = gsap.utils.selector(root);
  const t = gsap.timeline({ paused: true, defaults: { ease: "power2.inOut" } });
  const cube = archiveMotion(root);
  const [cx, cy, dx, dy] = vertical
    ? [261, 338, 261, 563]
    : [540, 172, 915, 172];
  const papers = q(".sample");
  cube.progress(1);
  t.to(cube, { progress: 0, duration: 1.37, ease: "power1.inOut" }, 1.63)
    .to(q(".scan"), { opacity: 1, duration: 0.15 }, 3.05)
    .to(q(".scan"), { y: 312, duration: 1.25, ease: "none" }, 3.12)
    .to(q(".scan"), { opacity: 0, duration: 0.12 }, 4.37)
    .to(q(".verified"), { opacity: 1, duration: 0.26 }, 4.49)
    .to(q(".verified"), { opacity: 0, duration: 0.18 }, 4.8)
    .to(cube, { progress: 1, duration: 1.25 }, 4.8)
    .to(
      q(".folderFace"),
      { scaleY: 0.52, transformOrigin: "50% 100%", duration: 0.55 },
      6.53,
    )
    .to(q(".folderFace"), { scaleY: 1, duration: 0.48 }, 8.02);
  papers.forEach((paper, i) => {
    const time = i * 0.16;
    t.to(
      paper,
      {
        x: cx + i * 8 - 12,
        y: cy - 48 + i * 5,
        rotation: 0,
        scale: tar ? 0.5 : 0.43,
        duration: 0.84,
      },
      time,
    )
      .to(
        paper,
        { y: cy + 5, scale: tar ? 0.39 : 0.27, duration: 0.54 },
        time + 0.84,
      )
      .to(paper, { opacity: 0, duration: 0.22 }, time + 1.2);
    const leave = 5.69 + i * 0.16;
    t.to(
      paper,
      {
        opacity: 1,
        scale: 0.5,
        x: cx + (i - 1.5) * 27,
        y: cy - (vertical ? 76 : 94),
        rotation: i * 7 - 12,
        duration: 0.59,
        ease: "power2.out",
      },
      leave,
    )
      .to(
        paper,
        {
          x: vertical ? 355 : dx - 110,
          y: vertical ? cy + 58 : cy - 109,
          rotation: 12,
          duration: 0.68,
        },
        leave + 0.59,
      )
      .to(
        paper,
        {
          x: dx - 64 + i * 43,
          y: dy - (vertical ? 28 : 44) + (i % 2) * 10,
          rotation: -15 + i * 10,
          scale: vertical ? 0.45 : 0.52,
          duration: 0.67,
        },
        leave + 1.27,
      );
  });
  return t;
}
function Meter({
  ref,
  status,
}: {
  ref: React.Ref<{ set: (p: number) => void }>;
  status: string;
}) {
  const [percent, set] = useState(0);
  useImperativeHandle(ref, () => ({ set }), []);
  return (
    <>
      <Progress value={percent} aria-label="Demonstration progress" />
      <div role="status">
        {status}
        <span aria-hidden="true"> · {percent}%</span>
      </div>
    </>
  );
}
export function Workflow() {
  const [vertical, setVertical] = useState(
    () => matchMedia("(max-width:700px)").matches,
  );
  useLayoutEffect(() => {
    const mq = matchMedia("(max-width:700px)");
    function change() {
      setVertical(mq.matches);
      setStage(0);
      setBusy(false);
      setPercent(0);
    }
    mq.addEventListener("change", change);
    return () => mq.removeEventListener("change", change);
  }, []);
  const [format, setFormat] = useState<Format>("ZIP");
  const [stage, setStage] = useState(0);
  const [busy, setBusy] = useState(false);
  const progressRef = useRef<{ set: (p: number) => void }>(null);
  function setPercent(value: number) {
    progressRef.current?.set(value);
  }
  const root = useRef<HTMLDivElement>(null);
  const timeline = useRef<gsap.core.Timeline | null>(null);
  const player = useRef<gsap.core.Tween | null>(null);
  const tar = format === "TAR";
  useLayoutEffect(() => {
    const node = root.current!;
    let scene!: gsap.core.Timeline;
    const ctx = gsap.context(() => {
      scene = makeScene(node, tar, vertical);
    }, node);
    timeline.current = scene;
    scene.time(0.001).time(0);
    let visible = true;
    function pause() {
      player.current?.paused(!visible || document.hidden);
    }
    const observer = new IntersectionObserver(([entry]) => {
      visible = entry.isIntersecting;
      pause();
    });
    observer.observe(node);
    document.addEventListener("visibilitychange", pause);
    return () => {
      observer.disconnect();
      document.removeEventListener("visibilitychange", pause);
      player.current?.kill();
      ctx.revert();
    };
  }, [tar, format, vertical]);
  function run(goal: number, replay = false) {
    const scene = timeline.current!;
    player.current?.kill();
    const from = replay || goal <= stage ? 0 : ends[stage];
    const to = ends[goal];
    scene.time(from);
    setPercent(0);
    setStage(goal ? ends.indexOf(from) + 1 : 0);
    if (!goal || matchMedia("(prefers-reduced-motion: reduce)").matches) {
      scene.time(to);
      setStage(goal);
      setBusy(false);
      setPercent(goal ? 100 : 0);
      return;
    }
    root.current!.scrollIntoView({ block: "nearest" });
    setBusy(true);
    let active = 0,
      last = -1;
    player.current = gsap.to(scene, {
      time: to,
      duration: to - from,
      ease: "none",
      onUpdate() {
        const progress =
          Math.floor(((scene.time() - from) / (to - from)) * 50) * 2;
        if (progress !== last) {
          last = progress;
          setPercent(progress);
          const next = scene.time() < 3 ? 1 : scene.time() < 4.8 ? 2 : 3;
          if (next !== active) {
            setStage(next);
            active = next;
          }
        }
      },
      onComplete() {
        setStage(goal);
        setPercent(100);
        setBusy(false);
      },
    });
  }
  const actions = [tar ? "Pack" : "Compress", "Test", "Extract"];
  const created = stage > 1 || (stage === 1 && !busy);
  const restored = stage === 3 && !busy;
  const status = busy
    ? ["", tar ? "Packing" : "Compressing", "Scanning", "Extracting"][stage]
    : ["Ready", "Archive created", "Demo check passed", "Files restored"][
        stage
      ];
  return (
    <section id="workflow">
      <div className="wrap blockSpace">
        <div className="eyebrow">Interactive demonstration</div>
        <div className="flowHead">
          <h2>Pack, test, extract.</h2>
          <Select
            value={format}
            onValueChange={(f) => {
              run(0);
              setFormat(f as Format);
            }}
          >
            <SelectTrigger
              className="formatBtn"
              aria-label={format + " · " + formats[format] + " archive format"}
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {Object.entries(formats).map(([ext, method]) => (
                <SelectItem key={ext} value={ext}>
                  {ext} · {method}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
        <div className="canvas" ref={root}>
          <div className="diagram">
            <div className="zoneNames">
              <span>Original files</span>
              <span>
                {created
                  ? "project." + format.toLowerCase()
                  : format + " archive"}
              </span>
              <span>{restored ? "Restored files" : "Destination"}</span>
            </div>
            <Scene key={String(vertical) + format} vertical={vertical} />
          </div>

          <div className="controls">
            <Meter ref={progressRef} status={status} />
            <ToggleGroup
              type="single"
              value={String(stage)}
              onValueChange={(v) => run(Number(v) || stage)}
              aria-label="Archive operations"
            >
              {actions.map((name, i) => {
                const Icon = icons[i];
                return (
                  <ToggleGroupItem
                    key={name}
                    value={String(i + 1)}
                    disabled={busy}
                  >
                    <Icon />
                    {name}
                  </ToggleGroupItem>
                );
              })}
            </ToggleGroup>
            <div className="flex gap-2">
              {["Reset workflow", "Replay workflow"].map((name, i) => (
                <Tooltip key={name}>
                  <TooltipTrigger asChild>
                    <Button
                      variant="outline"

                      aria-label={name}
                      onClick={() => run(i ? 3 : 0, true)}
                    >
                      {i ? <Play /> : <RotateCcw />}
                      {i ? "Replay" : "Reset"}
                    </Button>
                  </TooltipTrigger>
                  <TooltipContent>
                    {i ? "Replay all steps" : "Reset workflow"}
                  </TooltipContent>
                </Tooltip>
              ))}
            </div>
          </div>
          {restored && (
            <div className="restoredContents">
              <strong>project/</strong>
              <ul aria-label="Extracted sample contents">
                {items.map((name) => (
                  <li key={name}>
                    {name}
                    {name === "Assets" ? "/" : ""}
                  </li>
                ))}
              </ul>
            </div>
          )}
        </div>
        <p className="note">
          {tar ? "Plain TAR packs files without compression. " : ""}This demo
          simulates all operations, including integrity checks. Your files stay
          on your device.
        </p>
      </div>
    </section>
  );
}
