// Writes the static logo files in public/ from app/brand/geometry.ts:
//   favicon.svg, favicon.ico, apple-touch-icon.png, og.png and public/brand/*.svg,
//   and each blog post's social card, public/cards/<slug>.png.
// The PNGs are rendered with headless Chrome, so this runs on a Mac with Chrome
// installed (set CHROME to another binary if needed). The outputs are committed;
// Vercel never runs this. Usage: npm run brand
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { cardPath, longDate, POSTS } from "../app/blog/posts.ts";
import { BAR, LEGS, LOCKUP_VIEWBOX, MARK_VIEWBOX, SPARKLE, WORD } from "../app/brand/geometry.ts";

const LIME = "#CEF932";
const INK = "#0D0D0B";
const PAPER = "#F4F4EE";
// The app icon's tile, top to bottom (scripts/make-icon.py in the repo root).
const TILE_TOP = "#22231F";
const TILE_BOTTOM = "#0D0D0B";

const CHROME = process.env.CHROME ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const PUBLIC = new URL("../public/", import.meta.url).pathname;

function svg(viewBox: string, body: string, attrs = "") {
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${viewBox}"${attrs}>${body}</svg>\n`;
}

function mark(color: string) {
  return `<path d="${LEGS}" fill="${color}" fill-rule="evenodd"/><path d="${BAR}" fill="${color}"/>`;
}

function lockup(markColor: string, wordColor: string, sparkColor = markColor) {
  return mark(markColor) + `<path d="${WORD}" fill="${wordColor}"/><path d="${SPARKLE}" fill="${sparkColor}"/>`;
}

/** An astroid sparkle, the same curve as SPARKLE, at any centre and radius. */
function sparkle(cx: number, cy: number, r: number, fill: string) {
  const k = 0.61 * r;
  const p = (x: number, y: number) => `${+x.toFixed(1)} ${+y.toFixed(1)}`;
  return (
    `<path fill="${fill}" d="M${p(cx, cy - r)} C${p(cx, cy - k)} ${p(cx + k, cy)} ${p(cx + r, cy)} ` +
    `C${p(cx + k, cy)} ${p(cx, cy + k)} ${p(cx, cy + r)} C${p(cx, cy + k)} ${p(cx - k, cy)} ${p(cx - r, cy)} ` +
    `C${p(cx - k, cy)} ${p(cx, cy - k)} ${p(cx, cy - r)}Z"/>`
  );
}

/**
 * The app icon on its 1024 grid: the H scaled 1.37 about the tile's centre and
 * the sparkle top right, as make-icon.py places them. `rounded` false gives a
 * full-bleed square (iOS rounds apple-touch-icon itself).
 */
function appIcon(rounded: boolean) {
  // The centre of the H's box in MARK_VIEWBOX.
  const [x, y, w, h] = MARK_VIEWBOX.split(" ").map(Number);
  const [mx, my] = [x + w / 2, y + h / 2];
  const tile = rounded
    ? `<rect x="100" y="100" width="824" height="824" rx="185" fill="url(#g)"/>`
    : `<rect x="100" y="100" width="824" height="824" fill="url(#g)"/>`;
  return (
    `<defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1">` +
    `<stop offset="0" stop-color="${TILE_TOP}"/><stop offset="1" stop-color="${TILE_BOTTOM}"/></linearGradient></defs>` +
    tile +
    `<g transform="translate(512 512) scale(1.37) translate(${-mx} ${-my})">${mark(LIME)}</g>` +
    sparkle(831.2, 286, 46.6, LIME)
  );
}

const files: Record<string, string> = {
  // The tile fills the favicon: the 1024 grid's shadow margin is cropped off.
  "favicon.svg": svg("100 100 824 824", appIcon(true)),
  "brand/huckit-app-icon.svg": svg("0 0 1024 1024", appIcon(true)),
  "brand/huckit-lockup-on-dark.svg": svg(LOCKUP_VIEWBOX, lockup(LIME, PAPER)),
  "brand/huckit-lockup-on-light.svg": svg(LOCKUP_VIEWBOX, lockup(INK, INK, INK)),
  "brand/huckit-mark-lime.svg": svg(MARK_VIEWBOX, mark(LIME)),
  "brand/huckit-mark-ink.svg": svg(MARK_VIEWBOX, mark(INK)),
};

