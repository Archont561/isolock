/**
 * Deploy prefix for absolute asset paths in plain `<img src>` markup.
 *
 * `next/image` applies `basePath` for you, but a raw `<img>` does not, so the
 * logo would resolve to `/logo-header.png` and 404 on GitHub Pages, where the
 * site is served from `/<repository>`. Mirrors `basePath` in `next.config.mjs`.
 */
export const basePath =
  process.env.NODE_ENV === "production"
    ? `/${(process.env.GITHUB_REPOSITORY ?? "isolock").split("/").pop()}`
    : "";
