import type { Manifest } from "./distribution";

const repo = "https://github.com/pavanlost56/CraftPack";
const verifiedOn = "2026-12-17";
const version = "0.1.0";

// Recheck the published DMG against the local build before updating (RELEASE.md).
export const manifest: Manifest = {
  links: {
    Repository: { url: repo, verifiedOn },
    Releases: { url: `${repo}/releases`, verifiedOn },
    Issues: { url: `${repo}/issues`, verifiedOn },
  },
  release: {
    version,
    verifiedOn,
    notes: `${repo}/releases/tag/v${version}`,
    assets: [{
      os: "macOS",
      arch: "arm64",
      verifiedOn,
      url: `${repo}/releases/download/v${version}/CraftPack-v${version}-arm64.dmg`,
      sha256: "71a4d6d6c08734cd5fd89a9bca39d092daba5b76ca3d1dc1e937b925be3d37eb",
    }],
  },
  packages: [],
};
