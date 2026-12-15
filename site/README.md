# huckit-site

The Huckit marketing site: the home page and a blog, prerendered to static files with React Router (framework mode, `ssr: false`) and Tailwind v4.

```sh
npm install
npm run dev         # http://localhost:5173
npm run typecheck
npm run build       # writes build/client/index.html and the static assets
```

## The blog

Posts live in `app/blog/`. To add one:

1. Add its entry at the top of `POSTS` in `app/blog/posts.ts`: the slug (its address, `/blog/<slug>`), the title, a shorter `seoTitle` (under about 60 characters), a description (under about 155), the date, the minutes to read, and `imageAlt`, which describes its social card.
2. Write its text as a component in `app/blog/<slug>.tsx`, and name it in `app/blog/bodies.ts`. Inside it, plain `<p>`, `<h2>`, `<ul>`, `<a>`, `<strong>` and `<em>` are styled by `.post` in `app/app.css`; `className="lede"` makes the opening paragraph larger.

3. Run `npm run brand` to draw its social card, `public/cards/<slug>.png` (1200×630, what Slack and iMessage show for a link). A title written "Headline: the rest" is set as a big headline over the rest in lime. For art on the right, put a text-free picture at `art/<slug>.png` first, wider than tall; without one the card shows the H, large and faint. Commit both.

`react-router.config.ts` prerenders every post in `POSTS`, and the sitemap lists them, so there's nothing else to change. `posts.ts` stays plain data because the build config imports it.

## Deploying on Vercel

Import the `huckit` repo and set **Root Directory** to `site`. `vercel.json` sets the rest: it builds with `npm run build`, serves `build/client` as static files.

The social card (`og:image`), the canonical link and `sitemap.xml` need absolute URLs. The build uses Vercel's production domain (`www.huckit.dev`) automatically; set `SITE_URL` in the project's environment variables to override it. A local build without it writes `og:image` as the relative `/og.png`, which social sites ignore, and leaves out the canonical link, `og:url` and the sitemap's entries.

## SEO

The title, description, social card tags and the `SoftwareApplication` JSON-LD are in `meta()` in `app/routes/home.tsx`. Keep the title under about 60 characters and the description under about 155, or search results cut them off. `robots.txt` and `sitemap.xml` are resource routes (`app/routes/robots.ts`, `app/routes/sitemap.ts`) prerendered to files at build time (the build script deletes the `.data` files React Router writes beside them); add any new page (other than a blog post, which is picked up from `POSTS`) to `prerender` in `react-router.config.ts` and to the sitemap. Each blog post gets its own title, description, canonical link, `og:type` of `article` and `BlogPosting` JSON-LD in `app/routes/blog-post.tsx`.

## Releases

The Download buttons fetch the disk image for the version in `app/release.ts` directly. Bump it there after publishing a new release on GitHub.

## The logo

`app/brand/geometry.ts` is the one source for the logo: the H from `scripts/make-icon.py` (the app icon), the "huckit" letters traced from `assets/logo.png`, and the sparkle. Everything else is drawn from it:

- `<Logo>` (`app/components/Logo.tsx`) draws it inline. Its colors come from `--logo-mark`, `--logo-word` and `--logo-spark`, so each section sets its own: lime and off-white in the nav, ink on the lime section, grey with a lime sparkle in the footer.
- `npm run brand` writes the static files in `public/`: `favicon.svg`, `favicon.ico`, `apple-touch-icon.png`, `og.png` (the social card: the hero headline beside the hero screenshot), and `public/brand/` (the lockup for dark and light backgrounds, the H alone, the app icon). The PNGs are rendered with headless Chrome. Commit the results; Vercel doesn't run this.
