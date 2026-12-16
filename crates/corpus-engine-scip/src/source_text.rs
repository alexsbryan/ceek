// SPDX-License-Identifier: AGPL-3.0-or-later
//! The indexed source, read back to name what the index leaves unnamed
//! (corpus-engine-core, past upstream, 2026-12-04; not in commonwealth-ai).
//!
//! A SCIP index names a local only `local N` and a scip-clang macro only by
//! its position. Neither is a name a reader can check without the index. The
//! name a reader can check is the token in the source at the occurrence's
//! range, so that is what this reads: files under the index's
//! `Metadata.project_root`, cached line by line.

use std::collections::HashMap;
use std::path::PathBuf;

/// Source files under one index's project root.
pub struct SourceText {
    root: Option<PathBuf>,
    lines: HashMap<String, Option<Vec<String>>>,
}

impl SourceText {
    /// `project_root` is `Metadata.project_root`, a `file://` URI. With none,
    /// nothing can be read and every lookup answers `None`.
    pub fn new(project_root: &str) -> Self {
        let root = project_root
            .strip_prefix("file://")
            .filter(|p| !p.is_empty())
            .map(PathBuf::from);
        Self {
            root,
            lines: HashMap::new(),
        }
    }

    /// Line `line` (0-based) of `path` (relative to the root, or absolute).
    pub fn line(&mut self, path: &str, line: usize) -> Option<&str> {
        let root = self.root.clone()?;
        self.lines
            .entry(path.to_string())
            .or_insert_with(|| {
                std::fs::read(root.join(path)).ok().map(|bytes| {
                    String::from_utf8_lossy(&bytes)
                        .lines()
                        .map(String::from)
                        .collect()
                })
            })
            .as_ref()?
            .get(line)
            .map(String::as_str)
    }

    /// Whether any line of `path` holds `word` as a whole word.
    pub fn file_holds_word(&mut self, path: &str, word: &str) -> bool {
        if self.line(path, 0).is_none() {
            return false;
        }
        self.lines
            .get(path)
            .and_then(Option::as_ref)
            .is_some_and(|lines| lines.iter().any(|line| holds_word(line, word)))
    }

    /// The last line (0-based) of the C or C++ definition whose name ends at
    /// `line`:`col` (0-based, bytes) in `path`, read from the source: a
    /// function's or type's body to its closing brace, a variable's
    /// initializer to its `;`, a macro's `#define` to its last continued
    /// line. `None` when the source does not show where it ends (see
    /// [`extent_in`]).
    pub fn extent(&mut self, path: &str, line: usize, col: usize, kind: Extent) -> Option<usize> {
        self.line(path, 0)?;
        let lines = self.lines.get(path)?.as_ref()?;
        extent_in(lines, line, col, kind)
    }

    /// How many arguments a C++ function declared with its name ending at
    /// `line`:`col` of `path` takes: (fewest, most), counting parameters
    /// with a default as optional; `usize::MAX` most for a variadic one.
    pub fn parameters(&mut self, path: &str, line: usize, col: usize) -> Option<(usize, usize)> {
        self.line(path, 0)?;
        let lines = self.lines.get(path)?.as_ref()?;
        parameters_in(lines, line, col)
    }

    /// How many arguments a template call passes when its template argument
    /// list holds a name ending at `line`:`col` of `path`
    /// (`std::make_unique<T>(a, b)` from the end of `T`: 2). `None` when the
    /// source there is not `…>(…)`.
    pub fn template_call_arguments(
        &mut self,
        path: &str,
        line: usize,
        col: usize,
    ) -> Option<usize> {
        self.line(path, 0)?;
        let lines = self.lines.get(path)?.as_ref()?;
        template_call_arguments_in(lines, line, col)
    }

    /// The identifier exactly covering a single-line SCIP range in `path`.
    ///
    /// SCIP columns are UTF-8 bytes for some indexers and code units of
    /// another encoding for others; on an ASCII line they agree. The range is
    /// read as bytes first, then as characters, and kept only when it covers
    /// exactly an identifier, so a misread column gives `None`, never a
    /// wrong name.
    pub fn token_at(&mut self, path: &str, range: &[i32]) -> Option<String> {
        let (line, start, end) = match range {
            [line, start, end] => (*line, *start, *end),
            [line, start, end_line, end] if end_line == line => (*line, *start, *end),
            _ => return None,
        };
        let (start, end) = (usize::try_from(start).ok()?, usize::try_from(end).ok()?);
        let text = self.line(path, usize::try_from(line).ok()?)?;
        if let Some(token) = text.get(start..end).filter(|t| is_identifier(t)) {
            return Some(token.to_string());
        }
        let token: String = text
            .chars()
            .skip(start)
            .take(end.checked_sub(start)?)
            .collect();
        is_identifier(&token).then_some(token)
    }
}

