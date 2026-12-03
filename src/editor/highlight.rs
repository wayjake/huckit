//! Basic syntax highlighting: keywords, strings, comments, numbers, types and
//! function calls, from a small table per language. One line at a time, with
//! a [`State`] carried between lines for block comments and strings that
//! span lines.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Keyword,
    Type,
    Function,
    String,
    Number,
    Comment,
    Constant,
    /// Object keys, attributes, decorators.
    Attr,
    /// Markup tags.
    Tag,
    Heading,
}

/// What an unfinished line leaves open for the next one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum State {
    #[default]
    Normal,
    BlockComment,
    /// Inside a string that can span lines; the index into `Lang::strings`.
    Str(u8),
    /// Markup: inside a tag, between `<name` and `>`.
    Tag,
    /// Markdown: inside a ``` fence.
    Fence,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Style {
    Code,
    Markup,
    Markdown,
    /// `key = value` and `key: value` files: TOML, YAML, INI.
    Config,
}

pub struct Lang {
    pub name: &'static str,
    style: Style,
    line_comment: &'static [&'static str],
    block_comment: Option<(&'static str, &'static str)>,
    /// String delimiters, longest first. Those in `multiline` may span lines.
    strings: &'static [&'static str],
    multiline: &'static [&'static str],
    keywords: &'static [&'static str],
    types: &'static [&'static str],
    constants: &'static [&'static str],
    /// Capitalized identifiers are types.
    caps_types: bool,
    /// `'a` is a Rust lifetime unless it closes like a char literal.
    lifetimes: bool,
    /// `#[...]` (Rust) or `@name` (Python, TS, Java) marks an attribute.
    attr_prefix: Option<char>,
    /// `$name` is a variable (shell, PHP).
    dollar_vars: bool,
}

const fn code(name: &'static str) -> Lang {
    Lang {
        name,
        style: Style::Code,
        line_comment: &["//"],
        block_comment: Some(("/*", "*/")),
        strings: &["\"", "'"],
        multiline: &[],
        keywords: &[],
        types: &[],
        constants: &["true", "false", "null"],
        caps_types: true,
        lifetimes: false,
        attr_prefix: None,
        dollar_vars: false,
    }
}

static RUST: Lang = Lang {
    keywords: &[
        "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern", "fn", "for",
        "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return", "self", "Self",
        "static", "struct", "super", "trait", "type", "unsafe", "use", "where", "while", "yield",
    ],
    types: &[
        "i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32", "u64", "u128", "usize", "f32", "f64", "bool",
        "char", "str",
    ],
    constants: &["true", "false", "None", "Some", "Ok", "Err"],
    strings: &["\""],
    multiline: &["\""],
    lifetimes: true,
    attr_prefix: Some('#'),
    ..code("Rust")
};

const JS_KEYWORDS: &[&str] = &[
    "abstract", "as", "async", "await", "break", "case", "catch", "class", "const", "continue", "debugger", "declare",
    "default", "delete", "do", "else", "enum", "export", "extends", "finally", "for", "from", "function", "get", "if",
    "implements", "import", "in", "instanceof", "interface", "is", "keyof", "let", "namespace", "new", "of",
    "private", "protected", "public", "readonly", "return", "satisfies", "set", "static", "super", "switch", "this",
    "throw", "try", "type", "typeof", "var", "void", "while", "with", "yield",
];

static JS: Lang = Lang {
    keywords: JS_KEYWORDS,
    types: &["string", "number", "boolean", "any", "unknown", "never", "object", "symbol", "bigint"],
    constants: &["true", "false", "null", "undefined", "NaN", "Infinity"],
    strings: &["\"", "'", "`"],
    multiline: &["`"],
    attr_prefix: Some('@'),
    ..code("JavaScript")
};

static TS: Lang = Lang { name: "TypeScript", ..JS };

