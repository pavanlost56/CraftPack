// Only a maintainer can attest publication. This module also validates the scope
// of that attestation before exposing a command, digest or link in the UI.
export const systems = ["Windows", "macOS", "Linux"] as const;
export type System = (typeof systems)[number];
export type Architecture = "x64" | "arm64";
export const managers = [
  "crates.io",
  "Winget",
  "Scoop",
  "Chocolatey",
  "Homebrew",
  "AUR",
  "Flathub",
  "Snap",
  "Nixpkgs",
] as const;
type Manager = (typeof managers)[number];
export const labels = [
  "Repository",
  "Releases",
  "Issues",
  "Discussions",
  "Contribution guidelines",
  "crates.io",
] as const;
type Label = (typeof labels)[number];
type Review = { verifiedOn: string };
type Asset = Review & {
  os: System;
  arch: Architecture;
  url: string;
  sha256: string;
};
type Package = Review & {
  manager: Manager;
  os: System;
  arch: Architecture;
  listing: string;
  command: string;
  version: string;
};
export type Manifest = {
  links: Partial<Record<Label, Review & { url: string }>>;
  release?: Review & { version: string; notes: string; assets: Asset[] };
  packages: Package[];
};
function reviewed(item: Review) {
  const time = Date.parse(item.verifiedOn);
  return (
    /^\d{4}-\d{2}-\d{2}$/.test(item.verifiedOn) &&
    Number.isFinite(time) &&
    time <= Date.now() &&
    new Date(time).toISOString().slice(0, 10) === item.verifiedOn
  );
}
function web(url: string) {
  try {
    const parsed = new URL(url);
    return (
      parsed.protocol === "https:" &&
      !parsed.username &&
      !parsed.password &&
      !parsed.port &&
      parsed.href === url &&
      parsed.pathname !== "/"
    );
  } catch {
    return false;
  }
}
function version(value: string) {
  return /^\d+\.\d+\.\d+(?:[-+][\w.-]+)?$/.test(value);
}
function unique<T>(items: T[], key: (item: T) => string) {
  return items.filter(
    (item) => items.filter((other) => key(other) === key(item)).length === 1,
  );
}
export function verified(manifest: Manifest) {
  const links: Partial<Record<Label, string>> = {};
  const repository = manifest.links.Repository;
  if (
    repository &&
    reviewed(repository) &&
    web(repository.url) &&
    /^https:\/\/github\.com\/[\w.-]+\/[\w.-]+$/.test(repository.url)
  )
    links.Repository = repository.url;
  const repo = links.Repository;
  for (const name of labels) {
    const entry = manifest.links[name];
    if (!entry || !reviewed(entry) || !web(entry.url)) continue;
    if (
      name === "crates.io" &&
      /^https:\/\/crates\.io\/crates\/[\w-]+$/.test(entry.url)
    )
      links[name] = entry.url;
    if (!repo) continue;
    if (
      name === "Contribution guidelines" &&
      entry.url.startsWith(repo + "/blob/")
    )
      links[name] = entry.url;
    if (
      ["Releases", "Issues", "Discussions"].includes(name) &&
      entry.url === repo + "/" + name.toLowerCase()
    )
      links[name] = entry.url;
  }
  const r = manifest.release;
  const release =
    r &&
    repo &&
    reviewed(r) &&
    version(r.version) &&
    web(r.notes) &&
    [r.version, "v" + r.version].some(
      (tag) => r.notes === repo + "/releases/tag/" + tag,
    )
      ? r
      : undefined;
  const assets = unique(
    (release?.assets ?? []).filter(
      (a) =>
        reviewed(a) &&
        web(a.url) &&
        a.url.startsWith(release!.notes.replace("/tag/", "/download/") + "/") &&
        /^[a-f0-9]{64}$/i.test(a.sha256),
    ),
    (a) => a.os + a.arch,
  );
  const packages = unique(
    manifest.packages.filter(
      (p) =>
        reviewed(p) &&
        web(p.listing) &&
        managers.includes(p.manager) &&
        version(p.version) &&
        p.command.trim() === p.command &&
        /^[a-z0-9][a-z0-9 ._+@:/=-]*$/i.test(p.command) &&
        (p.manager !== "crates.io" || p.listing === links["crates.io"]),
    ),
    (p) => p.os + p.arch + p.manager,
  );
  return { links, release, assets, packages };
}
export function detectOS(ua: string): System | undefined {
  if (/Android|iPhone|iPad|iPod|Mobile/i.test(ua)) return;
  if (/Windows/i.test(ua)) return "Windows";
  if (/Macintosh|Mac OS X/i.test(ua)) return "macOS";
  if (/Linux/i.test(ua)) return "Linux";
}
