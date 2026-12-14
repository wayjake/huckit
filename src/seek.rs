//! Finding where you asked something, on screen or in scrollback.
//!
//! Claude prints each prompt you sent as a `❯ text` row (`> text` in older
//! versions). The fullscreen renderer keeps the conversation in the alternate
//! screen, where we can't read it directly; the app scrolls Claude's own view
//! with wheel events and checks the screen after each step. These helpers
//! read one screen and say whether the prompt is on it, and if not, which way
//! to go.

/// What we look for: the first line of the prompt, whitespace collapsed, cut
/// short enough to fit on one row even in a narrow window.
pub fn key(prompt: &str, cols: usize) -> String {
    let first = prompt.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let max = cols.saturating_sub(8).clamp(8, 40);
    normalize(first).chars().take(max).collect()
}

fn normalize(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The text of a prompt row, without its marker, or None for other rows.
pub fn prompt_row(row: &str) -> Option<String> {
    let rest = row.strip_prefix("❯ ").or_else(|| row.strip_prefix("> "))?;
    let text = normalize(rest);
    (!text.is_empty()).then_some(text)
}

/// Whether a prompt row shows the prompt with this key. Claude wraps at
/// word boundaries, so the row may hold less than the whole key.
pub fn row_matches(row_text: &str, key: &str) -> bool {
    if key.is_empty() {
        return false;
    }
    row_text.starts_with(key) || (row_text.chars().count() >= 12 && key.starts_with(row_text))
}

/// The rows that show conversation. Claude's input box sits at the bottom
/// between two full-width rules, and shows `❯ ` too, so it's left out.
pub fn content_end(rows: &[String]) -> usize {
    let rules: Vec<usize> = rows.iter().enumerate().filter(|(_, r)| is_rule(r)).map(|(i, _)| i).collect();
    match rules.as_slice() {
        [.., above, below] if below - above <= 12 && rows.len() - below <= 8 => *above,
        _ => rows.len(),
    }
}

/// A full-width `─` rule, as above and below Claude's input box.
pub fn is_rule(row: &str) -> bool {
    let n = row.chars().filter(|c| *c == '─').count();
    n >= 20 && n * 10 >= row.chars().count() * 9
}

/// Whether Claude's input box, at the bottom of the screen between two
/// rules, is empty: nothing after its `❯ ` but spaces and the dim
/// suggestion Claude shows there. None when there's no input box on screen,
/// as while a menu or a permission prompt takes its place. Each cell is its
/// character and whether it's dim.
pub fn input_box_empty(rows: &[Vec<(char, bool)>]) -> Option<bool> {
    let text: Vec<String> = rows.iter().map(|r| r.iter().map(|(c, _)| *c).collect::<String>().trim_end().to_string()).collect();
    let rules: Vec<usize> = text.iter().enumerate().filter(|(_, r)| is_rule(r)).map(|(i, _)| i).collect();
    let [.., above, below] = rules.as_slice() else { return None };
    if below - above < 2 || below - above > 12 || rows.len() - below > 8 || !text[above + 1].starts_with('❯') {
        return None;
    }
    let typed = rows[above + 1..*below]
        .iter()
        .enumerate()
        .flat_map(|(i, row)| row.iter().skip(if i == 0 { 2 } else { 0 }))
        .any(|(c, dim)| !c.is_whitespace() && !dim);
    Some(!typed)
}

/// Where to go next.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// The prompt is on this row.
    Found(usize),
    Up,
    Down,
    /// Nothing on screen says which way; keep going the way we were.
    Unknown,
}