static GO: Lang = Lang {
    keywords: &[
        "break", "case", "chan", "const", "continue", "default", "defer", "else", "fallthrough", "for", "func", "go",
        "goto", "if", "import", "interface", "map", "package", "range", "return", "select", "struct", "switch", "type",
        "var",
    ],
    types: &[
        "bool", "byte", "error", "float32", "float64", "int", "int8", "int16", "int32", "int64", "rune", "string",
        "uint", "uint8", "uint16", "uint32", "uint64", "uintptr", "any",
    ],
    constants: &["true", "false", "nil", "iota"],
    strings: &["\"", "'", "`"],
    multiline: &["`"],
    caps_types: false,
    ..code("Go")
};

static C: Lang = Lang {
    keywords: &[
        "auto", "break", "case", "class", "const", "constexpr", "continue", "default", "delete", "do", "else", "enum",
        "extern", "for", "goto", "if", "inline", "namespace", "new", "operator", "private", "protected", "public",
        "register", "return", "sizeof", "static", "struct", "switch", "template", "this", "typedef", "typename",
        "union", "using", "virtual", "volatile", "while", "#include", "#define", "#if", "#ifdef", "#ifndef", "#else",
        "#endif", "#pragma",
    ],
    types: &[
        "void", "char", "short", "int", "long", "float", "double", "signed", "unsigned", "bool", "size_t", "uint8_t",
        "uint16_t", "uint32_t", "uint64_t", "int8_t", "int16_t", "int32_t", "int64_t",
    ],
    constants: &["true", "false", "NULL", "nullptr"],
    caps_types: false,
    ..code("C")
};

static JAVA_LIKE: Lang = Lang {
    keywords: &[
        "abstract", "actor", "as", "async", "await", "break", "case", "catch", "class", "const", "continue", "data",
        "default", "defer", "do", "else", "enum", "extends", "extension", "final", "finally", "for", "fun", "func",
        "guard", "if", "implements", "import", "in", "init", "interface", "internal", "is", "let", "namespace", "new",
        "object", "open", "override", "package", "private", "protocol", "protected", "public", "return", "sealed",
        "self", "static", "struct", "super", "switch", "this", "throw", "throws", "try", "using", "val", "var", "void",
        "when", "where", "while",
    ],
    types: &["int", "long", "short", "byte", "char", "float", "double", "boolean", "bool", "string", "String"],
    constants: &["true", "false", "null", "nil"],
    strings: &["\"\"\"", "\"", "'"],
    multiline: &["\"\"\""],
    attr_prefix: Some('@'),
    ..code("Code")
};

static PYTHON: Lang = Lang {
    line_comment: &["#"],
    block_comment: None,
    keywords: &[
        "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif", "else", "except",
        "finally", "for", "from", "global", "if", "import", "in", "is", "lambda", "match", "case", "nonlocal", "not",
        "or", "pass", "raise", "return", "try", "while", "with", "yield", "self",
    ],
    types: &["int", "float", "str", "bool", "list", "dict", "set", "tuple", "bytes", "object"],
    constants: &["True", "False", "None"],
    strings: &["\"\"\"", "'''", "\"", "'"],
    multiline: &["\"\"\"", "'''"],
    attr_prefix: Some('@'),
    ..code("Python")
};

static RUBY: Lang = Lang {
    line_comment: &["#"],
    block_comment: None,
    keywords: &[
        "alias", "and", "begin", "break", "case", "class", "def", "do", "else", "elsif", "end", "ensure", "for", "if",
        "in", "module", "next", "not", "or", "redo", "require", "rescue", "retry", "return", "self", "super", "then",
        "unless", "until", "when", "while", "yield",
    ],
    constants: &["true", "false", "nil"],
    ..code("Ruby")
};

static SHELL: Lang = Lang {
    line_comment: &["#"],
    block_comment: None,
    keywords: &[
        "if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done", "case", "esac", "in", "function",
        "return", "local", "export", "readonly", "set", "unset", "source", "exit", "shift", "trap", "eval", "exec",
    ],
    constants: &["true", "false"],
    strings: &["\"", "'"],
    multiline: &["\"", "'"],
    caps_types: false,
    dollar_vars: true,
    ..code("Shell")
};

