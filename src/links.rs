//! Links in the terminal: ones a program marks up (OSC 8, which Claude Code
//! uses), and plain `http(s)://` and `file://` URLs in the text. ⌘-hover
//! underlines one and ⌘-click opens it.

use std::ops::Range;

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::Term;
use alacritty_terminal::term::cell::Flags;

const SCHEMES: [&str; 3] = ["https://", "http://", "file://"];
/// How far a soft-wrapped line is followed up and down, to keep this cheap.
const MAX_WRAPPED_ROWS: i32 = 12;

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub uri: String,
    /// The cells it covers: a grid line and a half-open column range per row.
    pub spans: Vec<(Line, Range<usize>)>,
}

/// Only these open on click. A program can mark any text as a link to any
/// URI, and other schemes can start apps.
pub fn openable(uri: &str) -> bool {
    let lower = uri.to_ascii_lowercase();
    ["https://", "http://", "file://", "mailto:"].iter().any(|s| lower.starts_with(s))
}

/// The link under `point`, if there is one.
pub fn link_at<T>(term: &Term<T>, point: Point) -> Option<Link> {
    let grid = term.grid();
    let cols = grid.columns();
    let top = -(grid.history_size() as i32);
    let bottom = grid.screen_lines() as i32 - 1;
    if !(top..=bottom).contains(&point.line.0) || point.column.0 >= cols {
        return None;
    }
    let wraps = |line: i32| grid[Line(line)][Column(cols - 1)].flags.contains(Flags::WRAPLINE);

    // The logical line: rows joined by soft wraps.
    let mut first = point.line.0;
    while first > top && first > point.line.0 - MAX_WRAPPED_ROWS && wraps(first - 1) {
        first -= 1;
    }
    let mut last = point.line.0;
    while last < bottom && last < point.line.0 + MAX_WRAPPED_ROWS && wraps(last) {
        last += 1;
    }

    // Its characters, and the cell each came from.
    let mut chars = Vec::new();
    let mut cells: Vec<(Line, usize, usize)> = Vec::new(); // line, column, width
    for line in first..=last {
        let row = &grid[Line(line)];
        for col in 0..cols {
            let cell = &row[Column(col)];
            if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                continue;
            }
            chars.push(cell.c);
            cells.push((Line(line), col, if cell.flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 }));
        }
    }
    // The pointer may be on the right half of a wide character.
    let target = cells.iter().rposition(|&(l, c, _)| l == point.line && c <= point.column.0)?;

    // A program's own link wins over whatever its text looks like.
    let cell_at = |i: usize| &grid[cells[i].0][Column(cells[i].1)];
    if let Some(link) = cell_at(target).hyperlink() {
        let same = |i: usize| cell_at(i).hyperlink().as_ref() == Some(&link);
        let mut start = target;
        while start > 0 && same(start - 1) {
            start -= 1;
        }
        let mut end = target + 1;
        while end < cells.len() && same(end) {
            end += 1;
        }
        return Some(Link { uri: link.uri().to_string(), spans: spans(&cells[start..end]) });
    }

    let range = find_urls(&chars).into_iter().find(|r| r.contains(&target))?;
    let uri: String = chars[range.clone()].iter().collect();
    Some(Link { uri, spans: spans(&cells[range]) })
}

/// Groups cells into one column range per row.
fn spans(cells: &[(Line, usize, usize)]) -> Vec<(Line, Range<usize>)> {
    let mut out: Vec<(Line, Range<usize>)> = Vec::new();
    for &(line, col, width) in cells {
        match out.last_mut() {
            Some((l, range)) if *l == line => range.end = col + width,
            _ => out.push((line, col..col + width)),
        }
    }
    out
}

/// Where URLs are in `chars`, as index ranges.
pub fn find_urls(chars: &[char]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut i = 0;
    'scan: while i < chars.len() {
        // Not inside a word, so "xhttps://" isn't one.
        if i == 0 || !chars[i - 1].is_alphanumeric() {
            for scheme in SCHEMES {
                if !starts_with_ignore_case(&chars[i..], scheme) {
                    continue;
                }
                let body = i + scheme.len();
                let mut end = body;
                while end < chars.len() && url_char(chars[end]) {
                    end += 1;
                }
                end = trim_end(&chars[i..end]) + i;
                if end > body {
                    out.push(i..end);
                    i = end;
                    continue 'scan;
                }
            }
        }
        i += 1;
    }
    out
}

fn starts_with_ignore_case(chars: &[char], prefix: &str) -> bool {
    chars.len() >= prefix.len() && prefix.chars().zip(chars).all(|(p, c)| c.to_ascii_lowercase() == p)
}

