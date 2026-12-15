import type { Route } from "./+types/blog-post";
import { BODIES } from "~/blog/bodies";
import { cardPath, longDate, POSTS } from "~/blog/posts";
import { Footer, Nav } from "~/components/SiteChrome";

// Posts are prerendered from POSTS (react-router.config.ts), with no loader:
// the page is static and reads its post straight from the list.
function find(slug: string | undefined) {
  return POSTS.find((p) => p.slug === slug);
}

export function meta({ params }: Route.MetaArgs) {
  const post = find(params.slug);
  if (!post) return [{ title: "Not found · Huckit" }];
  const url = `${__SITE_URL__}/blog/${post.slug}`;
  const image = `${__SITE_URL__}${cardPath(post.slug)}`;
  return [
    { title: post.seoTitle },
    { name: "description", content: post.description },
    ...(__SITE_URL__ ? [{ tagName: "link", rel: "canonical", href: url }] : []),
    { property: "og:type", content: "article" },
    { property: "og:site_name", content: "Huckit" },
    { property: "og:title", content: post.title },
    { property: "og:description", content: post.description },
    { property: "og:image", content: image },
    { property: "og:image:width", content: "1200" },
    { property: "og:image:height", content: "630" },
    { property: "og:image:alt", content: post.imageAlt },
    { property: "article:published_time", content: post.date },
    ...(__SITE_URL__ ? [{ property: "og:url", content: url }] : []),
    { name: "twitter:card", content: "summary_large_image" },
    { name: "twitter:title", content: post.title },
    { name: "twitter:description", content: post.description },
    { name: "twitter:image", content: image },
    { name: "twitter:image:alt", content: post.imageAlt },
    {
      "script:ld+json": {
        "@context": "https://schema.org",
        "@type": "BlogPosting",
        headline: post.title,
        description: post.description,
        datePublished: post.date,
        publisher: { "@type": "Organization", name: "Huckit" },
        ...(__SITE_URL__ ? { url, image, mainEntityOfPage: url } : {}),
      },
    },
  ];
}

export default function BlogPost({ params }: Route.ComponentProps) {
  const post = find(params.slug);
  const Body = post && BODIES[post.slug];
  return (
    <>
      <Nav />
      <main className="mx-auto max-w-3xl px-5 pt-16 pb-24 sm:pt-24">
        {post && Body ? (
          <article>
            <a href="/blog" className="font-mono text-xs tracking-[0.2em] text-lime uppercase hover:underline">
              ← Blog
            </a>
            <h1 className="mt-6 text-4xl leading-[1.02] font-extrabold tracking-tight italic sm:text-5xl">{post.title}</h1>
            <p className="mt-5 font-mono text-xs text-dim">
              <time dateTime={post.date}>{longDate(post.date)}</time> · {post.minutes} min read
            </p>
            <div className="post mt-10">
              <Body />
            </div>
          </article>
        ) : (
          <div className="py-24 text-center">
            <h1 className="text-4xl font-extrabold italic">Not found</h1>
            <p className="mt-4 text-mute">There's no post at this address.</p>
            <a href="/blog" className="mt-6 inline-block text-lime underline underline-offset-4">
              All posts
            </a>
          </div>
        )}
      </main>
      <Footer />
    </>
  );
}