/// What kind of C or C++ definition an extent is read for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extent {
    /// A function or method: to its body's closing brace; a declaration
    /// marked as a definition (`= default;`, `= 0;`) ends at its `;`.
    Callable,
    /// A struct, class, union or enum: to its body's closing brace.
    Type,
    /// A namespace: to its closing brace.
    Namespace,
    /// A variable, field or enumerator: to the `;` or `,` that ends it.
    Term,
    /// A macro: its `#define` line and the lines it continues onto.
    Macro,
}

/// The last line of the definition whose name ends at `line`:`col` of
/// `lines` (see [`SourceText::extent`]).
///
/// scip-clang (0.4.3) writes no `enclosing_range`, so a C or C++
/// definition's extent is not in the index. It is in the source: this reads
/// forward from the name over comments, string and character literals and
/// preprocessor lines, keeping only the first branch of an `#if` group (the
/// branch a reader sees first; its braces balance on their own in the code
/// this reads), and matches brackets. `None`, never a guess, when the
/// brackets close before a body opens (the name was inside a macro's
/// arguments) or the file ends first.
pub fn extent_in(lines: &[String], line: usize, col: usize, kind: Extent) -> Option<usize> {
    if kind == Extent::Macro {
        let mut last = line;
        while lines.get(last)?.trim_end().ends_with('\\') {
            last += 1;
        }
        return Some(last.min(lines.len().saturating_sub(1)));
    }
    let mut cursor = Cursor::new(lines, line, col)?;
    // Parentheses and brackets: a body opens only outside them.
    let mut depth: i64 = 0;
    // A constructor's member initializer list, after its `:`. There a brace
    // that follows a name (`b{2}`) initializes a member; the body's brace
    // follows a `)` or `}`.
    let mut initializers = false;
    let mut previous: u8 = b' ';
    while let Some((at, byte)) = cursor.next_code() {
        match byte {
            b'(' | b'[' => depth += 1,
            b')' | b']' => {
                depth -= 1;
                if depth < 0 {
                    return None;
                }
            }
            b';' if depth == 0 => return Some(at),
            b',' if depth == 0 && kind == Extent::Term => return Some(at),
            b'}' if depth == 0 => {
                return (kind == Extent::Term).then_some(at);
            }
            b':' if depth == 0 && kind == Extent::Callable => {
                if cursor.peek_code() == Some(b':') {
                    cursor.next_code();
                } else if previous != b':' {
                    initializers = true;
                }
            }
            b'{' if depth == 0 => {
                let member = initializers
                    && (previous.is_ascii_alphanumeric() || previous == b'_' || previous == b'>');
                let end = cursor.close_brace()?;
                if kind == Extent::Term || member {
                    previous = b'}';
                    continue;
                }
                return Some(end);
            }
            _ => {}
        }
        if !byte.is_ascii_whitespace() {
            previous = byte;
        }
    }
    None
}

/// The top-level items of the parenthesized list that opens at the cursor's
/// next `(`: (items, items with a top-level `=`, whether one is `...`). A
/// list holding only `void` has none. `<`/`>` nest only after a name, so a
/// comparison in a default argument (`n < 4`) is rare to miscount.
fn list_items(cursor: &mut Cursor<'_>) -> Option<(usize, usize, bool)> {
    loop {
        let (_, byte) = cursor.next_code()?;
        if byte == b'(' {
            break;
        }
        if !byte.is_ascii_whitespace() {
            return None;
        }
    }
    let (mut depth, mut angles) = (0i64, 0i64);
    let (mut items, mut defaults, mut variadic) = (0usize, 0usize, false);
    let (mut item, mut item_default) = (String::new(), false);
    let mut previous = b'(';
    fn close(item: &mut String, item_default: &mut bool, items: &mut usize, defaults: &mut usize) {
        let text = item.trim();
        if !text.is_empty() && text != "void" {
            *items += 1;
            if *item_default {
                *defaults += 1;
            }
        }
        item.clear();
        *item_default = false;
    }
    let mut literals = cursor.literals;
    while let Some((_, byte)) = cursor.next_code() {
        // A literal the cursor stepped over (`"x"`) is part of the item.
        if cursor.literals != literals {
            literals = cursor.literals;
            item.push('"');
        }
        match byte {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' if depth == 0 => {
                if byte == b')' {
                    if item.trim() == "..." {
                        variadic = true;
                        item.clear();
                    }
                    close(&mut item, &mut item_default, &mut items, &mut defaults);
                    return Some((items, defaults, variadic));
                }
                return None;
            }
            b')' | b']' | b'}' => depth -= 1,
            b'<' if depth == 0 && (previous.is_ascii_alphanumeric() || previous == b'_') => {
                angles += 1
            }
            b'>' if depth == 0 && angles > 0 => angles -= 1,
            b',' if depth == 0 && angles == 0 => {
                if item.trim().ends_with("...") {
                    variadic = true;
                }
                close(&mut item, &mut item_default, &mut items, &mut defaults);
                previous = byte;
                continue;
            }
            b'=' if depth == 0 && angles == 0 => item_default = true,
            _ => {}
        }
        item.push(byte as char);
        if !byte.is_ascii_whitespace() {
            previous = byte;
        }
    }
    None
}