mkdirSync(join(PUBLIC, "brand"), { recursive: true });
for (const [name, body] of Object.entries(files)) writeFileSync(join(PUBLIC, name), body);

// Raster files, rendered from the same SVG by headless Chrome.
const work = mkdtempSync(join(tmpdir(), "huckit-brand-"));
function render(name: string, width: number, height: number, html: string) {
  const page = join(work, `${name}.html`);
  const out = join(work, `${name}.png`);
  writeFileSync(page, `<!doctype html><html><body style="margin:0;background:transparent">${html}</body></html>`);
  execFileSync(
    CHROME,
    [
      "--headless=new",
      "--disable-gpu",
      "--hide-scrollbars",
      // Wait for web fonts and images before capturing.
      "--virtual-time-budget=3000",
      "--default-background-color=00000000",
      `--window-size=${width},${height}`,
      `--screenshot=${out}`,
      `file://${page}`,
    ],
    { stdio: "ignore" },
  );
  return readFileSync(out);
}

const squareIcon = (size: number, rounded: boolean) =>
  render(
    `icon-${size}`,
    size,
    size,
    svg("100 100 824 824", appIcon(rounded), ` width="${size}" height="${size}" style="display:block"`),
  );

writeFileSync(join(PUBLIC, "apple-touch-icon.png"), squareIcon(180, false));

// favicon.ico for browsers and tools that only ask for /favicon.ico: one 32px PNG inside an ICO wrapper.
const png32 = squareIcon(32, true);
const ico = Buffer.alloc(22);
ico.writeUInt16LE(0, 0); // reserved
ico.writeUInt16LE(1, 2); // type: icon
ico.writeUInt16LE(1, 4); // one image
ico.writeUInt8(32, 6); // width
ico.writeUInt8(32, 7); // height
ico.writeUInt8(0, 8); // no palette
ico.writeUInt8(0, 9); // reserved
ico.writeUInt16LE(1, 10); // colour planes
ico.writeUInt16LE(32, 12); // bits per pixel
ico.writeUInt32LE(png32.length, 14);
ico.writeUInt32LE(22, 18); // offset of the image
writeFileSync(join(PUBLIC, "favicon.ico"), Buffer.concat([ico, png32]));

// The social card: the hero's headline in Archivo beside the hero screenshot,
// which runs off the right and bottom edges so the sidebar reads at card size.
const ARCHIVO = new URL("../node_modules/@fontsource-variable/archivo/files/", import.meta.url).href;
const MONO = new URL("../node_modules/@fontsource-variable/jetbrains-mono/files/", import.meta.url).href;
const FONTS = `<style>
    @font-face { font-family: Archivo; font-weight: 100 900; font-style: normal; src: url(${ARCHIVO}archivo-latin-wght-normal.woff2); }
    @font-face { font-family: Archivo; font-weight: 100 900; font-style: italic; src: url(${ARCHIVO}archivo-latin-wght-italic.woff2); }
    @font-face { font-family: Mono; font-weight: 100 800; src: url(${MONO}jetbrains-mono-latin-wght-normal.woff2); }
  </style>`;
const SHOT = new URL("../public/screenshots/Huckit-Multiple-Claude-Session-Management.png", import.meta.url).href;
const og = render(
  "og",
  1200,
  630,
  `${FONTS}
  <div style="position:relative;width:1200px;height:630px;overflow:hidden;background:radial-gradient(90% 120% at 0% 0%, #1c1d19 0%, ${INK} 65%);font-family:Archivo,sans-serif">
    <div style="position:absolute;right:-180px;top:40px;width:820px;height:600px;border-radius:50%;background:rgb(206 249 50 / 0.09);filter:blur(80px)"></div>
    <img src="${SHOT}" style="position:absolute;left:560px;top:52px;width:800px;display:block">
    <div style="position:absolute;left:68px;top:64px;bottom:64px;width:470px;display:flex;flex-direction:column;justify-content:space-between">
      ${svg(LOCKUP_VIEWBOX, lockup(LIME, PAPER), ` width="250" style="display:block"`)}
      <div style="color:${PAPER};font-size:68px;line-height:0.98;font-weight:800;font-style:italic;letter-spacing:-0.025em">Send every Claude.<br><span style="color:${LIME}">Stay in control.</span></div>
      <div style="color:#a3a49a;font-size:27px;line-height:1.3">A macOS terminal for running many Claude Code sessions at once.</div>
    </div>
  </div>`,
);
writeFileSync(join(PUBLIC, "og.png"), og);