static LUA: Lang = Lang {
    line_comment: &["--"],
    block_comment: Some(("--[[", "]]")),
    keywords: &[
        "and", "break", "do", "else", "elseif", "end", "for", "function", "goto", "if", "in", "local", "not", "or",
        "repeat", "return", "then", "until", "while",
    ],
    constants: &["true", "false", "nil"],
    caps_types: false,
    ..code("Lua")
};

static SQL: Lang = Lang {
    line_comment: &["--"],
    keywords: &[
        "select", "from", "where", "insert", "into", "values", "update", "set", "delete", "create", "table", "index",
        "drop", "alter", "add", "primary", "key", "foreign", "references", "join", "left", "right", "inner", "outer",
        "on", "and", "or", "not", "null", "is", "in", "as", "order", "by", "group", "having", "limit", "offset",
        "distinct", "union", "all", "default", "unique", "if", "exists", "begin", "commit", "with",
        "SELECT", "FROM", "WHERE", "INSERT", "INTO", "VALUES", "UPDATE", "SET", "DELETE", "CREATE", "TABLE", "INDEX",
        "DROP", "ALTER", "ADD", "PRIMARY", "KEY", "FOREIGN", "REFERENCES", "JOIN", "LEFT", "RIGHT", "INNER", "OUTER",
        "ON", "AND", "OR", "NOT", "NULL", "IS", "IN", "AS", "ORDER", "BY", "GROUP", "HAVING", "LIMIT", "OFFSET",
        "DISTINCT", "UNION", "ALL", "DEFAULT", "UNIQUE", "IF", "EXISTS", "BEGIN", "COMMIT", "WITH",
    ],
    types: &["integer", "text", "real", "blob", "varchar", "boolean", "INTEGER", "TEXT", "REAL", "BLOB", "VARCHAR"],
    strings: &["'", "\""],
    caps_types: false,
    ..code("SQL")
};

static CSS: Lang = Lang {
    line_comment: &[],
    keywords: &["@media", "@import", "@keyframes", "@font-face", "@supports", "@layer", "@theme", "@apply", "!important"],
    constants: &[],
    caps_types: false,
    ..code("CSS")
};

static JSON: Lang = Lang { keywords: &[], caps_types: false, ..code("JSON") };

static TOML: Lang = Lang {
    style: Style::Config,
    line_comment: &["#"],
    block_comment: None,
    strings: &["\"\"\"", "'''", "\"", "'"],
    multiline: &["\"\"\"", "'''"],
    caps_types: false,
    ..code("TOML")
};

static YAML: Lang = Lang { name: "YAML", strings: &["\"", "'"], multiline: &[], ..TOML };

static INI: Lang = Lang { name: "Config", strings: &["\"", "'"], multiline: &[], ..TOML };

static HTML: Lang = Lang {
    style: Style::Markup,
    line_comment: &[],
    block_comment: Some(("<!--", "-->")),
    caps_types: false,
    ..code("HTML")
};

static MARKDOWN: Lang = Lang { style: Style::Markdown, line_comment: &[], block_comment: None, ..code("Markdown") };

pub static PLAIN: Lang = Lang {
    line_comment: &[],
    block_comment: None,
    strings: &[],
    constants: &[],
    caps_types: false,
    ..code("Plain text")
};

/// The language for a file name, by extension (or by name, for a few).
pub fn for_path(path: &std::path::Path) -> &'static Lang {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
    match name.as_str() {
        "makefile" | "dockerfile" | ".bashrc" | ".zshrc" | ".profile" | ".zprofile" | ".env" => return &SHELL,
        "cargo.lock" => return &TOML,
        _ => {}
    }
    if name.starts_with(".env") {
        return &SHELL;
    }
    let ext = name.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    match ext {
        "rs" => &RUST,
        "js" | "mjs" | "cjs" | "jsx" => &JS,
        "ts" | "mts" | "cts" | "tsx" => &TS,
        "go" => &GO,
        "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" | "hh" | "m" | "mm" => &C,
        "java" | "kt" | "kts" | "swift" | "cs" | "scala" | "dart" => &JAVA_LIKE,
        "py" | "pyi" => &PYTHON,
        "rb" => &RUBY,
        "sh" | "bash" | "zsh" | "fish" => &SHELL,
        "lua" => &LUA,
        "sql" => &SQL,
        "css" | "scss" | "less" => &CSS,
        "json" | "jsonc" | "json5" => &JSON,
        "toml" => &TOML,
        "yaml" | "yml" => &YAML,
        "ini" | "conf" | "cfg" | "properties" => &INI,
        "html" | "htm" | "xml" | "svg" | "vue" | "svelte" | "plist" => &HTML,
        "md" | "markdown" | "mdx" => &MARKDOWN,
        _ => &PLAIN,
    }
}