/// See [`SourceText::parameters`].
pub fn parameters_in(lines: &[String], line: usize, col: usize) -> Option<(usize, usize)> {
    let mut cursor = Cursor::new(lines, line, col)?;
    let (items, defaults, variadic) = list_items(&mut cursor)?;
    Some((items - defaults, if variadic { usize::MAX } else { items }))
}

/// See [`SourceText::template_call_arguments`].
pub fn template_call_arguments_in(lines: &[String], line: usize, col: usize) -> Option<usize> {
    let mut cursor = Cursor::new(lines, line, col)?;
    // Past the rest of the template argument list: nested `<…>` and
    // brackets, to the `>` that closes it.
    let (mut angles, mut depth) = (1i64, 0i64);
    while angles > 0 {
        let (_, byte) = cursor.next_code()?;
        match byte {
            b'<' if depth == 0 => angles += 1,
            b'>' if depth == 0 => angles -= 1,
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            b';' | b'{' | b'}' => return None,
            _ => {}
        }
    }
    let (items, _, _) = list_items(&mut cursor)?;
    Some(items)
}

/// Reads C or C++ source forward byte by byte, yielding only code: comments,
/// literals and preprocessor lines are stepped over.
struct Cursor<'a> {
    lines: &'a [String],
    line: usize,
    col: usize,
    /// One frame per open `#if`: whether this branch is skipped.
    conditionals: Vec<bool>,
    /// The cursor is at the start of `line` (preprocessor lines are judged
    /// there).
    at_line_start: bool,
    /// String and character literals stepped over so far.
    literals: usize,
}

impl<'a> Cursor<'a> {
    fn new(lines: &'a [String], line: usize, col: usize) -> Option<Self> {
        let text = lines.get(line)?;
        (col <= text.len()).then_some(Self {
            lines,
            line,
            col,
            conditionals: Vec::new(),
            at_line_start: false,
            literals: 0,
        })
    }

