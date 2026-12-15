import { POSTS } from "~/blog/posts";

// sitemap.xml, written at build time (see react-router.config.ts). Sitemaps
// need absolute URLs, so a local build without SITE_URL lists none.
export function loader() {
  const paths = ["/", "/blog", ...POSTS.map((p) => `/blog/${p.slug}`)];
  const pages = __SITE_URL__ ? paths.map((p) => `${__SITE_URL__}${p}`) : [];
  const xml = [
    `<?xml version="1.0" encoding="UTF-8"?>`,
    `<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">`,
    ...pages.map((loc) => `  <url><loc>${loc}</loc></url>`),
    `</urlset>`,
  ].join("\n");
  return new Response(xml + "\n", { headers: { "Content-Type": "application/xml; charset=utf-8" } });
}
