type Props = {
  /** File name, without extension, in public/screenshots/ (a .webp and a .png). */
  name: string;
  alt: string;
  /** Load it first: for the screenshot at the top of the page. */
  priority?: boolean;
  className?: string;
};

/**
 * A window capture from the app. The images carry macOS's window shadow on a
 * transparent background, so they sit on any section without a frame.
 * All captures are 1307×1080.
 */
export function Screenshot({ name, alt, priority, className }: Props) {
  return (
    <picture className={`relative block ${className ?? ""}`}>
      <source srcSet={`/screenshots/${name}.webp`} type="image/webp" />
      <img
        src={`/screenshots/${name}.png`}
        alt={alt}
        width={1307}
        height={1080}
        loading={priority ? "eager" : "lazy"}
        fetchPriority={priority ? "high" : "auto"}
        decoding="async"
        className="block h-auto w-full"
      />
    </picture>
  );
}
