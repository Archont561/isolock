import Link from "next/link";
import {
  ArrowRight,
  ArrowUpRight,
  Boxes,
  GitBranch,
  Layers,
  Lock,
  ShieldCheck,
  Terminal,
} from "lucide-react";
import { basePath } from "@/lib/base-path";

const repo = "https://github.com/Archont561/isolock";

const entries = [
  {
    href: "/docs/getting-started",
    Icon: Terminal,
    n: "01",
    title: "Getting started",
    text: "Declare a profile, lock it, and restore the same bytes twice.",
  },
  {
    href: "/docs/tutorial-offline-build",
    Icon: Lock,
    n: "02",
    title: "Build offline",
    text: "Clone to compiled workspace in six steps, with no network at all.",
  },
  {
    href: "/docs/guides/ingestion",
    Icon: Boxes,
    n: "03",
    title: "Reviewed ingestion",
    text: "Explicit pins, no registry solving, digests verified on the way in.",
  },
  {
    href: "/docs/architecture",
    Icon: Layers,
    n: "04",
    title: "Architecture",
    text: "Ports, adapters, and the use cases that hold the invariants.",
  },
  {
    href: "/docs/architecture/release-publication-order",
    Icon: GitBranch,
    n: "05",
    title: "Publication order",
    text: "Why the plan ships after its inputs, and what breaks otherwise.",
  },
  {
    href: "/docs/reference/quality",
    Icon: ShieldCheck,
    n: "06",
    title: "Quality gates",
    text: "Which check answers which question, and where its evidence lives.",
  },
];

export default function Home() {
  return (
    <main className="field">
      <nav>
        <Link href="/" className="brand">
          {/* eslint-disable-next-line @next/next/no-img-element */}
          <img
            src={`${basePath}/logo-header.png`}
            alt="Isolock"
            className="brandmark"
            width={115}
            height={22}
          />
        </Link>
        <span className="navright">
          <Link href="/docs">Handbook</Link>
          <a href={repo}>
            GitHub <ArrowUpRight size={13} />
          </a>
        </span>
      </nav>

      <section className="hero hero-grid">
        <div>
          <small className="eyebrow">Dependency airlock / vol. 01</small>
          <h1>
            The same bytes,
            <br />
            <em>every time.</em>
          </h1>
          <p>
            A hermetic airlock for Conda, PyPI, npm and Cargo. Declare what you
            depend on, lock the closure once, and restore it offline from a
            storage generation you can audit.
          </p>
          <Link className="cta" href="/docs/getting-started">
            Start with a profile <ArrowRight size={16} />
          </Link>
        </div>

        <aside>
          <div className="consolehead">
            <Terminal size={14} /> Lock and restore <span>RUST / 01</span>
          </div>
          <code>
            <span className="prompt">$</span> isolock plan --profile rust-pixi
            {"\n"}
            <span className="dim">Profile rust-pixi/linux-64:</span>{" "}
            2b481ef17b83
            {"\n"}
            <span className="dim">477 payload(s) locked</span>
            {"\n"}
            <span className="prompt">$</span> isolock fetch --profile rust-pixi
            {"\n"}
            <strong>selected closure is verified in CAS</strong>
          </code>
          <div className="consolefoot">
            <GitBranch size={14} /> isolock/v1 <span>example output</span>
          </div>
        </aside>
      </section>

      <section className="catalog">
        <small className="eyebrow">01 / field index</small>
        <h2>Where to go next</h2>
        <div className="tiles">
          {entries.map(({ href, Icon, n, title, text }) => (
            <Link key={href} href={href}>
              <header>
                <Icon size={16} />
                <small>Entry {n}</small>
              </header>
              <h3>
                {title} <ArrowUpRight size={15} />
              </h3>
              <p>{text}</p>
            </Link>
          ))}
        </div>
      </section>

      <footer>
        <Lock size={14} /> Isolock field guide{" "}
        <span>Archont561 / isolock</span>
      </footer>
    </main>
  );
}
