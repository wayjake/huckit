// robots.txt, written at build time (see react-router.config.ts). The sitemap
// line needs the absolute origin, so it's left out of local builds.
export function loader() {
  const lines = ["User-agent: *", "Allow: /"];
  if (__SITE_URL__) lines.push("", `Sitemap: ${__SITE_URL__}/sitemap.xml`);
  return new Response(lines.join("\n") + "\n", { headers: { "Content-Type": "text/plain; charset=utf-8" } });
}
