# Web icons

Brand mark for the `groceries serve` web UI: a thick near-white checkmark
(`#fffdf7`) on the app primary green (`#2f7d5b`) backdrop, legible down to 16px.

## Files

| File | Purpose |
| --- | --- |
| `favicon.svg` | SVG master, full-bleed square. Used as the vector favicon (`/static/icons/favicon.svg`). |
| `maskable.svg` | SVG master for Android adaptive/maskable icons. Full-bleed opaque green; the glyph sits inside the central 80% safe zone. |
| `app-icon.svg` | SVG master for the "any" icons: rounded-square corners (transparent outside the radius). |
| `favicon.ico` | Multi-size ICO (16, 32, 48) rasterised from `favicon.svg`; served at `/favicon.ico`. |
| `apple-touch-icon.png` | 180x180 opaque PNG from `favicon.svg`; served at `/apple-touch-icon.png`. |
| `icon-192.png`, `icon-512.png` | 192x192 and 512x512 transparent-corner PNGs from `app-icon.svg`; manifest `purpose: "any"`. |
| `icon-maskable-192.png`, `icon-maskable-512.png` | 192x192 and 512x512 opaque full-bleed PNGs from `maskable.svg`; manifest `purpose: "maskable"`. |

All PNG/ICO files are committed; the server embeds them with `include_bytes!`
and never reads this folder at runtime.

## Regenerating

Run from `cli/static/icons/` using the Nix-provided tools (no system python,
magick or rsvg needed):

```console
$ nix shell nixpkgs#librsvg nixpkgs#icoutils --command bash -c '
  set -euo pipefail
  tmp=$(mktemp -d)
  rsvg-convert -w 16 -h 16 favicon.svg -o "$tmp/favicon-16.png"
  rsvg-convert -w 32 -h 32 favicon.svg -o "$tmp/favicon-32.png"
  rsvg-convert -w 48 -h 48 favicon.svg -o "$tmp/favicon-48.png"
  icotool -c -o favicon.ico "$tmp/favicon-16.png" "$tmp/favicon-32.png" "$tmp/favicon-48.png"
  rsvg-convert -w 180 -h 180 favicon.svg -o apple-touch-icon.png
  rsvg-convert -w 192 -h 192 app-icon.svg -o icon-192.png
  rsvg-convert -w 512 -h 512 app-icon.svg -o icon-512.png
  rsvg-convert -w 192 -h 192 maskable.svg -o icon-maskable-192.png
  rsvg-convert -w 512 -h 512 maskable.svg -o icon-maskable-512.png
  rm -rf "$tmp"
'
```

Verify the outputs:

```console
$ nix shell nixpkgs#imagemagick --command bash -c \
  'magick identify favicon.ico apple-touch-icon.png icon-192.png icon-512.png \
    icon-maskable-192.png icon-maskable-512.png'
```
