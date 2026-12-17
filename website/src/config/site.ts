import { detectOS, verified } from "./distribution";
import { manifest } from "./manifest";
export const distribution = verified(manifest);
export const platform = detectOS(navigator.userAgent);
// A Mac user agent cannot identify Apple Silicon reliably. Label the target explicitly.
export const macInstaller = platform === "macOS"
  ? distribution.assets.find((a) => a.os === "macOS" && a.arch === "arm64")
  : undefined;
export const version = "0.1.0";
export const navigation = [
  ["Features", "#features"],
  ["Workflow", "#workflow"],
  ["Documentation", "#docs"],
  ["Open source", "#source"],
];