/// Look at one screen of fullscreen Claude. `keys` are the keys of every
/// prompt in the session, in order; `target` indexes into it. Row 0 is
/// skipped as a hit: while scrolled up, Claude pins the prompt you're reading
/// under there even when its own row is far above.
pub fn look(rows: &[String], keys: &[String], target: usize) -> Step {
    let end = content_end(rows);
    let mut seen: Option<(usize, usize)> = None; // (row, prompt index)
    for (i, row) in rows[..end].iter().enumerate() {
        let Some(text) = prompt_row(row) else { continue };
        if i > 0 && row_matches(&text, &keys[target]) {
            return Step::Found(i);
        }
        // Which prompt is this? Prefer the one nearest the target when the
        // same text was asked more than once.
        let candidates = keys.iter().enumerate().filter(|(_, k)| row_matches(&text, k)).map(|(j, _)| j);
        if let Some(j) = candidates.min_by_key(|j| j.abs_diff(target)) {
            seen = Some((i, j));
        }
    }
    match seen {
        Some((_, j)) if j > target => Step::Up,
        Some((_, j)) if j < target => Step::Down,
        // The pinned header names the target: its row is above us.
        Some((0, _)) => Step::Up,
        _ => Step::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_box_is_empty_with_only_a_suggestion() {
        let row = |text: &str, dim_from: usize| -> Vec<(char, bool)> {
            text.chars().enumerate().map(|(i, c)| (c, i >= dim_from)).collect()
        };
        let rule = row(&"─".repeat(40), 99);
        let screen = |input: Vec<Vec<(char, bool)>>| {
            let mut rows = vec![row("⏺ ok", 99), row("", 99), rule.clone()];
            rows.extend(input);
            rows.push(rule.clone());
            rows.push(row("  repo | main", 99));
            rows
        };
        assert_eq!(input_box_empty(&screen(vec![row("❯ ", 99)])), Some(true));
        assert_eq!(input_box_empty(&screen(vec![row("❯ Try \"edit <file>\"", 2)])), Some(true));
        assert_eq!(input_box_empty(&screen(vec![row("❯ half a draft", 99)])), Some(false));
        assert_eq!(input_box_empty(&screen(vec![row("❯ ", 99), row("  second line", 99)])), Some(false));
        // No box: a menu or a permission prompt.
        assert_eq!(input_box_empty(&[row("❯ No, exit", 99), row("  Yes", 99)]), None);
        assert_eq!(input_box_empty(&screen(vec![row("  Do you want to proceed?", 99)])), None);
    }

    fn screen(rows: &[&str]) -> Vec<String> {
        rows.iter().map(|r| r.to_string()).collect()
    }

    fn keys(prompts: &[&str]) -> Vec<String> {
        prompts.iter().map(|p| key(p, 120)).collect()
    }

    const RULE: &str = "────────────────────────────────────────────────────────────";

    #[test]
    fn key_takes_first_line() {
        assert_eq!(key("\n  fix   the\tbug\nand more", 120), "fix the bug");
        assert_eq!(key(&"x".repeat(100), 120).len(), 40);
        assert_eq!(key(&"x".repeat(100), 30).len(), 22);
    }

    #[test]
    fn input_box_is_not_content() {
        let rows = screen(&["❯ ALPHA", "  1", "", RULE, "❯ typing", "", RULE, "  ⏵⏵ auto mode on"]);
        assert_eq!(content_end(&rows), 3);
        let plain = screen(&["$ ls", "a b c"]);
        assert_eq!(content_end(&plain), 2);
    }

    #[test]
    fn finds_and_steers() {
        let k = keys(&["ALPHA: print", "BRAVO: print", "CHARLIE: print"]);
        let tail = [RULE, "❯ CHARLIE: print", "", RULE, "status"];
        let mut rows = vec!["  19", "", "❯ BRAVO: print", "a"];
        rows.extend(tail);
        let rows = screen(&rows);
        assert_eq!(look(&rows, &k, 1), Step::Found(2));
        assert_eq!(look(&rows, &k, 0), Step::Up);
        // CHARLIE in the input box doesn't count.
        assert_eq!(look(&rows, &k, 2), Step::Down);

        // Pinned header for ALPHA while scrolled into its answer.
        let mut rows = vec!["❯ ALPHA: print", "  13", "  14"];
        rows.extend(tail);
        let rows = screen(&rows);
        assert_eq!(look(&rows, &k, 0), Step::Up);
        assert_eq!(look(&rows, &k, 2), Step::Down);

        let rows = screen(&["  13", "  14"]);
        assert_eq!(look(&rows, &k, 0), Step::Unknown);
    }

    #[test]
    fn wrapped_rows_still_match() {
        let k = key("please refactor the configuration loader so that it", 60);
        assert!(row_matches("please refactor the configuration", &k));
        assert!(!row_matches("please", &k));
        assert!(row_matches(&prompt_row("> please refactor the configuration loader so").unwrap(), &k));
    }
}