    fn bytes(&self) -> Option<&'a [u8]> {
        self.lines.get(self.line).map(|l| l.as_bytes())
    }

    fn next_line(&mut self) -> bool {
        self.line += 1;
        self.col = 0;
        self.at_line_start = true;
        self.line < self.lines.len()
    }

    /// Skips a preprocessor line and its continuations, keeping the `#if`
    /// frames; then any line inside a skipped branch.
    fn skip_directives(&mut self) -> bool {
        loop {
            let Some(text) = self.bytes() else {
                return false;
            };
            let trimmed = String::from_utf8_lossy(text);
            let trimmed = trimmed.trim_start();
            if let Some(directive) = trimmed.strip_prefix('#') {
                let word: String = directive
                    .trim_start()
                    .chars()
                    .take_while(|c| c.is_ascii_alphabetic())
                    .collect();
                match word.as_str() {
                    "if" | "ifdef" | "ifndef" => {
                        let outer = self.conditionals.last().copied().unwrap_or(false);
                        self.conditionals.push(outer);
                    }
                    "elif" | "else" | "elifdef" | "elifndef" => {
                        match self.conditionals.last_mut() {
                            Some(skipped) => *skipped = true,
                            // The read began inside an `#if`'s first branch.
                            None => self.conditionals.push(true),
                        }
                    }
                    "endif" => {
                        self.conditionals.pop();
                    }
                    _ => {}
                }
                while self
                    .bytes()
                    .is_some_and(|t| String::from_utf8_lossy(t).trim_end().ends_with('\\'))
                {
                    if !self.next_line() {
                        return false;
                    }
                }
                if !self.next_line() {
                    return false;
                }
                continue;
            }
            if self.conditionals.last().copied().unwrap_or(false) {
                if !self.next_line() {
                    return false;
                }
                continue;
            }
            self.at_line_start = false;
            return true;
        }
    }

    /// The next code byte and its line.
    fn next_code(&mut self) -> Option<(usize, u8)> {
        loop {
            if self.at_line_start && !self.skip_directives() {
                return None;
            }
            let text = self.bytes()?;
            let Some(&byte) = text.get(self.col) else {
                if !self.next_line() {
                    return None;
                }
                continue;
            };
            let next = text.get(self.col + 1).copied();
            let before = self.col.checked_sub(1).and_then(|i| text.get(i).copied());
            match (byte, next) {
                (b'/', Some(b'/')) => {
                    if !self.next_line() {
                        return None;
                    }
                }
                (b'/', Some(b'*')) => {
                    self.col += 2;
                    self.skip_until(b"*/")?;
                }
                (b'"', _) if before == Some(b'R') => {
                    self.col += 1;
                    let text = self.bytes()?;
                    let open = text[self.col..].iter().position(|&b| b == b'(')?;
                    let mut close = vec![b')'];
                    close.extend_from_slice(&text[self.col..self.col + open]);
                    close.push(b'"');
                    self.col += open + 1;
                    self.literals += 1;
                    self.skip_until(&close)?;
                }
                (b'"', _) => {
                    self.col += 1;
                    self.literals += 1;
                    self.skip_literal(b'"');
                }
                // A digit separator (`1'000`, `0xFF'FF`) is no literal: the
                // token it stands in begins with a digit.
                (b'\'', _) if in_number(&text[..self.col]) => self.col += 1,
                (b'\'', _) => {
                    self.col += 1;
                    self.literals += 1;
                    self.skip_literal(b'\'');
                }
                _ => {
                    self.col += 1;
                    return Some((self.line, byte));
                }
            }
        }
    }

    /// The next code byte, not consumed.
    fn peek_code(&self) -> Option<u8> {
        self.bytes()?.get(self.col).copied()
    }

    /// Past the closing `quote` of a literal on this line (an unclosed one
    /// ends with its line).
    fn skip_literal(&mut self, quote: u8) {
        let Some(text) = self.bytes() else {
            return;
        };
        while let Some(&b) = text.get(self.col) {
            self.col += if b == b'\\' { 2 } else { 1 };
            if b == quote {
                return;
            }
        }
    }

    /// Past the next `end`, across lines.
    fn skip_until(&mut self, end: &[u8]) -> Option<()> {
        loop {
            let text = self.bytes()?;
            if let Some(at) = text
                .get(self.col..)
                .and_then(|rest| rest.windows(end.len()).position(|w| w == end))
            {
                self.col += at + end.len();
                return Some(());
            }
            self.line += 1;
            self.col = 0;
            if self.line >= self.lines.len() {
                return None;
            }
        }
    }

    /// Just past the brace that closes the one just read; its line.
    fn close_brace(&mut self) -> Option<usize> {
        let mut depth = 1;
        while let Some((at, byte)) = self.next_code() {
            match byte {
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(at);
                    }
                }
                _ => {}
            }
        }
        None
    }
}

/// Whether `before` ends inside a number: the run of letters, digits and
/// separators it ends with begins with a digit.
fn in_number(before: &[u8]) -> bool {
    before
        .iter()
        .rev()
        .take_while(|b| b.is_ascii_alphanumeric() || **b == b'\'' || **b == b'_')
        .last()
        .is_some_and(u8::is_ascii_digit)
}

/// Whether `text` holds `word` as a whole word: not inside a longer
/// identifier on either side.
pub fn holds_word(text: &str, word: &str) -> bool {
    if word.is_empty() {
        return false;
    }
    let part = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(word).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + word.len()..].chars().next();
        !before.is_some_and(part) && !after.is_some_and(part)
    })
}

