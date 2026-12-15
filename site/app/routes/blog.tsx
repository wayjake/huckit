import type { Route } from "./+types/blog";
import { longDate, POSTS } from "~/blog/posts";
import { Footer, Nav } from "~/components/SiteChrome";

const TITLE = "Blog · Huckit";
const DESCRIPTION = "Notes from building Huckit, a macOS terminal for running many Claude Code sessions at once.";

export function meta({}: Route.MetaArgs) {
  const url = `${__SITE_URL__}/blog`;
  return [
    { title: TITLE },
    { name: "description", content: DESCRIPTION },
    ...(__SITE_URL__ ? [{ tagName: "link", rel: "canonical", href: url }] : []),
    { property: "og:type", content: "website" },
    { property: "og:site_name", content: "Huckit" },
    { property: "og:title", content: TITLE },
    { property: "og:description", content: DESCRIPTION },
    { property: "og:image", content: `${__SITE_URL__}/og.png` },
    ...(__SITE_URL__ ? [{ property: "og:url", content: url }] : []),
    { name: "twitter:card", content: "summary_large_image" },
  ];
}

export default function Blog() {
  return (
    <>
      <Nav />
      <main className="mx-auto max-w-3xl px-5 pt-16 pb-24 sm:pt-24">
        <p className="mb-3 font-mono text-xs tracking-[0.2em] text-lime uppercase">Blog</p>
        <h1 className="text-5xl leading-[0.95] font-extrabold tracking-tight italic sm:text-6xl">Notes from the build.</h1>
        <p className="mt-5 max-w-2xl text-lg text-mute">
          What we're making, why it works the way it does, and what we learn along the way.
        </p>
        <ul className="mt-14 divide-y divide-line border-y border-line">
          {POSTS.map((post) => (
            <li key={post.slug}>
              <a href={`/blog/${post.slug}`} className="group block py-8">
                <p className="font-mono text-xs text-dim">
                  <time dateTime={post.date}>{longDate(post.date)}</time> · {post.minutes} min read
                </p>
                <h2 className="mt-2 text-2xl leading-tight font-bold text-paper transition group-hover:text-lime sm:text-3xl">
                  {post.title}
                </h2>
                <p className="mt-3 text-mute">{post.description}</p>
              </a>
            </li>
          ))}
        </ul>
      </main>
      <Footer />
    </>
  );
}
