import { useState, lazy, Suspense } from "react";
import { Copy, Download, ArrowUpRight } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Tabs, TabsList, TabsTrigger, TabsContent } from "@/components/ui/tabs";
import {
  Select,
  SelectContent,
  SelectTrigger,
  SelectValue,
  SelectItem,
} from "@/components/ui/select";
import { distribution } from "@/config/site";
import type { System, Architecture } from "@/config/distribution";
const CopyNotice = lazy(() => import("./CopyNotice"));

function CopyValue({ value, label }: { value: string; label: string }) {
  const [message, setMessage] = useState("");
  const [count, setCount] = useState(0);
  return (
    <>
      <Button
        variant="outline"
        onClick={async () => {
          try {
            await navigator.clipboard.writeText(value);
            setCount((n) => n + 1);
            setMessage("Copied");
          } catch {
            setMessage("Select the text to copy it manually.");
          }
        }}
      >
        <Copy />
        {label}
      </Button>
      <span role="status" className="text-sm">
        {message}
      </span>
      {count > 0 && (
        <Suspense fallback={null}>
          <CopyNotice
            count={count}
            message={
              label === "Copy SHA-256" ? "Checksum copied" : "Command copied"
            }
          />
        </Suspense>
      )}
    </>
  );
}
export default function RepoInfo({ system }: { system: System }) {
  const { assets, packages, release } = distribution;
  const supported = [
    ...new Set(
      [...assets, ...packages]
        .filter((item) => item.os === system)
        .map((item) => item.arch),
    ),
  ];
  const [arch, setArch] = useState<Architecture>(supported[0] ?? "x64");
  const asset = assets.find((a) => a.os === system && a.arch === arch);
  const options = packages.filter((p) => p.os === system && p.arch === arch);
  if (!supported.length)
    return (
      <p className="note">No verified downloads or packages for {system}.</p>
    );
  return (
    <div className="releaseOptions">
      <div className="archRow">
        <h3>{system} installation</h3>
        <Select value={arch} onValueChange={(v) => setArch(v as Architecture)}>
          <SelectTrigger aria-label={"Architecture " + arch}>
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {supported.map((a) => (
              <SelectItem key={a} value={a}>
                {a}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </div>
      {asset && release && (
        <div key={asset.url}>
          <Button asChild>
            <a href={asset.url}>
              <Download />
              Download v{release.version} · {arch}
            </a>
          </Button>
          <div className="command">
            <pre>
              <code>{asset.sha256}</code>
            </pre>
          </div>
          <div className="copyRow">
            <CopyValue label="Copy SHA-256" value={asset.sha256} />
          </div>
        </div>
      )}
      {options.length > 0 && (
        <Tabs key={arch} defaultValue={options[0].manager}>
          <TabsList className="packageTabs" aria-label="Package manager">
            {options.map((o) => (
              <TabsTrigger key={o.manager} value={o.manager}>
                {o.manager}
              </TabsTrigger>
            ))}
          </TabsList>
          {options.map((o) => (
            <TabsContent key={o.manager} value={o.manager}>
              <a className="inlineLink" href={o.listing}>
                {o.manager} · {o.version}
                <ArrowUpRight />
              </a>
              <div className="command">
                <pre>
                  <code>{o.command}</code>
                </pre>
              </div>
              <div className="copyRow">
                <CopyValue label="Copy command" value={o.command} />
              </div>
            </TabsContent>
          ))}
        </Tabs>
      )}
    </div>
  );
}
