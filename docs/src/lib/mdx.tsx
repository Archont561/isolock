import defaultMdxComponents from "fumadocs-ui/mdx";
import { File, Files, Folder } from "fumadocs-ui/components/files";
import { Step, Steps } from "fumadocs-ui/components/steps";
import type { MDXComponents } from "mdx/types";

/**
 * Fumadocs 16 `defaultMdxComponents` carries Cards/Callout/CodeBlockTabs.
 * Files and Steps live at their own entry points, so register them once here
 * and feed the same map to both MDX consumers.
 */
export const docsComponents: MDXComponents = {
  ...defaultMdxComponents,
  File,
  Files,
  Folder,
  Step,
  Steps,
};
