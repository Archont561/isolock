import { DocsLayout } from "fumadocs-ui/layouts/docs";
import type { ReactNode } from "react";
import { source } from "@/lib/source";
import { basePath } from "@/lib/base-path";

export default function Layout({ children }: { readonly children: ReactNode }) {
  return (
    <DocsLayout
      tree={source.pageTree}
      nav={{
        title: (
          /* eslint-disable-next-line @next/next/no-img-element */
          <img src={`${basePath}/logo-header.png`}
            alt="Isolock"
            width={115}
            height={22} />
        ),
        url: "/",
      }}
      githubUrl="https://github.com/Archont561/isolock"
      links={[{ text: "Handbook", url: "/docs", active: "nested-url" }]}
    >
      {children}
    </DocsLayout>
  );
}
