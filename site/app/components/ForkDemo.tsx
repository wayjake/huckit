import { useState } from "react";

const NAMES = ["try JWT instead", "keep sessions, add refresh", "spike: passkeys"];

/** A small sidebar where each click on Fork adds a forked tab, like ⌘D in the app. */
export function ForkDemo() {
  const [forks, setForks] = useState<string[]>([]);
  const done = forks.length === NAMES.length;

  return (
    <div className="rounded-2xl bg-ink p-5 font-mono text-[13px] leading-7 text-paper shadow-[0_30px_60px_-20px_rgb(0_0_0/0.45)]">
      <div className="mb-1 flex items-center justify-between px-2">
        <span className="font-bold">web-app</span>
        <span className="text-[10px] text-dim">⌘1</span>
      </div>
      <div className="rounded-md bg-ink-3 px-3 ring-1 ring-line">
        <span className="mr-2 text-mute">✻</span>auth-refactor
        <div className="pb-1 pl-5 text-[11px] leading-5 text-dim">
          <div className="truncate">› move the session checks into middleware</div>
          <div className="truncate">› keep the old cookie name for now</div>
        </div>
      </div>
      <ul aria-live="polite">
        {forks.map((name) => (
          <li key={name} className="animate-[fork-in_320ms_ease-out] px-3">
            <span className="mr-2 text-lime">◆</span>
            {name}
            <span className="ml-2 text-[10px] text-dim">· forked</span>
          </li>
        ))}
      </ul>
      <div className="mt-4 flex items-center gap-3">
        <button
          type="button"
          onClick={() => setForks(done ? [] : [...forks, NAMES[forks.length]])}
          className="inline-flex items-center gap-2 rounded-full bg-lime px-4 py-1.5 font-sans text-sm font-bold text-ink transition hover:bg-lime-deep active:scale-95"
        >
          {done ? "Start over" : "Fork"}
          {!done && <span className="rounded bg-ink/15 px-1.5 font-mono text-xs">⌘D</span>}
        </button>
        <span className="text-[11px] text-dim">
          {forks.length === 0 ? "each fork gets the whole conversation" : `${forks.length + 1} sessions, one history`}
        </span>
      </div>
      <style>{`@keyframes fork-in { from { opacity: 0; transform: translateY(-6px); } to { opacity: 1; transform: none; } }`}</style>
    </div>
  );
}