/// A highlighted stretch of a line, in char indexes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub kind: Kind,
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn starts_with_at(chars: &[char], i: usize, pat: &str) -> bool {
    let mut k = i;
    for p in pat.chars() {
        if chars.get(k) != Some(&p) {
            return false;
        }
        k += 1;
    }
    true
}

fn find_from(chars: &[char], i: usize, pat: &str) -> Option<usize> {
    (i..chars.len()).find(|&k| starts_with_at(chars, k, pat))
}

/// Highlight one line, starting in `state`. Returns the spans and the state
/// the next line starts in.
pub fn line(lang: &Lang, text: &str, state: State) -> (Vec<Span>, State) {
    let chars: Vec<char> = text.chars().collect();
    match lang.style {
        Style::Markdown => markdown(&chars, state),
        Style::Markup => markup(lang, &chars, state),
        _ => code_line(lang, &chars, state),
    }
}

fn push(spans: &mut Vec<Span>, start: usize, end: usize, kind: Kind) {
    if end > start {
        spans.push(Span { start, end, kind });
    }
}

/// Scan a string body from `i` to its closing `delim`. Returns where it ends
/// and whether it closed on this line.
fn string_end(chars: &[char], mut i: usize, delim: &str, escapes: bool) -> (usize, bool) {
    while i < chars.len() {
        if escapes && chars[i] == '\\' {
            i += 2;
            continue;
        }
        if starts_with_at(chars, i, delim) {
            return (i + delim.chars().count(), true);
        }
        i += 1;
    }
    (chars.len(), false)
}

