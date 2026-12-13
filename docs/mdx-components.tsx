import type { MDXComponents } from "mdx/types";
import { docsComponents } from "./src/lib/mdx";

export function useMDXComponents(components?: MDXComponents): MDXComponents {
  return { ...docsComponents, ...components };
}
