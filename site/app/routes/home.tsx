import type { Route } from "./+types/home";
import { ForkDemo } from "~/components/ForkDemo";
import { Logo } from "~/components/Logo";
import { Screenshot } from "~/components/Screenshot";
import { Spinner } from "~/components/Spinner";
import { DMG_URL, RELEASE_URL, REPO, VERSION } from "~/release";

// All releases, for the links that aren't the download itself.
const RELEASES = `${REPO}/releases`;

// Search results cut titles near 60 characters and descriptions near 155.
const TITLE = "Huckit: a macOS terminal for many Claude Code sessions";
const DESCRIPTION =
  "A macOS terminal for running many Claude Code sessions at once. See which Claude needs you, keep tabs sorted by project, and fork a session with one key.";
const IMAGE_ALT =
  "The Huckit logo beside a Huckit window: Claude sessions grouped by project folder in the sidebar, with Claude editing code in the open tab.";

export function meta({}: Route.MetaArgs) {
  // Social cards need absolute URLs. __SITE_URL__ is empty only in local builds.
  const url = `${__SITE_URL__}/`;
  const image = `${__SITE_URL__}/og.png`;
  return [
    { title: TITLE },
    { name: "description", content: DESCRIPTION },
    ...(__SITE_URL__ ? [{ tagName: "link", rel: "canonical", href: url }] : []),
    { property: "og:type", content: "website" },
    { property: "og:site_name", content: "Huckit" },
    { property: "og:title", content: TITLE },
    { property: "og:description", content: DESCRIPTION },
    { property: "og:image", content: image },
    { property: "og:image:width", content: "1200" },
    { property: "og:image:height", content: "630" },
    { property: "og:image:alt", content: IMAGE_ALT },
    ...(__SITE_URL__ ? [{ property: "og:url", content: url }] : []),
    { name: "twitter:card", content: "summary_large_image" },
    { name: "twitter:title", content: TITLE },
    { name: "twitter:description", content: DESCRIPTION },
    { name: "twitter:image", content: image },
    { name: "twitter:image:alt", content: IMAGE_ALT },
    {
      // Describes Huckit to search engines as a free macOS app: platform, version, download.
      "script:ld+json": {
        "@context": "https://schema.org",
        "@type": "SoftwareApplication",
        name: "Huckit",
        description: DESCRIPTION,
        applicationCategory: "DeveloperApplication",
        operatingSystem: "macOS 12 or later (Apple silicon)",
        softwareVersion: VERSION,
        downloadUrl: DMG_URL,
        releaseNotes: RELEASE_URL,
        sameAs: REPO,
        offers: { "@type": "Offer", price: "0", priceCurrency: "USD" },
        ...(__SITE_URL__
          ? {
              url,
              image,
              screenshot: `${__SITE_URL__}/screenshots/Huckit-Multiple-Claude-Session-Management.png`,
            }
          : {}),
      },
    },
  ];
}

export default function Home() {
  return (
    <>
      <Nav />
      <main>
        <Hero />
        <Name />
        <Features />
        <Editor />
        <Fork />
        <Status />
        <Keys />
        <Install />
      </main>
      <Footer />
    </>
  );
}

function Nav() {
  return (
    <header className="sticky top-0 z-30 border-b border-white/5 bg-ink/75 backdrop-blur-lg">
      <nav className="mx-auto flex h-16 max-w-6xl items-center justify-between px-5">
        {/* Nav: the logo as drawn, lime H and off-white word */}
        <a href="#top" className="[--logo-word:var(--color-paper)]" aria-label="Huckit, back to top">
          <Logo className="h-7 w-auto" title="" />
        </a>
        <div className="flex items-center gap-1 text-sm sm:gap-2">
          {[
            ["Features", "#features"],
            ["Editor", "#editor"],
            ["Forking", "#fork"],
            ["Keys", "#keys"],
          ].map(([label, href]) => (
            <a key={href} href={href} className="hidden rounded-full px-3 py-1.5 text-mute transition hover:text-paper md:block">
              {label}
            </a>
          ))}
          <a href={REPO} className="rounded-full px-3 py-1.5 text-mute transition hover:text-paper">
            GitHub
          </a>
          <a href="#install" className="rounded-full bg-lime px-4 py-1.5 font-semibold text-ink transition hover:bg-lime-deep">
            Download
          </a>
        </div>
      </nav>
    </header>
  );
}