fn code_line(lang: &Lang, chars: &[char], mut state: State) -> (Vec<Span>, State) {
    let mut spans = Vec::new();
    let mut i = 0;
    let n = chars.len();

    // Finish what the previous line left open.
    match state {
        State::BlockComment => {
            let (_, close) = lang.block_comment.unwrap_or(("/*", "*/"));
            match find_from(chars, 0, close) {
                Some(k) => {
                    i = k + close.chars().count();
                    push(&mut spans, 0, i, Kind::Comment);
                    state = State::Normal;
                }
                None => return (vec![Span { start: 0, end: n, kind: Kind::Comment }], state),
            }
        }
        State::Str(d) => {
            let delim = lang.strings.get(d as usize).copied().unwrap_or("\"");
            let (end, closed) = string_end(chars, 0, delim, delim != "'" || lang.dollar_vars == false);
            push(&mut spans, 0, end, Kind::String);
            if !closed {
                return (spans, state);
            }
            i = end;
            state = State::Normal;
        }
        _ => state = State::Normal,
    }

    let config = lang.style == Style::Config;
    if config {
        // `[section]`, then `key =` or `key:` (after any `- `).
        let first = chars.iter().position(|c| !c.is_whitespace()).unwrap_or(n);
        if i == 0 && chars.get(first) == Some(&'[') {
            let end = chars.iter().rposition(|c| *c == ']').map(|k| k + 1).unwrap_or(n);
            push(&mut spans, first, end, Kind::Heading);
            i = end;
        } else if i == 0 {
            let mut k = first;
            if chars.get(k) == Some(&'-') && chars.get(k + 1) == Some(&' ') {
                k += 2;
            }
            let key_start = k;
            while k < n && (is_ident(chars[k]) || matches!(chars[k], '-' | '.' | '"' | '\'' | '/')) {
                k += 1;
            }
            let mut sep = k;
            while sep < n && chars[sep] == ' ' {
                sep += 1;
            }
            if k > key_start && sep < n && (chars[sep] == '=' || (chars[sep] == ':' && lang.name == "YAML")) {
                push(&mut spans, key_start, k, Kind::Attr);
                i = k;
            }
        }
    }

    // The last word, so a name after `fn` or `def` reads as a function.
    let mut after_def = false;
    while i < n {
        let c = chars[i];

        if let Some((open, _)) = lang.block_comment
            && starts_with_at(chars, i, open)
        {
            let (_, close) = lang.block_comment.unwrap();
            let body = i + open.chars().count();
            match find_from(chars, body, close) {
                Some(k) => {
                    let end = k + close.chars().count();
                    push(&mut spans, i, end, Kind::Comment);
                    i = end;
                    continue;
                }
                None => {
                    push(&mut spans, i, n, Kind::Comment);
                    return (spans, State::BlockComment);
                }
            }
        }

        if let Some(lc) = lang.line_comment.iter().find(|lc| starts_with_at(chars, i, lc)) {
            // `#` only starts a comment at the start of a word: `$#` and
            // `a#b` are not comments.
            let word_start = i == 0 || chars[i - 1].is_whitespace();
            if *lc != "#" || word_start {
                push(&mut spans, i, n, Kind::Comment);
                return (spans, State::Normal);
            }
        }

        if lang.lifetimes && c == '\'' {
            // 'x', '\n' and '\u{..}' are chars; 'a alone is a lifetime.
            let closes = if chars.get(i + 1) == Some(&'\\') {
                find_from(chars, i + 2, "'").map(|k| k + 1)
            } else if chars.get(i + 2) == Some(&'\'') {
                Some(i + 3)
            } else {
                None
            };
            match closes {
                Some(end) => push(&mut spans, i, end, Kind::String),
                None => {
                    let mut k = i + 1;
                    while k < n && is_ident(chars[k]) {
                        k += 1;
                    }
                    push(&mut spans, i, k, Kind::Type);
                    i = k.max(i + 1);
                    continue;
                }
            }
            i = closes.unwrap();
            continue;
        }

        if let Some((d, delim)) = lang.strings.iter().enumerate().find(|(_, d)| starts_with_at(chars, i, d)) {
            let body = i + delim.chars().count();
            let escapes = !(lang.dollar_vars && *delim == "'");
            let (end, closed) = string_end(chars, body, delim, escapes);
            // A JSON or YAML-style key: a string followed by a colon.
            let mut k = end;
            while k < n && chars[k] == ' ' {
                k += 1;
            }
            let is_key = closed && lang.name == "JSON" && chars.get(k) == Some(&':');
            push(&mut spans, i, end, if is_key { Kind::Attr } else { Kind::String });
            if !closed && lang.multiline.contains(delim) {
                return (spans, State::Str(d as u8));
            }
            i = end;
            continue;
        }

        if lang.dollar_vars && c == '$' {
            let mut k = i + 1;
            if chars.get(k) == Some(&'{') {
                k = find_from(chars, k, "}").map(|e| e + 1).unwrap_or(n);
            } else {
                while k < n && (is_ident(chars[k]) || (k == i + 1 && "@#?*!$0123456789".contains(chars[k]))) {
                    k += 1;
                }
            }
            if k > i + 1 {
                push(&mut spans, i, k, Kind::Attr);
                i = k;
                continue;
            }
        }

        if let Some(p) = lang.attr_prefix
            && c == p
        {
            if p == '#' && chars.get(i + 1).is_some_and(|c| *c == '[' || *c == '!') {
                let end = chars.iter().rposition(|c| *c == ']').map(|k| k + 1).unwrap_or(n);
                push(&mut spans, i, end, Kind::Attr);
                i = end.max(i + 1);
                continue;
            }
            if p == '@' && chars.get(i + 1).is_some_and(|c| is_ident_start(*c)) {
                let mut k = i + 1;
                while k < n && (is_ident(chars[k]) || chars[k] == '.') {
                    k += 1;
                }
                push(&mut spans, i, k, Kind::Attr);
                i = k;
                continue;
            }
        }

        if c.is_ascii_digit() && (i == 0 || !is_ident(chars[i - 1])) {
            let mut k = i + 1;
            while k < n && (chars[k].is_alphanumeric() || chars[k] == '_' || chars[k] == '%'
                || (chars[k] == '.' && chars.get(k + 1).is_some_and(|d| d.is_ascii_digit())))
            {
                k += 1;
            }
            push(&mut spans, i, k, Kind::Number);
            i = k;
            continue;
        }

        if lang.name == "CSS" && c == '#' && chars.get(i + 1).is_some_and(|c| c.is_ascii_hexdigit()) {
            let mut k = i + 1;
            while k < n && chars[k].is_ascii_alphanumeric() {
                k += 1;
            }
            push(&mut spans, i, k, Kind::Number);
            i = k;
            continue;
        }

        if is_ident_start(c) || ((c == '#' || c == '@' || c == '!') && lang.keywords.iter().any(|k| k.starts_with(c))) {
            let mut k = i + 1;
            while k < n && (is_ident(chars[k]) || (lang.name == "CSS" && chars[k] == '-')) {
                k += 1;
            }
            let word: String = chars[i..k].iter().collect();
            let mut after = k;
            while after < n && chars[after] == ' ' {
                after += 1;
            }
            let next = chars.get(after).copied();
            let kind = if lang.keywords.contains(&word.as_str()) {
                Some(Kind::Keyword)
            } else if lang.constants.contains(&word.as_str()) {
                Some(Kind::Constant)
            } else if lang.types.contains(&word.as_str()) {
                Some(Kind::Type)
            } else if chars.get(k) == Some(&'!') && lang.lifetimes {
                Some(Kind::Function) // a Rust macro: println!
            } else if (next == Some('(') || after_def) && lang.style == Style::Code {
                Some(Kind::Function)
            } else if lang.caps_types && c.is_uppercase() {
                Some(Kind::Type)
            } else if lang.name == "CSS" && next == Some(':') && chars[..i].iter().all(|c| c.is_whitespace()) {
                Some(Kind::Attr)
            } else {
                None
            };
            after_def = matches!(word.as_str(), "fn" | "function" | "def" | "func" | "fun");
            if let Some(kind) = kind {
                let end = if kind == Kind::Function && chars.get(k) == Some(&'!') { k + 1 } else { k };
                push(&mut spans, i, end, kind);
                i = end;
            } else {
                i = k;
            }
            continue;
        }

        // `func (r *T) Name(` in Go: the receiver isn't the function name.
        if !c.is_whitespace() {
            after_def = false;
        }
        i += 1;
    }
    (spans, state)
}

