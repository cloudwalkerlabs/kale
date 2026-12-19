# Kale UI brand mark

<p>
  <img src="./lockup-horizontal.svg" alt="Kale" height="64">
</p>

The mark is called **Ruffle**. Three shapes of increasing colour intensity share a base point. The outer one has the frilled edge of a curly kale leaf.

## Files

| File | Use |
| --- | --- |
| [`icon.svg`](./icon.svg) | The mark on its white rounded tile with a hairline border. For docs, the website and anywhere the icon stands alone. |
| [`app-icon.svg`](./app-icon.svg), [`app-icon-1024.png`](./app-icon-1024.png) | Full-bleed square for app icons. iOS, macOS and Android apply their own rounded mask, so this has no corners of its own. |
| [`glyph.svg`](./glyph.svg) | The mark only, cropped to the outer leaf. Use beside other content, such as next to a name. |
| [`glyph-greyscale.svg`](./glyph-greyscale.svg) | The one-colour version, for print and places where colour isn't allowed. |
| [`favicon.svg`](./favicon.svg), [`favicon-32.png`](./favicon-32.png), [`favicon-16.png`](./favicon-16.png) | Browser tabs. The tile is dropped, the tints are stronger and the frill is coarser, so all three shapes and the edge still show at 16 px. |
| [`lockup-horizontal.svg`](./lockup-horizontal.svg) | Mark and wordmark side by side: site header, README. |
| [`lockup-stacked.svg`](./lockup-stacked.svg) | Mark above the wordmark: docs covers, splash screens. |

All the SVGs are self-contained. The wordmark's letters are converted to outlines, so it looks the same without the font installed.

## Construction

On a 100-unit grid:

| Shape | Centre | Size |
| --- | --- | --- |
| Outer leaf | (50, 50) | 18 scallops, reaching radius 34 |
| Middle disc | (50, 63) | radius 21 |
| Inner disc | (50, 74) | radius 10 |

- Every shape touches the same base point, (50, 84). That shared base is the idea of the mark, so keep it exact when redrawing.
- The outer leaf is a ring of 18 arcs of radius 6.2. Their ends lie on a circle of radius 31.27 around (50, 50), and the first arc is centred straight down, so one scallop's tip is the base point. Each scallop peaks at radius 34, the size of the original outer disc.
- Each radius (34, 21, 10) is roughly 1.6 times the next, so the steps look even.
- The outer leaf is centred on the tile, which leaves 16 units of space on every side.
- The favicon's leaf has 12 coarser scallops of radius 8.5, with ends on a circle of radius 29.99, so the frill survives at 16 px.

## Colour

| Role | Hex |
| --- | --- |
| Inner disc (kale green) | `#1F6B43` |
| Middle disc | `#8CC49F` |
| Outer leaf | `#DCEEE2` |
| Wordmark "Kale" | `#111318` |

The shapes are solid colours, not transparent layers, so the mark looks the same on any background.

The favicon uses stronger tints: `#BFE0C9` outer, `#5FA878` middle. The greyscale version uses `#D9D9DA`, `#8D8E90` and `#111318`.

Keep the tile, and anything behind the mark, light. The mark was designed for white and pale backgrounds.

## Wordmark

"Kale" is set in [Space Grotesk](https://github.com/floriankarsten/space-grotesk) (SIL Open Font License), in SemiBold (600) with letter spacing of −0.02 em.

In the horizontal lockup, the wordmark's capital letters are centred on the mark's height.

## Background

Ruffle grew out of the earlier Settle mark, which used three plain discs in brand blue. When the project was renamed to Kale, the outer disc took the frilled edge of a curly kale leaf and the palette moved to kale greens. The shared base point stayed.

Before Settle, we explored centred concentric marks and rejected them. A centred bullseye reads as Target's logo, especially in red, and nested rounded squares are close to Square's (Block) logo. The shared base point is what keeps the mark apart from both. The search for prior use covered only the Settle construction, and it was not a trademark clearance, so search again before Ruffle is registered or used commercially.