function Hero() {
  return (
    <section id="top" className="relative overflow-hidden">
      <div className="hero-grid pointer-events-none absolute inset-0" />
      <div className="pointer-events-none absolute -top-40 left-1/2 h-[480px] w-[900px] -translate-x-1/2 rounded-full bg-lime/[0.07] blur-3xl" />
      <div className="relative mx-auto max-w-6xl px-5 pt-20 pb-16 text-center sm:pt-28">
        <a
          href={RELEASE_URL}
          className="mb-8 inline-flex items-center gap-2 rounded-full border border-line bg-ink-2 px-3 py-1 text-xs text-mute transition hover:border-lime/40 hover:text-paper"
        >
          <span className="rounded-full bg-lime px-1.5 font-bold text-ink">beta</span>
          {VERSION} · every session at a glance
        </a>
        <h1 className="mx-auto max-w-4xl text-5xl leading-[0.95] font-extrabold tracking-tight italic sm:text-7xl">
          Send every Claude.
          <br />
          <span className="text-lime">Stay in control.</span>
        </h1>
        <p className="mx-auto mt-7 max-w-2xl text-lg text-mute sm:text-xl">
          Huckit is a macOS terminal for running many Claude Code sessions at once. Tabs sort themselves by project
          folder, show you which Claude needs you, and fork into a new tab with one key, so going fast never means
          losing track.
        </p>
        <div className="mt-10 flex flex-wrap items-center justify-center gap-3">
          <a
            href={DMG_URL}
            className="inline-flex items-center gap-2.5 rounded-full bg-lime px-6 py-3 text-base font-bold text-ink shadow-[0_10px_40px_-10px_rgb(206_249_50/0.6)] transition hover:bg-lime-deep"
          >
            <DownloadGlyph />
            Download for Mac
          </a>
          <a
            href={REPO}
            className="inline-flex items-center gap-2 rounded-full border border-line px-6 py-3 text-base font-semibold text-paper transition hover:border-mute"
          >
            View the source
          </a>
        </div>
        <p className="mt-4 text-xs text-dim">Apple silicon · macOS 12 or later · signed and notarized</p>

        <div className="relative mx-auto mt-12 max-w-5xl">
          <div className="pointer-events-none absolute inset-x-[10%] top-[15%] bottom-[10%] rounded-full bg-lime/10 blur-3xl" />
          <Screenshot
            name="Huckit-Multiple-Claude-Session-Management"
            alt="Huckit with three project folders in the sidebar. Each Claude tab lists the prompts asked in it, with model and effort badges, and the open session shows Claude editing code."
            priority
          />
        </div>
      </div>
    </section>
  );
}

function SectionHead({ eyebrow, title, children }: { eyebrow: string; title: React.ReactNode; children?: React.ReactNode }) {
  return (
    <div className="max-w-2xl">
      <p className="mb-3 font-mono text-xs tracking-[0.2em] text-lime uppercase">{eyebrow}</p>
      <h2 className="text-4xl leading-[1.02] font-extrabold tracking-tight italic sm:text-5xl">{title}</h2>
      {children && <p className="mt-5 text-lg text-mute">{children}</p>}
    </div>
  );
}

// Where the name comes from, and the gear that makes it safe to go fast.
const GEAR: { part: string; title: string; body: React.ReactNode }[] = [
  {
    part: "The harness",
    title: "You always know where each one is.",
    body: (
      <>
        Every Claude reports whether it's working, waiting on you, or done. <K>⌘B</K> lists the ones waiting, longest
        first.
      </>
    ),
  },
  {
    part: "The suspension",
    title: "A rough landing stays contained.",
    body: (
      <>
        <K>⌘D</K> forks a session and leaves the original untouched. <K>⌘⇧E</K> gives Claude its own git worktree, away
        from your branch.
      </>
    ),
  },
  {
    part: "The landing",
    title: "You walk away with everything.",
    body: (
      <>
        Quit, restart or update and every session resumes. Click a worktree to review what changed before you keep it.
      </>
    ),
  },
];

