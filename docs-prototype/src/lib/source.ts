import { loader } from "fumadocs-core/source";
import { docs } from "@/.source/server";
import { icons } from "lucide-react";
import { createElement } from "react";

/**
 * `icon: Lock` in frontmatter is just a string in the content schema; without
 * a resolver Fumadocs renders the name as literal text next to the title.
 * Map the string onto the matching lucide component.
 */
function resolveIcon(name: string | undefined) {
  if (!name) return undefined;
  const Icon = icons[name as keyof typeof icons];
  if (!Icon) return undefined;
  return createElement(Icon, { size: 16 });
}

export const source = loader(docs.toFumadocsSource(), {
  baseUrl: "/docs",
  icon: resolveIcon,
});
