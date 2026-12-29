# isolock documentation site

The published documentation has a hand-written landing page and a grouped handbook
sidebar organized by tutorials, how-to guides, reference, and explanation. It is deployed
to GitHub Pages by `.github/workflows/pages.yml`.

## Run it

```bash
cd docs
bun install        # the lockfile is bun.lock; CI installs with --frozen-lockfile
bun run dev        # http://localhost:3000
```

`bun run build` produces the static export in `out/`. It runs with
`NODE_ENV=production`, which switches on `basePath: /isolock` to match where
GitHub Pages serves the site from.

Bound to `0.0.0.0:3000` so it is reachable from the browser preview.

## What it demonstrates

**Landing page (`src/app/page.tsx`)** — hand-written, not MDX, because a
marketing surface and a documentation page have different jobs:

- a display headline with one accent word, set in serif
- a *real* command transcript (`isolock plan` / `isolock fetch`) framed like a
  console, with `RUST / 01` and `isolock/v1` rails — evidence rather than a
  decorative screenshot
- a numbered catalog, `01 / field index`, of six entry tiles

The palette is cold slate with a single blue accent and a warm secondary, mono
for labels, serif only for display headings. That is deliberately *not* a copy
of the cream "Fieldnotes" look in `Archont561/templates`; the mechanics are what
carry over, the identity is isolock's own.

**Grouped sidebar (`content/docs/meta.json` + per-folder `meta.json`)** — pages are grouped
by the job they serve, following the Diátaxis distinctions without forcing URL names to match
the labels:

```text
index
---Start here---
getting-started
---Tutorials---
tutorial-offline-build
---How-to guides---
guides/         (defaultOpen)
---Reference---
reference/      (collapsed)
---Explanation---
architecture/   (collapsed)
[GitHub](https://github.com/Archont561/isolock)
```

The first page is a route map; the offline-build tutorial is the complete learning path.
Procedures live in `guides/`, lookup material in `reference/`, and rationale/design material
in the `architecture/` folder presented as **Explanation**. A separator groups each purpose,
and a link item gives the GitHub escape hatch.

**Rich MDX** — the landing page (`content/docs/index.mdx`) uses `<Cards>`, `<Steps>`,
`<Callout>`, and `<Files>`. Fumadocs provides `Cards` and `Callout`; the shared component
map registers `Files` and `Steps` from their own entry points. The remaining pages use
standard MDX and Markdown.

## The one non-obvious wiring detail

In Fumadocs 16, `defaultMdxComponents` exports `Cards`, `Callout`,
`CalloutTitle` and the `CodeBlockTabs` family. `Files` and `Steps` live at their
own entry points, so register them in the shared map when MDX uses them:

```tsx
// src/lib/mdx.tsx
import defaultMdxComponents from "fumadocs-ui/mdx";
import { File, Files, Folder } from "fumadocs-ui/components/files";
import { Step, Steps } from "fumadocs-ui/components/steps";

export const docsComponents: MDXComponents = {
  ...defaultMdxComponents,
  File, Files, Folder, Step, Steps,
};
```

Both consumers — `mdx-components.tsx` and the `[[...slug]]` page — read that one
map. When a page passes an explicit `components` prop, it *replaces* the global
map rather than merging with it, so the shared module is what keeps them
consistent.

Icons used inside MDX JSX (`icon={<Terminal/>}`) still need a normal `import`
in the MDX file itself; the global map does not provide `lucide-react` names.

## Caveats

- `next.config.mjs` pins `turbopack.root` to this directory. Without it Next
  finds the enclosing repo's `bun.lock` and infers `/home/user/isolock` as the
  workspace root.
- The handbook pages under `guides/`, `reference/` and `architecture/` are the
  maintained source in `content/docs/`. Keep page purpose, sidebar metadata, and
  relative links aligned when moving or splitting content; `sh tools/run docs verify`
  builds the static export and the link gate checks local targets.
- `bun.lock` is committed so the install is reproducible; `node_modules`, `.next` and
  `.source` are gitignored.

## Logo

`public/` holds the mark. It is generated from geometry, not drawn by hand, so
the wordmark is exact and the stroke weight is matched to the type.

| file | use |
| :-- | :-- |
| `logo.png` | lock-up on `#f7f8fa` paper, 1600 px wide |
| `logo-transparent.png` | same, transparent — the default for light surfaces |
| `logo-inverse.png` | light ink for dark surfaces |
| `logo-mark.png` | icon alone, 512 px |
| `logo-mark-small.png` | icon tuned for 16–32 px (favicon, avatar) |
| `logo-mark-inverse.png` | icon alone, light ink |
| `logo-header.png` | 230×44, tuned for the 22 px navbar slot |

The mark is a **sealed container with a restore loop**: the box is storage, the
lid seam marks discrete dependency sets, and the circular arrow is restoration.
A padlock or hatch was rejected because those say "kept out", while isolock's
promise is "kept *and* returned identical".

Built with `resvg` from `JetBrains Mono` 500 at a 0.6-em advance, stroke `8.5`
matched to the letter stems, container `104 × 96` with the lid seam one quarter
down. The small-size variant is a separate drawing, not a downscale: a wider
stroke, a shorter arc and a detached head, because at 32 px the shared weight
and attached head collapse into a "C".

### Header sizing

The navbar slot is `22px` tall in a `72px` bar, and the markup carries
`width={114} height={22}` as well as the CSS class. That redundancy is
deliberate: the full asset is 1600 px wide, so any moment where the class has not
applied — stale cache, stripped CSS, a slow stylesheet — would paint a
1600 px-wide logo across the hero. Intrinsic dimensions make that impossible.

`logo-header.png` pairs the **small-size** icon geometry with the wordmark. The
large icon's thinner cycle arrow fills in at 22 px, so the header lock-up is its
own drawing rather than a downscale.

### Vertical alignment

Icon and wordmark are aligned by **ink centre**, not by baseline or bounding box.
The wordmark is all-lowercase with no descenders, so its ink bottom *is* the
baseline while its top is set by the `l`/`k` ascenders and the `i`-dot — which
makes naively centring the two boxes wrong by ~8% of the height.

The baselines were solved in a closed loop rather than derived from type metrics:
render → measure the real ink centres → correct the baseline → repeat until the
residual is sub-pixel. Final baselines are `83.42` at font-size 92 (header) and
`86.62` at font-size 100 (large). My initial hand-set value was 92 — an 8.6-unit
error, which is exactly the 4 px (≈2 px displayed) misalignment that showed up.

Optical centring — dropping the icon toward the x-height centre — was tried and
measured **worse** (+0.5 px, and visibly low), so ink-centre alignment stands.
Both assets now measure a delta of **0.0 px**.