function Name() {
  return (
    <section id="name" className="scroll-mt-16 border-t border-white/5">
      <div className="mx-auto grid max-w-6xl grid-cols-1 gap-14 px-5 py-24 sm:py-32 lg:grid-cols-[1fr_1.1fr]">
        <div className="max-w-2xl">
          <p className="mb-3 font-mono text-xs tracking-[0.2em] text-lime uppercase">The name</p>
          <h2 className="text-4xl leading-[1.02] font-extrabold tracking-tight italic sm:text-5xl">
            Huck it: send it as far as it'll go.
          </h2>
          <p className="mt-5 text-lg text-mute">
            In off-road, to huck it is to point a truck or a dune buggy at a jump and launch it. From the stands it
            looks reckless. From the driver's seat it isn't: the drivers who go farthest are strapped into racing
            harnesses, running long-travel suspension, and know where they'll land.
          </p>
          <p className="mt-5 text-lg text-mute">
            Running Claude Code feels like that now: six sessions, four repos, a worktree for the wild idea. Huckit
            doesn't slow Claude down or drive for you. It's the gear that keeps you in control while it runs.
          </p>
        </div>
        <ul className="divide-y divide-line self-center rounded-2xl border border-line bg-ink-2">
          {GEAR.map((g) => (
            <li key={g.part} className="px-6 py-5">
              <p className="font-mono text-xs tracking-[0.2em] text-lime uppercase">{g.part}</p>
              <p className="mt-2 font-semibold">{g.title}</p>
              <p className="mt-1 text-sm leading-relaxed text-mute">{g.body}</p>
            </li>
          ))}
        </ul>
      </div>
    </section>
  );
}

const FEATURES: { glyph: string; title: string; body: React.ReactNode }[] = [
  {
    glyph: "▤",
    title: "Tabs that sort themselves",
    body: (
      <>
        Every tab belongs to the git repo it's in. <Code>cd</Code> into another project and the tab moves with you. New
        tabs open where you are, and <K>⌘1</K>…<K>⌘9</K> jump between folders.
      </>
    ),
  },
  {
    glyph: "›",
    title: "What you asked, at a glance",
    body: (
      <>
        Each Claude tab lists your prompts under it, one line each. <K>⌘P</K> opens the full text with times. Click a
        prompt to scroll back to where you asked it.
      </>
    ),
  },
  {
    glyph: "◷",
    title: "Comes back where you left it",
    body: (
      <>
        Quit and reopen, or restart for an update: your tabs return, and Claude tabs pick their conversations up again
        with <Code>claude --resume</Code>.
      </>
    ),
  },
  {
    glyph: "◧",
    title: "A sidebar that fits",
    body: (
      <>
        Fold a tab's prompts down to a count, collapse a folder, and drag the sidebar's edge to the width you want. The
        width is saved with your tabs.
      </>
    ),
  },
  {
    glyph: "⌕",
    title: "Any folder, fast",
    body: (
      <>
        <K>⌘N</K> lists recent folders first. Type to search or type a path, and <K>⌘↩</K> starts Claude there instead
        of a shell.
      </>
    ),
  },
  {
    glyph: "◈",
    title: "Model and effort, shown",
    body: (
      <>
        Two badges under the open session show its model and effort level, read from Claude's latest reply. After{" "}
        <Code>/model</Code> they change with the next answer.
      </>
    ),
  },
  {
    glyph: "↗",
    title: "Links that open",
    body: (
      <>
        Hold <K>⌘</K> to underline a link and click to open it, whether a program marked it up or it's a plain URL
        wrapped across two lines.
      </>
    ),
  },
  {
    glyph: "↻",
    title: "Updates you approve",
    body: (
      <>
        The app checks GitHub for new releases and offers them in the sidebar. Nothing downloads until you click, and the
        image is checked against GitHub's SHA-256 first.
      </>
    ),
  },
  {
    glyph: "⚙",
    title: "Native and light",
    body: (
      <>
        Rust, with <Code>alacritty_terminal</Code> and egui on Metal. About 75 MB for the app itself, against about 200
        MB for each <Code>claude</Code> it runs.
      </>
    ),
  },
];