/// An identifier in the languages the exporters read: a letter or `_`, then
/// letters, digits or `_` (Unicode letters included, as Python allows).
pub fn is_identifier(text: &str) -> bool {
    text.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && text.chars().all(|c| c.is_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(text: &str) -> (tempfile::TempDir, SourceText) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("m.py"), text).unwrap();
        let reader = SourceText::new(&format!("file://{}", dir.path().display()));
        (dir, reader)
    }

    #[test]
    fn a_token_is_read_at_its_range_in_either_short_or_long_form() {
        let (_dir, mut src) = source("def f(total):\n    count = total + 1\n");
        assert_eq!(src.token_at("m.py", &[1, 4, 9]), Some("count".into()));
        assert_eq!(src.token_at("m.py", &[0, 6, 0, 11]), Some("total".into()));
    }

    #[test]
    fn a_range_on_no_identifier_or_past_the_text_is_none() {
        let (_dir, mut src) = source("x = 1 + 2\n");
        assert_eq!(src.token_at("m.py", &[0, 2, 3]), None);
        assert_eq!(src.token_at("m.py", &[0, 0, 2]), None);
        assert_eq!(src.token_at("m.py", &[4, 0, 1]), None);
        assert_eq!(src.token_at("gone.py", &[0, 0, 1]), None);
        assert_eq!(src.token_at("m.py", &[0, 0, 1, 1]), None);
    }

    #[test]
    fn a_column_counted_in_characters_still_finds_its_token() {
        // "é" is two bytes: as bytes, columns 7..12 read " coun"; as
        // characters they cover `count`.
        let (_dir, mut src) = source("é = 1; count = 2\n");
        assert_eq!(src.token_at("m.py", &[0, 7, 12]), Some("count".into()));
    }

    #[test]
    fn a_word_is_found_only_whole() {
        assert!(holds_word("import os, sys", "os"));
        assert!(holds_word("# gguf: helpers", "gguf"));
        assert!(!holds_word("import osx", "os"));
        assert!(!holds_word("my_os = 1", "os"));
        assert!(!holds_word("anything", ""));
    }

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(String::from).collect()
    }

    #[test]
    fn a_function_ends_at_the_brace_that_closes_its_body() {
        let src = lines(concat!(
            "static int depth(int n) {\n",         // 0
            "    const char * s = \"}{\"; // }\n", // 1
            "    /* { */ char c = '}';\n",         // 2
            "    int big = 1'000;\n",              // 3
            "#ifdef A\n",                          // 4
            "    if (n) {\n",                      // 5
            "#else\n",                             // 6
            "    if (!n) {\n",                     // 7
            "#endif\n",                            // 8
            "        return depth(n - 1);\n",      // 9
            "    }\n",                             // 10
            "    return R\"x({)x\"[0];\n",         // 11
            "}\n",                                 // 12
            "int after(void) { return 0; }\n",     // 13
        ));
        assert_eq!(extent_in(&src, 0, 16, Extent::Callable), Some(12));
        assert_eq!(extent_in(&src, 13, 9, Extent::Callable), Some(13));
    }

    #[test]
    fn a_declaration_marked_as_a_definition_ends_at_its_semicolon() {
        let src = lines("struct s {\n    ~s() = default;\n    int f() const;\n};\n");
        assert_eq!(extent_in(&src, 1, 6, Extent::Callable), Some(1));
        assert_eq!(extent_in(&src, 0, 8, Extent::Type), Some(3));
    }

    #[test]
    fn a_constructor_body_follows_its_member_initializers() {
        let src = lines(concat!(
            "box::box(int v) : base<int>{v}, a(v), b{v} {\n",
            "    init();\n",
            "}\n",
        ));
        assert_eq!(extent_in(&src, 0, 8, Extent::Callable), Some(2));
    }

    #[test]
    fn a_variable_ends_with_its_initializer_and_an_enumerator_at_its_comma() {
        let src = lines(concat!(
            "static const int table[] = {\n",
            "    f(1), f(2),\n",
            "};\n",
            "enum e { A = 1,\n",
            "  B };\n",
        ));
        assert_eq!(extent_in(&src, 0, 22, Extent::Term), Some(2));
        assert_eq!(extent_in(&src, 3, 10, Extent::Term), Some(3));
        assert_eq!(extent_in(&src, 4, 3, Extent::Term), Some(4));
    }

    #[test]
    fn a_name_inside_a_macros_arguments_or_a_file_that_ends_first_has_no_extent() {
        let src = lines("DEFINE_OP(add)\nint g(void) {\n");
        assert_eq!(extent_in(&src, 0, 13, Extent::Callable), None);
        assert_eq!(extent_in(&src, 1, 5, Extent::Callable), None);
    }

    #[test]
    fn a_macro_runs_over_its_continued_lines() {
        let src = lines("#define TWICE(x) \\\n    ((x) + \\\n     (x))\nint y;\n");
        assert_eq!(extent_in(&src, 0, 13, Extent::Macro), Some(2));
    }

    #[test]
    fn no_project_root_reads_nothing() {
        let mut src = SourceText::new("");
        assert_eq!(src.token_at("m.py", &[0, 0, 1]), None);
    }
}
