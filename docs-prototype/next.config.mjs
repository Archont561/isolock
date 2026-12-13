import { createMDX } from "fumadocs-mdx/next";

const withMDX = createMDX();

/** @type {import('next').NextConfig} */
const config = {
  reactStrictMode: true,
  // The enclosing repo has its own bun.lock, so Next would otherwise infer
  // /home/user/isolock as the workspace root. Pin the root to this prototype.
  turbopack: { root: import.meta.dirname },
};

export default withMDX(config);