function Features() {
  return (
    <section id="features" className="scroll-mt-16 border-t border-white/5">
      <div className="mx-auto max-w-6xl px-5 py-24 sm:py-32">
        <SectionHead eyebrow="Features" title="Built for a sidebar full of Claudes.">
          Running one Claude is easy. Running six across four repos means remembering which tab is which, which one is
          waiting on you, and what you asked it an hour ago. Huckit keeps track so you don't have to.
        </SectionHead>
        <div className="mt-14 grid gap-px overflow-hidden rounded-2xl border border-line bg-line sm:grid-cols-2 lg:grid-cols-3 grid-cols-1">
          {FEATURES.map((f) => (
            <article key={f.title} className="group bg-ink p-7 transition hover:bg-ink-2">
              <div className="mb-5 grid size-10 place-content-center rounded-lg bg-ink-3 font-mono text-lg text-lime ring-1 ring-line transition group-hover:ring-lime/40">
                {f.glyph}
              </div>
              <h3 className="text-lg font-bold">{f.title}</h3>
              <p className="mt-2 leading-relaxed text-mute">{f.body}</p>
            </article>
          ))}
        </div>
      </div>
    </section>
  );
}

function Editor() {
  return (
    <section id="editor" className="scroll-mt-16 border-t border-white/5 bg-ink-2/50">
      <div className="mx-auto grid max-w-6xl grid-cols-1 items-center gap-12 px-5 py-24 sm:py-32 lg:grid-cols-[1fr_1.55fr]">
        <div>
          <SectionHead eyebrow="Editor" title="Open the file Claude just changed.">
            <K>⌘O</K> opens a text editor in a new tab, for the folder you're in. It's the same app, so it needs no setup.
          </SectionHead>
          <ul className="mt-8 space-y-3 text-mute">
            {[
              "The folder's file tree sits on the right. Click to switch files, drag the divider to resize it.",
              "Highlighting for Rust, TypeScript, Python, Go, shell, Markdown and the other common languages.",
              "When Claude edits the open file and you have no unsaved edits, it reloads.",
              "Close the tab with unsaved edits and they're kept, waiting for you next time.",
            ].map((line) => (
              <li key={line} className="flex gap-3">
                <span className="mt-[0.55em] size-1.5 shrink-0 rounded-full bg-lime" />
                <span>{line}</span>
              </li>
            ))}
          </ul>
          <p className="mt-6 text-sm text-dim">
            Runs in any terminal too, as <Code>huckit edit</Code>.
          </p>
        </div>
        <Screenshot
          name="Huckit-Text-Editor"
          alt="The Huckit editor open on src/claude.rs, with Rust highlighting and the project's file tree on the right."
          className="-mx-3 lg:-mr-10"
        />
      </div>
    </section>
  );
}

function Fork() {
  return (
    // On lime, the logo turns ink: mark, word and sparkle.
    <section
      id="fork"
      className="relative scroll-mt-16 overflow-hidden bg-lime text-ink [--logo-mark:var(--color-ink)] [--logo-word:var(--color-ink)]"
    >
      <Logo variant="mark" title="" className="pointer-events-none absolute -right-24 -bottom-24 h-[420px] w-auto opacity-[0.07]" />
      <div className="relative mx-auto grid max-w-6xl items-center gap-14 px-5 py-24 sm:py-32 lg:grid-cols-[1.1fr_1fr] grid-cols-1">
        <div>
          <Logo variant="mark" title="" className="mb-8 h-12 w-auto" />
          <p className="mb-3 font-mono text-xs tracking-[0.2em] uppercase opacity-70">One-key forking</p>
          <h2 className="text-4xl leading-[1.02] font-extrabold tracking-tight italic sm:text-6xl">
            Send the wild idea. Keep the safe one.
          </h2>
          <p className="mt-6 max-w-xl text-lg text-ink/75">
            <K tone="ink">⌘D</K> forks the current Claude session into a new tab in the same folder, after asking what to
            call it. The fork gets the whole conversation and its own session ID. The original's transcript is
            untouched, so both can carry on.
          </p>
          <pre className="mt-8 overflow-x-auto rounded-xl bg-ink/[0.08] p-4 font-mono text-[13px] leading-6 text-ink/80">
            <span className="text-ink/45"># what ⌘D runs in the new tab</span>
            {"\n"}claude --resume <b>&lt;parent&gt;</b> --fork-session --session-id <b>&lt;child&gt;</b>
          </pre>
        </div>
        <ForkDemo />
      </div>
    </section>
  );
}

