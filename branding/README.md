# Speck UI brand mark

<p>
  <img src="./lockup-horizontal.svg" alt="Speck UI" height="64">
</p>

The mark is called **Settle**: three discs resting on one shared base point, getting smaller and stronger in colour until they end in a solid speck. It doesn't try to picture how the framework works. It is a small, calm shape built around a single speck, which is where the name comes from.

## Files

| File | Use |
| --- | --- |
| [`icon.svg`](./icon.svg) | The mark on its white rounded tile with a hairline border. For docs, the website and anywhere the icon stands alone. |
| [`app-icon.svg`](./app-icon.svg), [`app-icon-1024.png`](./app-icon-1024.png) | Full-bleed square for app icons. iOS, macOS and Android apply their own rounded mask, so this has no corners of its own. |
| [`glyph.svg`](./glyph.svg) | The discs only, cropped to the outer disc. Use beside other content, such as next to a name. |
| [`glyph-greyscale.svg`](./glyph-greyscale.svg) | The one-colour version, for print and places where colour isn't allowed. |
| [`favicon.svg`](./favicon.svg), [`favicon-32.png`](./favicon-32.png), [`favicon-16.png`](./favicon-16.png) | Browser tabs. The tile is dropped and the tints are stronger, so all three discs still show at 16 px. |
| [`lockup-horizontal.svg`](./lockup-horizontal.svg) | Mark and wordmark side by side: site header, README. |
| [`lockup-stacked.svg`](./lockup-stacked.svg) | Mark above the wordmark: docs covers, splash screens. |

All the SVGs are self-contained. The wordmark's letters are converted to outlines, so it looks the same without the font installed.

## Construction

On a 100-unit grid:

| Disc | Centre | Radius |
| --- | --- | --- |
| Outer | (50, 50) | 34 |
| Middle | (50, 63) | 21 |
| Speck | (50, 74) | 10 |

- Every disc touches the same base point, (50, 84). That shared base is the idea of the mark, so keep it exact when redrawing.
- Each radius is roughly 1.6 times the next, so the steps look even.
- The outer disc is centred on the tile, which leaves 16 units of space on every side.

## Colour

| Role | Hex |
| --- | --- |
| Speck (brand blue) | `#2F6BFF` |
| Middle disc | `#9BB8FF` |
| Outer disc | `#DEE7FF` |
| Wordmark "Speck" | `#111318` |
| Wordmark "UI" | `#6B7280` |

The discs are solid colours, not transparent layers, so the mark looks the same on any background. They match the brand blue at 16% over white for the outer disc, and a further 38% layered on top for the middle one.

The favicon uses stronger tints: `#C5D6FF` outer, `#6B96FF` middle. The greyscale version uses `#D9D9DA`, `#8D8E90` and `#111318`.

Keep the tile, and anything behind the mark, light. The mark was designed for white and pale backgrounds.

## Wordmark

"Speck UI" is set in [Space Grotesk](https://github.com/floriankarsten/space-grotesk) (SIL Open Font License), with letter spacing of −0.02 em:

- "Speck" in SemiBold (600), ink `#111318`.
- "UI" in Medium (500), grey `#6B7280`.

In the horizontal lockup, the wordmark's capital letters are centred on the mark's height.

## Background

Before choosing Settle, we explored centred concentric marks and rejected them. A centred bullseye reads as Target's logo, especially in red, and nested rounded squares are close to Square's (Block) logo. Settle's shared base point is what keeps it apart from both. A web search found no existing brand using this construction, but that search was not a trademark clearance.
