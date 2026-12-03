# huckit-site

The Huckit marketing page: one prerendered page, built with React Router (framework mode, `ssr: false`) and Tailwind v4.

```sh
npm install
npm run dev         # http://localhost:5173
npm run typecheck
npm run build       # writes build/client/index.html and the static assets
```

## Deploying on Vercel

Import the `huckit` repo and set **Root Directory** to `site`. `vercel.json` sets the rest: it builds with `npm run build`, serves `build/client` as static files.

The social card (`og:image`) needs an absolute URL. The build uses Vercel's production domain automatically; set `SITE_URL` (for example `https://huckit.dev`) in the project's environment variables once there's a custom domain.

## Releases

The Download buttons fetch the disk image for the version in `app/release.ts` directly. Bump it there after publishing a new release on GitHub.

## The logo

`app/brand/geometry.ts` is the one source for the logo: the H from `scripts/make-icon.py` (the app icon), the "huckit" letters traced from `assets/logo.png`, and the sparkle. Everything else is drawn from it:

- `<Logo>` (`app/components/Logo.tsx`) draws it inline. Its colors come from `--logo-mark`, `--logo-word` and `--logo-spark`, so each section sets its own: lime and off-white in the nav, ink on the lime section, grey with a lime sparkle in the footer.
- `npm run brand` writes the static files in `public/`: `favicon.svg`, `favicon.ico`, `apple-touch-icon.png`, `og.png`, and `public/brand/` (the lockup for dark and light backgrounds, the H alone, the app icon). The PNGs are rendered with headless Chrome. Commit the results; Vercel doesn't run this.