const STATES: { icon: React.ReactNode; label: string; body: string }[] = [
  { icon: <Spinner />, label: "Working", body: "Claude is mid-turn." },
  { icon: "◆", label: "Waiting on you", body: "A permission prompt, or it's idle and wants an answer." },
  { icon: "✓", label: "Finished", body: "It wrapped up while you were in another tab." },
  { icon: "✻", label: "Idle", body: "A Claude session with nothing going on." },
  { icon: "$", label: "Shell", body: "A plain shell." },
];

function Status() {
  return (
    <section className="border-t border-white/5">
      <div className="mx-auto grid max-w-6xl gap-14 px-5 py-24 sm:py-32 lg:grid-cols-[1fr_1.1fr] grid-cols-1">
        <SectionHead eyebrow="Status" title="See which Claude needs you.">
          Huckit starts each Claude with hooks that report what it's doing, so the sidebar always knows. The hooks also
          follow the live session ID across <Code>/clear</Code>, so a fork forks what's on screen.
        </SectionHead>
        <ul className="divide-y divide-line self-center rounded-2xl border border-line bg-ink-2">
          {STATES.map((s) => (
            <li key={s.label} className="flex items-center gap-5 px-6 py-4">
              <span className="grid size-10 shrink-0 place-content-center rounded-lg bg-ink font-mono text-lg text-lime ring-1 ring-line">
                {s.icon}
              </span>
              <span>
                <span className="block font-semibold">{s.label}</span>
                <span className="text-sm text-mute">{s.body}</span>
              </span>
            </li>
          ))}
        </ul>
      </div>
    </section>
  );
}

const KEYS: [string[], string][] = [
  [["⌘T"], "New shell in this tab's folder"],
  [["⌘E"], "New Claude session in this tab's folder"],
  [["⌘⇧E"], "New Claude session in a new git worktree"],
  [["⌘R"], "Resume a past Claude session here"],
  [["⌘N"], "New shell anywhere: recent folders first"],
  [["⌘D"], "Fork this Claude session into a new tab"],
  [["⌘P"], "Everything you asked this session"],
  [["⌘O"], "Edit files in this folder"],
  [["⌘1", "⌘9"], "Jump to a folder"],
  [["⌃Tab", "⌃⇧Tab"], "Next or previous folder"],
  [["⌘⇧]", "⌘⇧["], "Next or previous tab in this folder"],
  [["⌘-click"], "Open the link under the pointer"],
];

function Keys() {
  return (
    <section id="keys" className="scroll-mt-16 border-t border-white/5 bg-ink-2/50">
      <div className="mx-auto max-w-6xl px-5 py-24 sm:py-32">
        <SectionHead eyebrow="Keys" title="Hands stay on the keyboard." />
        <dl className="mt-12 grid gap-x-10 sm:grid-cols-2 grid-cols-1">
          {KEYS.map(([keys, does]) => (
            <div key={does} className="flex items-center justify-between gap-4 border-b border-line py-3.5">
              <dt className="text-mute">{does}</dt>
              <dd className="flex shrink-0 items-center gap-1.5 text-sm text-dim">
                {keys.map((k, i) => (
                  <span key={k} className="flex items-center gap-1.5">
                    {i > 0 && <span>{k === "⌘9" ? "…" : "/"}</span>}
                    <K>{k}</K>
                  </span>
                ))}
              </dd>
            </div>
          ))}
        </dl>
      </div>
    </section>
  );
}

