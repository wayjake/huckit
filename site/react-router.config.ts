import type { Config } from "@react-router/dev/config";

import { POSTS } from "./app/blog/posts";

// A static site: no server at runtime. The home page is prerendered to
// build/client/index.html at build time, and Vercel serves build/client as
// static files (see vercel.json). So is the blog: its index and every post in
// app/blog/posts.ts. robots.txt and sitemap.xml are resource routes,
// prerendered to files the same way.
export default {
  ssr: false,
  prerender: ["/", "/blog", ...POSTS.map((p) => `/blog/${p.slug}`), "/robots.txt", "/sitemap.xml"],
} satisfies Config;