fn markup(lang: &Lang, chars: &[char], mut state: State) -> (Vec<Span>, State) {
    let mut spans = Vec::new();
    let n = chars.len();
    let mut i = 0;
    let (open_c, close_c) = lang.block_comment.unwrap_or(("<!--", "-->"));
    while i < n {
        match state {
            State::BlockComment => match find_from(chars, i, close_c) {
                Some(k) => {
                    let end = k + close_c.len();
                    push(&mut spans, i, end, Kind::Comment);
                    i = end;
                    state = State::Normal;
                }
                None => {
                    push(&mut spans, i, n, Kind::Comment);
                    return (spans, state);
                }
            },
            State::Tag => {
                let c = chars[i];
                if c == '>' || (c == '/' && chars.get(i + 1) == Some(&'>')) {
                    let end = if c == '/' { i + 2 } else { i + 1 };
                    push(&mut spans, i, end, Kind::Tag);
                    i = end;
                    state = State::Normal;
                } else if c == '"' || c == '\'' {
                    let (end, _) = string_end(chars, i + 1, if c == '"' { "\"" } else { "'" }, false);
                    push(&mut spans, i, end, Kind::String);
                    i = end;
                } else if is_ident_start(c) || c == ':' || c == '@' {
                    let mut k = i + 1;
                    while k < n && (is_ident(chars[k]) || matches!(chars[k], '-' | ':' | '.')) {
                        k += 1;
                    }
                    push(&mut spans, i, k, Kind::Attr);
                    i = k;
                } else {
                    i += 1;
                }
            }
            _ => {
                if starts_with_at(chars, i, open_c) {
                    state = State::BlockComment;
                    continue;
                }
                if chars[i] == '<' && chars.get(i + 1).is_some_and(|c| is_ident_start(*c) || *c == '/' || *c == '!' || *c == '?') {
                    let mut k = i + 1;
                    while k < n && (is_ident(chars[k]) || matches!(chars[k], '/' | '!' | '?' | '-' | ':' | '.')) {
                        k += 1;
                    }
                    push(&mut spans, i, k, Kind::Tag);
                    i = k;
                    state = State::Tag;
                } else if chars[i] == '&' {
                    let end = find_from(chars, i, ";").filter(|e| e - i < 10).map(|e| e + 1).unwrap_or(i + 1);
                    push(&mut spans, i, end, Kind::Constant);
                    i = end;
                } else {
                    i += 1;
                }
            }
        }
    }
    (spans, state)
}

