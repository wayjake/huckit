// The blog's posts, newest first. Only plain data here: react-router.config.ts
// reads this list to prerender each post, and sitemap.ts to list them. Each
// post's text is a component in app/blog/<slug>.tsx, named in bodies.ts.

export type Post = {
  /** The post's address: /blog/<slug>. */
  slug: string;
  /** The heading on the page. */
  title: string;
  /** The browser tab and search results: under about 60 characters. */
  seoTitle: string;
  /** Search results and social cards: under about 155 characters. */
  description: string;
  /** YYYY-MM-DD. */
  date: string;
  minutes: number;
};

export const POSTS: Post[] = [
  {
    slug: "encryption-after-ai",
    title: "Encryption after AI: what broke, what didn't, and what we're doing about it",
    seoTitle: "Encryption after AI, and how Huckit approaches it",
    description:
      "AI is finding weaknesses in some encryption. What was announced in December 2026, what it does and doesn't touch, and how Huckit is built around it.",
    date: "2026-12-15",
    minutes: 7,
  },
];

const MONTHS = [
  "January",
  "February",
  "March",
  "April",
  "May",
  "June",
  "July",
  "August",
  "September",
  "October",
  "November",
  "December",
];

/** "December 15, 2026", the same in every time zone. */
export function longDate(date: string): string {
  const [y, m, d] = date.split("-").map(Number);
  return `${MONTHS[m - 1]} ${d}, ${y}`;
}
