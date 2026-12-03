import { BAR, LEGS, LOCKUP_VIEWBOX, MARK_VIEWBOX, SPARKLE, WORD } from "~/brand/geometry";

type Props = {
  /** "lockup" is H + huckit + sparkle; "mark" is the H alone. */
  variant?: "lockup" | "mark";
  className?: string;
  /** Accessible name. Pass "" when the logo sits beside visible text that already says Huckit. */
  title?: string;
};

/**
 * The Huckit logo as inline SVG, so each place it appears can recolor it.
 *
 * Colors come from CSS custom properties, set on the logo or any ancestor:
 *   --logo-mark   the H (default: lime)
 *   --logo-word   "huckit" (default: currentColor)
 *   --logo-spark  the sparkle (default: the mark's color)
 * The slot where the H's bar meets its right leg is a hole, not a dark line,
 * so the logo reads on dark, light and lime backgrounds alike.
 */
export function Logo({ variant = "lockup", className, title = "Huckit" }: Props) {
  const label = title ? { role: "img", "aria-label": title } : { "aria-hidden": true };
  const mark = "var(--logo-mark, var(--color-lime))";
  return (
    <svg
      viewBox={variant === "mark" ? MARK_VIEWBOX : LOCKUP_VIEWBOX}
      className={className}
      xmlns="http://www.w3.org/2000/svg"
      {...label}
    >
      <path d={LEGS} fill={mark} fillRule="evenodd" />
      <path d={BAR} fill={mark} />
      {variant === "lockup" && (
        <>
          <path d={WORD} fill="var(--logo-word, currentColor)" />
          <path d={SPARKLE} fill={`var(--logo-spark, ${mark})`} className="logo-spark" />
        </>
      )}
    </svg>
  );
}
