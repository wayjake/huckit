// The nav bar and footer every page shares. On the home page the section
// links scroll within the page; elsewhere they go back to it.
import { Logo } from "~/components/Logo";
import { REPO } from "~/release";

const RELEASES = `${REPO}/releases`;

export function Nav({ home = false }: { home?: boolean }) {
  // On the home page "#features" scrolls; elsewhere it's "/#features".
  const at = (hash: string) => (home ? hash : `/${hash}`);
  return (
    <header className="sticky top-0 z-30 border-b border-white/5 bg-ink/75 backdrop-blur-lg">
      <nav className="mx-auto flex h-16 max-w-6xl items-center justify-between px-5">
        {/* Nav: the logo as drawn, lime H and off-white word */}
        <a
          href={home ? "#top" : "/"}
          className="[--logo-word:var(--color-paper)]"
          aria-label={home ? "Huckit, back to top" : "Huckit home"}
        >
          <Logo className="h-7 w-auto" title="" />
        </a>
        <div className="flex items-center gap-1 text-sm sm:gap-2">
          {[
            ["Features", at("#features")],
            ["Editor", at("#editor")],
            ["Forking", at("#fork")],
            ["Keys", at("#keys")],
          ].map(([label, href]) => (
            <a key={href} href={href} className="hidden rounded-full px-3 py-1.5 text-mute transition hover:text-paper md:block">
              {label}
            </a>
          ))}
          <a href="/blog" className="rounded-full px-3 py-1.5 text-mute transition hover:text-paper">
            Blog
          </a>
          <a href={REPO} className="hidden rounded-full px-3 py-1.5 text-mute transition hover:text-paper sm:block">
            GitHub
          </a>
          <a href={at("#install")} className="rounded-full bg-lime px-4 py-1.5 font-semibold text-ink transition hover:bg-lime-deep">
            Download
          </a>
        </div>
      </nav>
    </header>
  );
}

export function Footer() {
  return (
    // In the footer the logo goes quiet, with only the sparkle left lime.
    <footer className="border-t border-white/5 [--logo-mark:var(--color-dim)] [--logo-spark:var(--color-lime)] [--logo-word:var(--color-dim)]">
      <div className="mx-auto flex max-w-6xl flex-col items-start gap-8 px-5 py-12 sm:flex-row sm:items-center sm:justify-between">
        <Logo className="h-6 w-auto" />
        <div className="flex flex-wrap gap-x-6 gap-y-2 text-sm text-dim">
          <a href="/blog" className="hover:text-paper">
            Blog
          </a>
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