fn url_char(c: char) -> bool {
    if c.is_whitespace() || c.is_control() || "<>\"'`{}|\\^".contains(c) {
        return false;
    }
    // Non-ASCII letters can be in a URL; box drawing and quotes can't.
    c.is_ascii() || c.is_alphanumeric()
}

/// Leaves off punctuation that ends a sentence or closes a bracket the URL
/// didn't open: "(see https://x.dev/a)." gives https://x.dev/a.
fn trim_end(url: &[char]) -> usize {
    let mut end = url.len();
    while end > 0 {
        let c = url[end - 1];
        let unbalanced = |open: char, close: char| {
            c == close && url[..end].iter().filter(|&&x| x == close).count() > url[..end].iter().filter(|&&x| x == open).count()
        };
        if ".,;:!?*".contains(c) || unbalanced('(', ')') || unbalanced('[', ']') {
            end -= 1;
        } else {
            break;
        }
    }
    end
}

#[cfg(test)]
mod tests {
    use super::*;

    fn urls(s: &str) -> Vec<String> {
        let chars: Vec<char> = s.chars().collect();
        find_urls(&chars).into_iter().map(|r| chars[r].iter().collect()).collect()
    }

    #[test]
    fn finds_urls_in_text() {
        assert_eq!(urls("see https://github.com/wayjake/nu-shell/releases now"), ["https://github.com/wayjake/nu-shell/releases"]);
        assert_eq!(urls("http://localhost:5173/app?x=1&y=2#top"), ["http://localhost:5173/app?x=1&y=2#top"]);
        assert_eq!(urls("open file:///Users/me/a.txt"), ["file:///Users/me/a.txt"]);
        assert_eq!(urls("two: https://a.dev, https://b.dev."), ["https://a.dev", "https://b.dev"]);
        assert_eq!(urls("HTTPS://A.DEV"), ["HTTPS://A.DEV"]);
    }

    #[test]
    fn trims_what_isnt_the_url() {
        assert_eq!(urls("(see https://x.dev/a)."), ["https://x.dev/a"]);
        assert_eq!(urls("https://en.wikipedia.org/wiki/Rust_(language)"), ["https://en.wikipedia.org/wiki/Rust_(language)"]);
        assert_eq!(urls("[link](https://x.dev/b)"), ["https://x.dev/b"]);
        assert_eq!(urls("\"https://x.dev/c\""), ["https://x.dev/c"]);
        assert_eq!(urls("│ https://x.dev/d │"), ["https://x.dev/d"]);
        assert_eq!(urls("**https://x.dev/e**"), ["https://x.dev/e"]);
    }

    #[test]
    fn ignores_non_urls() {
        assert!(urls("https://").is_empty());
        assert!(urls("xhttps://a.dev").is_empty());
        assert!(urls("ftp://a.dev and plain text").is_empty());
    }

    fn term_with(cols: usize, bytes: &[u8]) -> Term<alacritty_terminal::event::VoidListener> {
        use alacritty_terminal::term::test::TermSize;
        let size = TermSize::new(cols, 5);
        let mut term = Term::new(Default::default(), &size, alacritty_terminal::event::VoidListener);
        let mut parser = alacritty_terminal::vte::ansi::Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new();
        parser.advance(&mut term, bytes);
        term
    }

    fn at(line: i32, col: usize) -> Point {
        Point::new(Line(line), Column(col))
    }

    #[test]
    fn follows_a_url_across_a_soft_wrap() {
        // 20 columns: the URL starts on row 0 and wraps onto row 1.
        let term = term_with(20, b"go https://example.com/abc/def ok");
        let link = link_at(&term, at(1, 3)).unwrap();
        assert_eq!(link.uri, "https://example.com/abc/def");
        assert_eq!(link.spans, [(Line(0), 3..20), (Line(1), 0..10)]);
        assert_eq!(link_at(&term, at(0, 5)).unwrap().uri, link.uri);
        assert!(link_at(&term, at(0, 1)).is_none());
        assert!(link_at(&term, at(1, 12)).is_none());
    }

    #[test]
    fn marked_up_links_use_their_target() {
        let term = term_with(40, b"see \x1b]8;;https://x.dev/real\x1b\\the docs\x1b]8;;\x1b\\ here");
        let link = link_at(&term, at(0, 6)).unwrap();
        assert_eq!(link.uri, "https://x.dev/real");
        assert_eq!(link.spans, [(Line(0), 4..12)]);
        assert!(link_at(&term, at(0, 14)).is_none());
    }

    #[test]
    fn only_safe_schemes_open() {
        assert!(openable("https://x.dev"));
        assert!(openable("mailto:a@b.c"));
        assert!(openable("file:///tmp/x"));
        assert!(!openable("x-man-page://ls"));
        assert!(!openable("ssh://host"));
    }
}
