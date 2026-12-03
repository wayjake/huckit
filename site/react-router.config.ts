import type { Config } from "@react-router/dev/config";

// A static one-pager: no server at runtime. The page is prerendered to
// build/client/index.html at build time, and Vercel serves build/client as
// static files (see vercel.json). robots.txt and sitemap.xml are resource
// routes, prerendered to files the same way.
export default {
  ssr: false,
  prerender: ["/", "/robots.txt", "/sitemap.xml"],
} satisfies Config;
