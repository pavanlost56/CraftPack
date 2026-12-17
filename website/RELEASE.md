# Maintaining CraftPack distribution metadata

The manifest includes the Apple Silicon preview. The source version in src/config/site.ts comes from Cargo.toml and is displayed as a source version. The bundled MIT license remains available without an external link.

## Source of truth

Edit src/config/manifest.ts using the Manifest type in src/config/distribution.ts. The site consumes the reviewed data at build time. It makes no release API calls and requires no tokens. The old VITE_REPO_URL setting is ignored.

Every verifiedOn field is a maintainer's attestation in YYYY-MM-DD format, using UTC. The site checks syntax, dates and destination relationships. It cannot establish authenticity, confirm package ownership, or detect a later withdrawal. Review the actual destination before setting a date. Keep unreviewed items absent and remove a withdrawn entry before rebuilding.

## Links

Each entry in links is a separate object with url and verifiedOn. Confirm the public repository first. Use the exact HTTPS GitHub repository URL without a trailing slash. Independently open the Releases, Issues and Discussions pages and the contribution document in a signed-out browser. Use the full GitHub blob link for Contribution guidelines. For crates.io, confirm the publisher and project identity on the public crate page. A matching package name alone is insufficient.

## GitHub Releases

1. Check the public, published release and read its notes. Enter release.version without the v prefix, the exact release.notes URL and release.verifiedOn. The notes URL must point to the matching GitHub release tag with or without a v prefix.
2. For each supported build, confirm the target OS and architecture. Download the actual asset from the verified release and compare its SHA-256 digest with the trusted build output. Record os, arch, url, sha256 and verifiedOn in release.assets. The digest must contain 64 hexadecimal characters. The URL must be the stable GitHub download path for that tag.
3. Enter only one asset for a given OS and architecture. Ambiguous pairs are hidden. The UI presents a checksum to copy. It does not hash a visitor's download.

## Package channels

Supported manager names are crates.io, Winget, Scoop, Chocolatey, Homebrew, AUR, Flathub, Snap and Nixpkgs. For every published combination, check the listing's publisher, version and source. Verify the installation command on that platform, then record manager, os, arch, version, listing, command and verifiedOn in packages. Use the exact reviewed single-line command. The validator accepts a limited set of simple command characters. Shell pipelines, command substitutions and chained commands are excluded. The crates.io listing must match its verified project link.

Use Windows, macOS or Linux for os and x64 or arm64 for arch. Add independent records only for supported combinations. The UI suggests a desktop OS from the browser user agent. Unknown and mobile agents start on the first available download platform, falling back to Windows. Visitors can change platforms manually. Architectures are selected from verified options in manifest order. The site makes no inference about CPU architecture.

## Local verification

Run npm run lint, npm run build and npm test. Run node tests/releases.mjs separately to test isolated fixtures. These synthetic records are only supplied by the dedicated test server and are excluded from the public build. Check the real public metadata separately if it is supplied. Review the source-only fallback, operating system tabs, download target, checksum, package copy controls and outbound links. Building the website does not publish it.