// Each blog post's social card, for Slack, iMessage and the rest: the lockup,
// the title and the date on the left. A title "Headline: the rest" is set as a
// big headline with the rest under it in lime. The post's art, art/<slug>.png
// (made by an image model, kept free of text), fills the right and fades into
// the ink behind the words; a post without art gets the H, large and faint.
const escape = (t: string) => t.replace(/&/g, "&amp;").replace(/</g, "&lt;");
mkdirSync(join(PUBLIC, "cards"), { recursive: true });
for (const post of POSTS) {
  const artFile = new URL(`../art/${post.slug}.png`, import.meta.url);
  const art = existsSync(artFile)
    ? `<img src="${artFile.href}" style="position:absolute;right:0;top:0;width:820px;height:630px;object-fit:cover;object-position:85% 50%;display:block">
       <div style="position:absolute;right:0;top:0;width:820px;height:630px;background:linear-gradient(90deg, ${INK} 0%, rgb(13 13 11 / 0.9) 18%, rgb(13 13 11 / 0) 50%)"></div>`
    : `<div style="position:absolute;right:-160px;top:0;width:820px;height:600px;border-radius:50%;background:rgb(206 249 50 / 0.08);filter:blur(80px)"></div>
       ${svg(MARK_VIEWBOX, mark(LIME), ` height="720" style="position:absolute;right:-120px;top:-45px;opacity:0.07;display:block"`)}`;
  const cut = post.title.indexOf(": ");
  const [head, rest] = cut > 0 ? [post.title.slice(0, cut), post.title.slice(cut + 2)] : [post.title, ""];
  const deck = rest && rest[0].toUpperCase() + rest.slice(1);
  const card = render(
    `card-${post.slug}`,
    1200,
    630,
    `${FONTS}
    <div style="position:relative;width:1200px;height:630px;overflow:hidden;background:radial-gradient(90% 120% at 0% 0%, #1c1d19 0%, ${INK} 65%);font-family:Archivo,sans-serif">
      ${art}
      <div style="position:absolute;left:68px;top:60px;bottom:60px;width:600px;display:flex;flex-direction:column;justify-content:space-between">
        <div style="display:flex;align-items:center;gap:22px">
          ${svg(LOCKUP_VIEWBOX, lockup(LIME, PAPER), ` width="200" style="display:block"`)}
          <span style="font-family:Mono;font-size:20px;letter-spacing:0.2em;color:${LIME};text-transform:uppercase;padding-top:6px">Blog</span>
        </div>
        <div>
          <div style="color:${PAPER};font-size:${head.length > 26 ? 66 : 84}px;line-height:0.96;font-weight:800;font-style:italic;letter-spacing:-0.025em">${escape(head)}</div>
          ${deck ? `<div style="margin-top:22px;color:${LIME};font-size:36px;line-height:1.08;font-weight:800;font-style:italic;letter-spacing:-0.015em">${escape(deck)}</div>` : ""}
        </div>
        <div style="font-family:Mono;font-size:20px;color:#a3a49a">${longDate(post.date)} · ${post.minutes} min read · huckit.dev</div>
      </div>
    </div>`,
  );
  writeFileSync(join(PUBLIC, cardPath(post.slug)), card);
}

rmSync(work, { recursive: true, force: true });
console.log(`wrote ${Object.keys(files).length + 3 + POSTS.length} files to ${PUBLIC}`);
