import { useEffect, useState } from "react";

const FRAMES = "⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏";

/** The braille spinner Huckit shows beside a Claude tab that's working. */
export function Spinner({ className }: { className?: string }) {
  const [i, setI] = useState(0);
  useEffect(() => {
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const id = window.setInterval(() => setI((n) => (n + 1) % FRAMES.length), 90);
    return () => window.clearInterval(id);
  }, []);
  return (
    <span className={className} aria-label="working">
      {FRAMES[i]}
    </span>
  );
}
