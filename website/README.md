# CraftPack website

This is the Vite site for CraftPack, a Rust desktop archive manager. Run commands in this directory, alongside package.json.

## Development

Use Node 26 and npm 11 to match the tested environment.

```sh
npm ci
npm run dev -- --host 127.0.0.1
```

Open http://127.0.0.1:5173. The site is independent of the Rust checkout. It needs no server API, account or external font service.

## Verification

```sh
npm run lint
npm run typecheck
npm test
npm run build
npm run preview
```

Playwright uses installed Microsoft Edge on Windows. On other systems install Chromium with `npx playwright install chromium`. Set PW_CHANNEL to select a different installed browser channel. Tests start Vite if the development server is absent. Set PW_PREVIEW=1 after building to run against the production preview on port 4173. Tests capture seven responsive views plus full desktop, phone and light theme pages under screenshots/v8/. Regenerate public/preview.png with `npm run social` while the development server is running on port 5173.

## Content and components

- src/main.tsx composes the one-page layout. src/components contains the sticky header, brand and SVG parcel. src/sections contains the hero, screenshot walkthrough, format example, installation, documentation and footer.
- src/styles/site.css imports the theme and component styles. Geist and Geist Mono are served locally. See public/docs for licenses.
- Native scrolling and IntersectionObserver handle navigation and animation visibility. GSAP drives the archive animations. Motion handles preview changes.
- src/config/site.ts contains the source version and navigation. Check Cargo.toml, the application README and implementation when updating claims. The version describes the local source, not a published release.
- public/assets contains existing macOS ZIP screenshots from the previous site. Refresh them when the desktop interface changes. The app icon, favicon and MIT license came from the local CraftPack project. The older RAR documentation conflicts with the current implementation and is not used for the site.

## Static deployment

Build for a domain root. Configure the following optional public environment variables before running `npm run build`. For local use they can go in .env.local. Restart Vite after changes.

| Variable | Value |
| --- | --- |
| VITE_SITE_URL | The final HTTPS origin. Enables the sitemap, robots sitemap entry and absolute social preview URL. |

Public distribution is controlled by src/config/manifest.ts. See [Release maintenance](RELEASE.md) for the verification process. A repository URL alone does not enable any other links.

Upload only the contents of dist/ to a static HTTPS host. Serve index.html at the root. Cache hashed files under assets/ long term, and revalidate the HTML and unversioned images. Verify the deployed preview image, metadata and links. Clipboard copying requires HTTPS or localhost.

The [live site](https://craftpack.pages.dev/) links to the Apple Silicon DMG on GitHub. The installation section shows the documented local build commands. Linux is identified as an Ubuntu CI target. Verify the app on each platform before advertising binary availability.



## V8 release preparation

The shadcn/ui configuration lives in components.json. The @ alias resolves to src in Vite and TypeScript. Edit the local primitives in src/components/ui and keep the Tailwind v4 theme, black palette and light overrides in src/styles/tokens.css. Product-specific styling lives in src/styles/system.css, scene.css and product.css.

Drag the metal handle on the orange zipper down to open the parcel and up to close it. A tap, click, Enter or Space toggles it. Arrow keys change progress incrementally. Home and End jump to the extremes. The hero and the workflow both use src/components/Parcel.tsx and the normalized timeline in src/components/archiveMotion.ts. Zipper.tsx owns pointer capture and its cancellation. Workflow.tsx moves the four sample items, changes the lid and zipper progress, and drives the scan and destination folder. The mobile layout switches to a vertical arrangement at 700px. Crossing this breakpoint resets the simulation.

The feature tabs show real application screenshots. Select a screenshot for a closer look. In the workflow, choose ZIP, 7Z or TAR and run Compress, Test or Extract. Plain TAR uses Pack. Replay runs the entire sequence. Reset interrupts it and restores all four example items. These examples animate sample data and never access visitor files. Ctrl+K or Cmd+K opens search across all twelve topics. Read full documentation opens the dedicated reader, with a sidebar on desktop and a topic picker on phones. Both use the same topic data in src/sections/Guide.tsx.

## Production checks

Run in PowerShell after npm ci.

```powershell
npm run lint
npm run build
$env:PW_PREVIEW = '1'
npm test
node tests/releases.mjs
node tests/profile-v8.mjs local
```

Playwright covers 375 × 812, 390 × 844, 768 × 1024, 1024 × 768, 1440 × 900, 1920 × 1080 and 2560 × 1440. Checks include scrolling, touch emulation, keyboard navigation, reduced motion, console errors, clipboard feedback and automated axe scans. The separate release test runs a development server on port 4192 and loads isolated in-memory metadata for package, download and checksum tests. It never publishes or downloads a package.

To capture the intermediate simulation states, run node tests/review.mjs while the local dev server is available on port 5173. Run node tests/cancel.mjs against the production preview on port 4173 to verify touch cancellation and re-grabbing. The profile script serves dist on port 4191. It records cumulative browser task time during three idle seconds and a fixed pointer and scroll sequence at 1440 × 900 under 4× CPU throttling. It writes screenshots/v8/local.json, a Chrome trace and full-page previews with the argument above. JavaScript bytes represent decoded resources loaded during the sequence. Windows tests use Edge with software rendering. These measurements vary with system load and do not measure physical-device GPU performance.



