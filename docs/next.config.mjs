import { createMDX } from "fumadocs-mdx/next";

const withMDX = createMDX();

const repository = (process.env.GITHUB_REPOSITORY ?? "isolock")
  .split("/")
  .pop();
const isProd = process.env.NODE_ENV === "production";
const basePath = isProd ? `/${repository}` : "";

/** @type {import('next').NextConfig} */
const config = {
  basePath,
  output: "export",
  reactStrictMode: true,
  // The enclosing repo has its own bun.lock, so Next would otherwise infer the
  // repository root as the workspace root. Pin it to the docs site.
  turbopack: { root: import.meta.dirname },
};

export default withMDX(config);