function Install() {
  return (
    <section id="install" className="scroll-mt-16 border-t border-white/5">
      <div className="mx-auto grid max-w-6xl items-center gap-14 px-5 py-24 sm:py-32 lg:grid-cols-[1fr_auto] grid-cols-1">
        <div>
          <SectionHead eyebrow="Install" title="Strap in: three steps, then updates come to you." />
          <ol className="mt-10 space-y-6">
            {[
              <>
                Download <Code>Huckit-&lt;version&gt;-arm64.dmg</Code> from{" "}
                <a href={RELEASES} className="text-lime underline-offset-4 hover:underline">
                  Releases
                </a>
                .
              </>,
              <>
                Open the disk image and drag <b className="text-paper">Huckit</b> onto <b className="text-paper">Applications</b>.
              </>,
              <>Open Huckit. It's signed and notarized by Apple, so it opens without a warning.</>,
            ].map((step, i) => (
              <li key={i} className="flex gap-5">
                <span className="grid size-9 shrink-0 place-content-center rounded-full bg-lime font-bold text-ink italic">
                  {i + 1}
                </span>
                <p className="pt-1.5 text-lg text-mute">{step}</p>
              </li>
            ))}
          </ol>
          <p className="mt-10 max-w-xl text-sm leading-relaxed text-dim">
            Needs an Apple silicon Mac on macOS 12 or later. Claude sessions need{" "}
            <a href="https://code.claude.com/docs/en/overview" className="text-mute underline underline-offset-4 hover:text-paper">
              Claude Code
            </a>{" "}
            installed, with <Code>claude</Code> on your PATH. Huckit is beta software: expect some rough edges, and send bug
            reports and ideas to{" "}
            <a href={`${REPO}/issues`} className="text-mute underline underline-offset-4 hover:text-paper">
              Issues
            </a>
            .
          </p>
        </div>

        {/* The app icon, drawn from the same vector as the favicon */}
        <div className="mx-auto flex flex-col items-center gap-6">
          <div className="relative grid size-52 place-content-center rounded-[46px] bg-gradient-to-b from-[#22231f] to-ink shadow-[0_30px_80px_-20px_rgb(206_249_50/0.25)] ring-1 ring-white/10">
            <Logo variant="mark" title="" className="h-[92px] w-auto" />
            <Sparkle className="absolute top-[34px] right-[34px] size-[24px] text-lime" />
          </div>
          <a
            href={DMG_URL}
            className="inline-flex items-center gap-2.5 rounded-full bg-lime px-6 py-3 font-bold text-ink transition hover:bg-lime-deep"
          >
            <DownloadGlyph />
            Download for Mac
          </a>
        </div>
      </div>
    </section>
  );
}

function Footer() {
  return (
    // In the footer the logo goes quiet, with only the sparkle left lime.
    <footer className="border-t border-white/5 [--logo-mark:var(--color-dim)] [--logo-spark:var(--color-lime)] [--logo-word:var(--color-dim)]">
      <div className="mx-auto flex max-w-6xl flex-col items-start gap-8 px-5 py-12 sm:flex-row sm:items-center sm:justify-between">
        <Logo className="h-6 w-auto" />
        <div className="flex flex-wrap gap-x-6 gap-y-2 text-sm text-dim">
          <a href={REPO} className="hover:text-paper">
            GitHub
          </a>
          <a href={RELEASES} className="hover:text-paper">
            Releases
          </a>
          <a href={`${REPO}/issues`} className="hover:text-paper">
            Issues
          </a>
        </div>
      </div>
      <p className="mx-auto max-w-6xl px-5 pb-10 text-xs text-dim/70">
        Claude Code is made by Anthropic. Huckit is an independent project and isn't affiliated with Anthropic.
      </p>
    </footer>
  );
}

function Code({ children }: { children: React.ReactNode }) {
  return <code className="rounded bg-ink-3 px-1.5 whitespace-nowrap py-0.5 font-mono text-[0.85em] text-paper ring-1 ring-line">{children}</code>;
}

function K({ children, tone }: { children: React.ReactNode; tone?: "ink" }) {
  return (
    <kbd className={tone === "ink" ? "kbd border-ink/25 bg-ink/10 text-ink" : "kbd"}>{children}</kbd>
  );
}

function Sparkle({ className }: { className?: string }) {
  return (
    <svg viewBox="-1 -1 2 2" className={className} aria-hidden>
      <path
        className="logo-spark"
        fill="currentColor"
        d="M0 -1C0 -0.39 0.39 0 1 0C0.39 0 0 0.39 0 1C0 0.39 -0.39 0 -1 0C-0.39 0 0 -0.39 0 -1Z"
      />
    </svg>
  );
}

function DownloadGlyph() {
  return (
    <svg viewBox="0 0 20 20" className="size-[18px]" aria-hidden fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round">
      <path d="M10 3v10M5.5 8.5 10 13l4.5-4.5M4 17h12" />
    </svg>
  );
}
