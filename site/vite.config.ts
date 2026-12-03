import { reactRouter } from "@react-router/dev/vite";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "vite";

// The site's own origin, for the social card's absolute URL. Set SITE_URL once
// there's a custom domain; until then Vercel's production domain is used.
const siteUrl =
  process.env.SITE_URL ??
  (process.env.VERCEL_PROJECT_PRODUCTION_URL ? `https://${process.env.VERCEL_PROJECT_PRODUCTION_URL}` : "");

export default defineConfig({
  plugins: [tailwindcss(), reactRouter()],
  define: {
    __SITE_URL__: JSON.stringify(siteUrl.replace(/\/$/, "")),
  },
  resolve: {
    tsconfigPaths: true,
  },
});
