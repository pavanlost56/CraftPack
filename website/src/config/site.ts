import { verified } from "./distribution";
import { manifest } from "./manifest";
export const distribution = verified(manifest);
export const version = "0.1.0";
export const navigation = [
  ["Features", "#features"],
  ["Workflow", "#workflow"],
  ["Documentation", "#docs"],
  ["Open source", "#source"],
];
