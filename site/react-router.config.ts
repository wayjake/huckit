import type { Config } from "@react-router/dev/config";

// A static one-pager: no server at runtime. The page is prerendered to
// build/client/index.html at build time, and Vercel serves build/client as
// static files (see vercel.json).
export default {
  ssr: false,
  prerender: ["/"],
} satisfies Config;
