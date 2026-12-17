# CraftPack logo

![CraftPack logo](icon.png)

| File | Use |
| --- | --- |
| [craftpack.png](craftpack.png) | 1024 × 1024 transparent master |
| [icon.png](icon.png) | 256 × 256 embedded icon for the desktop viewport, welcome screen and README |
| [CraftPack.icns](CraftPack.icns) | macOS Finder and Dock artwork at standard and Retina sizes |
| [favicon.png](favicon.png) | 32 × 32 PNG for browser tabs or documentation sites |

To replace the artwork, update the square master and run `scripts/generate-icons.sh` on macOS. It uses the built-in `sips` and `iconutil` utilities. Rebuild with `scripts/package-macos.sh debug` and reopen the app. Commit the regenerated assets with the master so normal builds do not need the icon tools.

For an HTML page served from the project root, use the following link in the document head.

```html
<link rel="icon" type="image/png" sizes="32x32" href="assets/favicon.png">
```

## Artwork provenance

The master was generated with the built-in OpenAI image generation tool and exported at 1024 × 1024. The generation prompt was

> Design a single polished macOS app icon for CraftPack, a desktop file archive utility. Square 1:1 transparent canvas. Center a rich cobalt-blue rounded square tile occupying 86% of the width, with a soft top-left highlight and deep indigo base. Inside the tile put a bold compact isometric three-dimensional bright icy-white parcel cube, pale sky blue right face, with a striking orange zipper running down the middle of its front face and over its top. Chunky simple zipper pull. Precision minimalist industrial design, subtle bevels and ambient occlusion, strong clean silhouette, legible down to 32 pixels. No words, letters, numbers, borders, extra objects, or background outside the tile.