fn markdown(chars: &[char], state: State) -> (Vec<Span>, State) {
    let n = chars.len();
    let first = chars.iter().position(|c| !c.is_whitespace()).unwrap_or(n);
    let fence = starts_with_at(chars, first, "```") || starts_with_at(chars, first, "~~~");
    if state == State::Fence {
        let next = if fence { State::Normal } else { State::Fence };
        return (vec![Span { start: 0, end: n, kind: Kind::String }], next);
    }
    if fence {
        return (vec![Span { start: 0, end: n, kind: Kind::String }], State::Fence);
    }
    let mut spans = Vec::new();
    if chars.get(first) == Some(&'#') {
        return (vec![Span { start: first, end: n, kind: Kind::Heading }], State::Normal);
    }
    if chars.get(first) == Some(&'>') {
        return (vec![Span { start: first, end: n, kind: Kind::Comment }], State::Normal);
    }
    let mut i = first;
    // List markers: -, *, +, 1.
    if matches!(chars.get(first), Some('-' | '*' | '+')) && chars.get(first + 1) == Some(&' ') {
        push(&mut spans, first, first + 1, Kind::Keyword);
        i = first + 2;
    } else {
        let mut k = first;
        while k < n && chars[k].is_ascii_digit() {
            k += 1;
        }
        if k > first && chars.get(k) == Some(&'.') {
            push(&mut spans, first, k + 1, Kind::Keyword);
            i = k + 1;
        }
    }
    while i < n {
        match chars[i] {
            '`' => {
                let end = find_from(chars, i + 1, "`").map(|k| k + 1).unwrap_or(n);
                push(&mut spans, i, end, Kind::String);
                i = end;
            }
            '[' => {
                // [text](url): the url dimmed as an attribute.
                if let Some(close) = find_from(chars, i + 1, "](") {
                    let end = find_from(chars, close, ")").map(|k| k + 1).unwrap_or(n);
                    push(&mut spans, i, close + 1, Kind::Function);
                    push(&mut spans, close + 1, end, Kind::Attr);
                    i = end;
                } else {
                    i += 1;
                }
            }
            '*' | '_' if chars.get(i + 1) == Some(&chars[i]) => {
                let pat: String = [chars[i], chars[i]].iter().collect();
                match find_from(chars, i + 2, &pat) {
                    Some(k) => {
                        push(&mut spans, i, k + 2, Kind::Constant);
                        i = k + 2;
                    }
                    None => i += 2,
                }
            }
            _ => i += 1,
        }
    }
    (spans, State::Normal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn kinds(lang: &Lang, text: &str) -> Vec<(String, Kind)> {
        let chars: Vec<char> = text.chars().collect();
        line(lang, text, State::Normal)
            .0
            .into_iter()
            .map(|s| (chars[s.start..s.end].iter().collect(), s.kind))
            .collect()
    }

    #[test]
    fn rust() {
        let k = kinds(&RUST, "pub fn main<'a>(x: &'a str) -> Vec<u8> { let c = 'x'; println!(\"hi\"); } // done");
        assert!(k.contains(&("pub".into(), Kind::Keyword)));
        assert!(k.contains(&("main".into(), Kind::Function)));
        assert!(k.contains(&("'a".into(), Kind::Type)));
        assert!(k.contains(&("'x'".into(), Kind::String)));
        assert!(k.contains(&("Vec".into(), Kind::Type)));
        assert!(k.contains(&("u8".into(), Kind::Type)));
        assert!(k.contains(&("println!".into(), Kind::Function)));
        assert!(k.contains(&("\"hi\"".into(), Kind::String)));
        assert!(k.contains(&("// done".into(), Kind::Comment)));
    }

    #[test]
    fn block_comment_spans_lines() {
        let (spans, state) = line(&TS, "let a = 1; /* open", State::Normal);
        assert_eq!(state, State::BlockComment);
        assert_eq!(spans.last().unwrap().kind, Kind::Comment);
        let (spans, state) = line(&TS, "still */ const b = 2;", state);
        assert_eq!(state, State::Normal);
        assert_eq!(spans[0], Span { start: 0, end: 8, kind: Kind::Comment });
        assert!(spans.iter().any(|s| s.kind == Kind::Keyword));
    }

    #[test]
    fn template_literal_spans_lines() {
        let (_, state) = line(&TS, "const s = `one", State::Normal);
        assert!(matches!(state, State::Str(_)));
        let (spans, state) = line(&TS, "two` + 1", state);
        assert_eq!(state, State::Normal);
        assert_eq!(spans[0].kind, Kind::String);
        assert_eq!(spans[0].end, 4);
    }

    #[test]
    fn shell_hash() {
        let k = kinds(&SHELL, "echo $# \"$HOME\" # comment");
        assert!(k.contains(&("$#".into(), Kind::Attr)));
        assert!(k.contains(&("# comment".into(), Kind::Comment)));
    }

    #[test]
    fn config_keys() {
        let k = kinds(&TOML, "name = \"huckit\" # x");
        assert_eq!(k[0], ("name".into(), Kind::Attr));
        assert_eq!(kinds(&TOML, "[dependencies]")[0].1, Kind::Heading);
        assert_eq!(kinds(&YAML, "  - key: value")[0], ("key".into(), Kind::Attr));
        assert_eq!(kinds(&JSON, "  \"a\": \"b\"")[0], ("\"a\"".into(), Kind::Attr));
    }

    #[test]
    fn markup_tags() {
        let (spans, state) = line(&HTML, "<div class=\"x\"", State::Normal);
        assert_eq!(state, State::Tag);
        assert_eq!(spans[0].kind, Kind::Tag);
        assert!(spans.iter().any(|s| s.kind == Kind::Attr));
        let (_, state) = line(&HTML, "  id='y'>text <!-- c -->", state);
        assert_eq!(state, State::Normal);
    }

    #[test]
    fn markdown_fences() {
        let (_, s) = line(&MARKDOWN, "```rust", State::Normal);
        assert_eq!(s, State::Fence);
        let (spans, s) = line(&MARKDOWN, "let x = 1;", s);
        assert_eq!(spans[0].kind, Kind::String);
        let (_, s) = line(&MARKDOWN, "```", s);
        assert_eq!(s, State::Normal);
        assert_eq!(kinds(&MARKDOWN, "## Title")[0].1, Kind::Heading);
    }

    #[test]
    fn by_extension() {
        assert_eq!(for_path(Path::new("a/b.tsx")).name, "TypeScript");
        assert_eq!(for_path(Path::new("Cargo.toml")).name, "TOML");
        assert_eq!(for_path(Path::new(".env.local")).name, "Shell");
        assert_eq!(for_path(Path::new("notes")).name, "Plain text");
    }
}
