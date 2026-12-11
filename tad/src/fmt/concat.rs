//! The post-pass of tad fmt (decision 2026-12-11-sql-laid-out-by-sql-formatter, style D+): sql-formatter has
//! no option for a leading `||`, so every `||` chain in its output is laid out here, one operand per line,
//! the operator leading, whatever its length.
//!
//! It adds only line breaks and indentation, and only in code. What is not code is read whole by one
//! scanner: a string ('...' with '' inside, E'...' with backslash escapes), a quoted name ("..."), a
//! dollar-quoted string ($$...$$, $tag$...$tag$), a `--` comment and a `/* */` comment (which nest). A
//! line that begins or ends inside one is left as it is, so no space in it is ever trimmed. A line holding
//! a chain at its own level is split before each of its operators, at the line's indent; a chain inside a
//! parenthesised group opened and closed on the line has that group broken open, its contents one level
//! deeper. Repeated until nothing changes - each pass lowers the operators not yet leading a line or how
//! deep in a group they sit - so a second run changes nothing.
//!
//! The safety net: what the pass wrote is held to what the formatter wrote - the same code with its
//! whitespace taken out, and every string and comment byte for byte - or the pass is refused.
use std::ops::Range;

/// What a line begins or ends inside of.
#[derive(Clone, PartialEq, Eq, Debug)]
enum Open {
    Code,
    /// a `/* */` comment, how many deep
    Block(usize),
    /// a string or a quoted name, by its quote; `escapes` where a backslash escapes the next byte (E'...')
    Quoted {
        quote: u8,
        escapes: bool,
    },
    /// a dollar-quoted string, by its tag (empty for `$$`)
    Dollar(String),
}

/// One `||` found in a line's code: its byte offset and its paren depth relative to the line's start.
struct Operator {
    at: usize,
    depth: i32,
}

/// One parenthesis found in a line's code (never one inside a string or a comment).
struct Paren {
    at: usize,
    opens: bool,
    /// the depth before it
    depth: i32,
}

/// What reading a line found.
struct Scanned {
    operators: Vec<Operator>,
    parens: Vec<Paren>,
    /// the byte ranges that are strings or comments, in order
    literals: Vec<Range<usize>>,
    /// what the line leaves open for the next
    ends: Open,
}

/// The text with every `||` chain laid out one operand per line; `indent` is one level of indentation (the
/// style's tabWidth in spaces, or a tab). Refused, with why, where what it wrote is more than whitespace
/// changed in code.
pub fn lay_out_concats(text: &str, indent: &str) -> Result<String, String> {
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    while let Some(next) = one_pass(&lines, indent) {
        lines = next;
    }
    let mut out = lines.join("\n");
    if text.ends_with('\n') {
        out.push('\n');
    }
    only_whitespace_changed(text, &out).map(|()| out)
}

/// Every line laid out once; `None` when none had a chain left to lay out.
fn one_pass(lines: &[String], indent: &str) -> Option<Vec<String>> {
    let mut starts = Open::Code;
    let mut changed = false;
    let mut next = Vec::with_capacity(lines.len());
    for line in lines {
        let scanned = scan(line, &starts);
        match lay_out(line, &starts, &scanned, indent) {
            Some(laid) => {
                changed = true;
                next.extend(laid);
            }
            None => next.push(line.clone()),
        }
        starts = scanned.ends;
    }
    changed.then_some(next)
}

/// The line laid out anew, or `None` when it has no chain to lay out - or is not wholly code: one that
/// begins or ends inside a string or a comment is left as it is.
fn lay_out(line: &str, starts: &Open, scanned: &Scanned, indent: &str) -> Option<Vec<String>> {
    if *starts != Open::Code
        || scanned.ends != Open::Code
        || line.trim_start_matches(BLANK).starts_with("--")
    {
        return None;
    }
    let operators = not_leading(line, &scanned.operators);
    let level = operators.iter().map(|o| o.depth).min()?;
    let first = operators.iter().find(|o| o.depth == level)?;
    let line_indent = &line[..line.len() - line.trim_start_matches(BLANK).len()];
    let group = group_opened_before(scanned, first.at, level)
        .and_then(|open| group_closed_after(scanned, first.at, level).map(|close| (open, close)));
    match group {
        None if group_opened_before(scanned, first.at, level).is_some() => None,
        None => {
            let at_level: Vec<usize> = operators
                .iter()
                .filter(|o| o.depth == level)
                .map(|o| o.at)
                .collect();
            Some(split_before(line, line_indent, &at_level))
        }
        Some((open, close)) => Some(break_group_open(line, line_indent, indent, open, close)),
    }
}

/// Reads a line: its operators and parentheses in code, and the ranges that are strings or comments. A
/// literal that goes on over the line's end leaves its state in `ends`.
/// The whitespace the pass moves: spaces and tabs only (DuckDB reads a no-break space as part of a name).
const BLANK: &[char] = &[' ', '\t'];

/// A byte an SQL operator can be made of (PostgreSQL's operator characters, which DuckDB lexes alike).
fn is_operator_byte(c: u8) -> bool {
    b"+-*/<>=~!@#%^&|`?".contains(&c)
}

fn scan(line: &str, starts: &Open) -> Scanned {
    let b = line.as_bytes();
    let mut scanned = Scanned {
        operators: Vec::new(),
        parens: Vec::new(),
        literals: Vec::new(),
        ends: Open::Code,
    };
    let (mut i, mut depth) = (0, 0);
    let mut inside = starts.clone();
    if b.is_empty() && inside != Open::Code {
        scanned.literals.push(0..0);
        scanned.ends = inside;
        return scanned;
    }
    while i < b.len() {
        if inside != Open::Code {
            let from = i;
            (i, inside) = finish_literal(b, i, inside);
            scanned.literals.push(from..i);
            continue;
        }
        let from = i;
        match b[i] {
            q @ (b'\'' | b'"') => {
                let escapes = q == b'\'' && after_standalone_e(b, i);
                (i, inside) = finish_literal(b, i + 1, Open::Quoted { quote: q, escapes });
                scanned.literals.push(from..i);
            }
            b'-' if b.get(i + 1) == Some(&b'-') => {
                scanned.literals.push(i..b.len());
                return scanned;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                (i, inside) = finish_literal(b, i + 2, Open::Block(1));
                scanned.literals.push(from..i);
            }
            b'$' => match dollar_tag(b, i) {
                Some(tag) => {
                    let opened = i + tag.len() + 2;
                    (i, inside) = finish_literal(b, opened, Open::Dollar(tag));
                    scanned.literals.push(from..i);
                }
                None => i += 1,
            },
            b'(' | b')' => {
                let opens = b[i] == b'(';
                scanned.parens.push(Paren {
                    at: i,
                    opens,
                    depth,
                });
                depth += if opens { 1 } else { -1 };
                i += 1;
            }
            b'|' if b.get(i + 1) == Some(&b'|') => {
                // `||` alone, not the head or tail of a longer operator (DuckDB lexes `~||`, `<||`
                // and `|||` as one token): splitting one of those would change it
                let alone = (i == 0 || !is_operator_byte(b[i - 1]))
                    && !b.get(i + 2).is_some_and(|&c| is_operator_byte(c));
                if alone {
                    scanned.operators.push(Operator { at: i, depth });
                }
                i += 2;
            }
            _ => i += 1,
        }
    }
    scanned.ends = inside;
    scanned
}

/// Reads on from byte `i`, inside a literal of the kind `inside`: where it ends (the byte after its
/// closing delimiter, and code again) or the line's end with the literal still open.
fn finish_literal(b: &[u8], mut i: usize, inside: Open) -> (usize, Open) {
    match &inside {
        Open::Code => return (i, Open::Code),
        Open::Quoted { quote, escapes } => {
            while i < b.len() {
                let backslash = *escapes && b[i] == b'\\';
                let doubled = b[i] == *quote && b.get(i + 1) == Some(quote);
                if backslash || doubled {
                    i += 2;
                } else if b[i] == *quote {
                    return (i + 1, Open::Code);
                } else {
                    i += 1;
                }
            }
        }
        Open::Block(depth) => {
            let mut depth = *depth;
            while i < b.len() {
                if b[i..].starts_with(b"/*") {
                    depth += 1;
                    i += 2;
                } else if b[i..].starts_with(b"*/") {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        return (i, Open::Code);
                    }
                } else {
                    i += 1;
                }
            }
            return (b.len(), Open::Block(depth));
        }
        Open::Dollar(tag) => {
            let close = format!("${tag}$");
            while i < b.len() {
                if b[i..].starts_with(close.as_bytes()) {
                    return (i + close.len(), Open::Code);
                }
                i += 1;
            }
        }
    }
    (b.len(), inside)
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Whether the quote at `i` follows an `E` or `e` that stands alone (E'...': a string with backslash escapes).
fn after_standalone_e(b: &[u8], i: usize) -> bool {
    i >= 1 && matches!(b[i - 1], b'E' | b'e') && (i < 2 || !is_word(b[i - 2]))
}

/// The tag of the dollar-quoted string that opens at `i`: `$$` (an empty tag) or `$ident$`. A `$name`
/// parameter has no closing `$` and is no tag, and a `$` inside a word opens nothing.
fn dollar_tag(b: &[u8], i: usize) -> Option<String> {
    if i > 0 && (is_word(b[i - 1]) || b[i - 1] == b'$') {
        return None;
    }
    let word = &b[i + 1..];
    let len = word.iter().take_while(|&&c| is_word(c)).count();
    let named = len > 0 && !word[0].is_ascii_digit();
    (word.get(len) == Some(&b'$') && (len == 0 || named))
        .then(|| String::from_utf8_lossy(&word[..len]).into_owned())
}

/// The operators that do not already lead their line: those are laid out.
fn not_leading<'a>(line: &str, operators: &'a [Operator]) -> Vec<&'a Operator> {
    operators
        .iter()
        .filter(|o| !line[..o.at].trim_matches(BLANK).is_empty())
        .collect()
}

/// The `(` that opened, on this line, the group the chain at `level` sits in: the last one before the
/// chain that raised the depth to `level`.
fn group_opened_before(scanned: &Scanned, before: usize, level: i32) -> Option<usize> {
    scanned
        .parens
        .iter()
        .rev()
        .find(|p| p.opens && p.at < before && p.depth == level - 1)
        .map(|p| p.at)
}

/// The `)` that closes that group.
fn group_closed_after(scanned: &Scanned, after: usize, level: i32) -> Option<usize> {
    scanned
        .parens
        .iter()
        .find(|p| !p.opens && p.at > after && p.depth == level)
        .map(|p| p.at)
}

/// The line split before each of the operators `at`, every piece at the line's own indent. The pieces lose
/// the whitespace around the operators; the line's end is kept as it is (a comment may end in spaces).
fn split_before(line: &str, line_indent: &str, at: &[usize]) -> Vec<String> {
    let mut out = Vec::new();
    let mut from = line_indent.len();
    for &at in at {
        out.push(format!(
            "{line_indent}{}",
            line[from..at].trim_matches(BLANK)
        ));
        from = at;
    }
    out.push(format!(
        "{line_indent}{}",
        line[from..].trim_start_matches(BLANK)
    ));
    out
}

/// The group from `open` to `close` broken open: the line up to its `(`, its contents one level deeper on a
/// line of their own, then its `)` and what follows.
fn break_group_open(
    line: &str,
    line_indent: &str,
    indent: &str,
    open: usize,
    close: usize,
) -> Vec<String> {
    vec![
        line[..=open].trim_end_matches(BLANK).to_string(),
        format!(
            "{line_indent}{indent}{}",
            line[open + 1..close].trim_matches(BLANK)
        ),
        format!("{line_indent}{}", line[close..].trim_start_matches(BLANK)),
    ]
}

/// A text read as the net reads it: its code with the whitespace taken out (a mark where each string or
/// comment stood), and each string and comment as it is.
#[derive(PartialEq, Eq, Debug)]
struct Reading {
    code: String,
    literals: Vec<String>,
}

/// Reads a whole text with the scanner, a literal that goes on over lines as one.
fn read(text: &str) -> Reading {
    let mut reading = Reading {
        code: String::new(),
        literals: Vec::new(),
    };
    let mut starts = Open::Code;
    for line in text.lines() {
        let scanned = scan(line, &starts);
        let mut at = 0;
        for (n, range) in scanned.literals.iter().enumerate() {
            reading
                .code
                .extend(line[at..range.start].chars().filter(|c| !BLANK.contains(c)));
            if n == 0 && starts != Open::Code && range.start == 0 {
                if let Some(last) = reading.literals.last_mut() {
                    last.push('\n');
                    last.push_str(&line[range.clone()]);
                }
            } else {
                reading.code.push('\u{1}');
                reading.literals.push(line[range.clone()].to_string());
            }
            at = range.end;
        }
        reading
            .code
            .extend(line[at..].chars().filter(|c| !BLANK.contains(c)));
        starts = scanned.ends;
    }
    reading
}

/// The safety net: `after` is `before` with only whitespace in code changed - the same code once whitespace
/// is taken out, and every string and comment byte for byte - or why not.
fn only_whitespace_changed(before: &str, after: &str) -> Result<(), String> {
    let (was, is) = (read(before), read(after));
    if was.literals != is.literals {
        return Err("laying out its || chains would change a string or a comment".to_string());
    }
    if was.code != is.code {
        return Err("laying out its || chains would change more than whitespace".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn laid(text: &str) -> String {
        lay_out_concats(text, "  ").unwrap()
    }

    /// The formatter's output and what the style lays out of it, captured from the two keepassdx records
    /// the author chose the style on (decision 2026-12-11-sql-laid-out-by-sql-formatter).
    #[test]
    fn what_the_formatter_wrote_of_the_two_records_is_laid_out_as_chosen() {
        for (formatted, laid_out) in [
            (
                include_str!("../../tests/fmt/backlog-blocked.formatted.sql"),
                include_str!("../../tests/fmt/backlog-blocked.laid-out.sql"),
            ),
            (
                include_str!("../../tests/fmt/answer.formatted.sql"),
                include_str!("../../tests/fmt/answer.laid-out.sql"),
            ),
        ] {
            assert_eq!(laid(formatted), laid_out);
            assert_eq!(laid(laid_out), laid_out, "a second run changes nothing");
        }
    }

    #[test]
    fn a_chain_in_a_call_has_its_group_broken_open_one_operand_a_line() {
        assert_eq!(
            laid("    ) THEN error('a' || $x)\n"),
            "    ) THEN error(\n      'a'\n      || $x\n    )\n"
        );
    }

    #[test]
    fn a_chain_at_the_lines_own_level_is_split_before_each_operator() {
        assert_eq!(
            laid("      'a ' || $b || ' c'\n"),
            "      'a '\n      || $b\n      || ' c'\n"
        );
    }

    #[test]
    fn a_chain_around_a_subquery_keeps_its_operands_at_the_lines_indent() {
        let formatted = "      'x: ' || (\n        SELECT 1\n      ) || ' y'\n";
        let expected = "      'x: '\n      || (\n        SELECT 1\n      )\n      || ' y'\n";
        assert_eq!(laid(formatted), expected);
    }

    #[test]
    fn an_operator_in_a_string_or_a_comment_is_never_touched() {
        for same in [
            "SELECT 'a || b'\n",
            "SELECT 'it''s || here'\n",
            "SELECT \"a || b\"\n",
            "SELECT 1 -- a || b\n",
            "-- a header || with an operator\nSELECT 1\n",
            "/* a || b */ SELECT 1\n",
        ] {
            assert_eq!(laid(same), same);
        }
        assert_eq!(
            laid("SELECT 'a -- b' || 'c' -- d || e\n"),
            "SELECT 'a -- b'\n|| 'c' -- d || e\n"
        );
    }

    #[test]
    fn a_line_inside_a_comment_or_a_string_that_goes_on_is_left_as_it_is() {
        let comment = "/* one\n   a || b\n*/\nSELECT 1\n";
        assert_eq!(laid(comment), comment);
        let string = "SELECT 'one\na || b'\n";
        assert_eq!(laid(string), string);
    }

    #[test]
    fn a_line_already_led_by_the_operator_is_stable() {
        let text = "      'a'\n      || $b\n      || ' c'\n";
        assert_eq!(laid(text), text);
    }

    #[test]
    fn header_comment_lines_and_a_missing_final_newline_are_kept() {
        let text = "-- header || kept\n-- two\nSELECT 1";
        assert_eq!(laid(text), text);
    }

    #[test]
    fn the_indentation_is_the_one_given() {
        assert_eq!(
            lay_out_concats("f('a' || $x)\n", "\t").unwrap(),
            "f(\n\t'a'\n\t|| $x\n)\n"
        );
    }

    // the blockers of the review, each as the input that showed it

    #[test]
    fn a_longer_operator_ending_or_starting_in_bars_is_no_concat() {
        // DuckDB lexes `~||`, `<||` and `|||` as one operator each
        for same in [
            "SELECT a ~|| b\n",
            "SELECT a <|| b\n",
            "SELECT a ||| b\n",
            "SELECT a ||/ b\n",
        ] {
            assert_eq!(laid(same), same);
        }
        // `||` beside a space-separated operator is still the concat
        assert_eq!(laid("SELECT a || -1\n"), "SELECT a\n|| -1\n");
    }

    #[test]
    fn a_no_break_space_is_kept() {
        // DuckDB reads U+00A0 as part of a name: only spaces and tabs are moved
        let line = "SELECT a\u{a0} || b\n";
        assert_eq!(laid(line), "SELECT a\u{a0}\n|| b\n");
    }

    #[test]
    fn a_paren_in_a_string_is_no_paren() {
        assert_eq!(laid("f('a' || ')' )\n"), "f(\n  'a'\n  || ')'\n)\n");
        assert_eq!(laid("g('(' || 'x')\n"), "g(\n  '('\n  || 'x'\n)\n");
        // a group that does not close on the line is left as it is
        let open = "g(')' || 'x'\n";
        assert_eq!(laid(open), open);
    }

    #[test]
    fn a_dollar_quoted_string_is_read_whole_across_lines() {
        let same = "SELECT $$a || b\n  || c$$\n";
        assert_eq!(laid(same), same);
        let tagged = "SELECT $t$ a || b $t$\n";
        assert_eq!(laid(tagged), tagged);
        // an apostrophe inside does not open a string for the lines after it
        assert_eq!(
            laid("SELECT $$it's$$;\n'a' || 'b'\n"),
            "SELECT $$it's$$;\n'a'\n|| 'b'\n"
        );
    }

    #[test]
    fn a_parameter_is_no_dollar_tag() {
        assert_eq!(laid("  $id || $blocked_by\n"), "  $id\n  || $blocked_by\n");
    }

    #[test]
    fn a_backslash_escapes_in_an_e_string_only() {
        let same = "SELECT E'a\\' || b'\n";
        assert_eq!(laid(same), same);
        assert_eq!(
            laid("SELECT E'a\\\\' || 'b'\n"),
            "SELECT E'a\\\\'\n|| 'b'\n"
        );
        // an ordinary string ends at the quote whatever the backslash before it, and a name ending in e
        // is no E prefix
        assert_eq!(laid("SELECT 'a\\' || 'b'\n"), "SELECT 'a\\'\n|| 'b'\n");
        assert_eq!(
            laid("SELECT name'a\\' || 'b'\n"),
            "SELECT name'a\\'\n|| 'b'\n"
        );
    }

    #[test]
    fn what_a_string_or_comment_ends_a_line_with_is_kept() {
        let same = "x || 'foo  \nbar'\n";
        assert_eq!(laid(same), same);
        assert_eq!(laid("a || b -- c  \n"), "a\n|| b -- c  \n");
        assert_eq!(
            laid("f('a' || 'b') -- c  \n"),
            "f(\n  'a'\n  || 'b'\n) -- c  \n"
        );
    }

    #[test]
    fn block_comments_nest() {
        let same = "/* x /* y */ || z */ SELECT 1\n";
        assert_eq!(laid(same), same);
        let later = "SELECT 1 /* a /* b */ c || d */\n";
        assert_eq!(laid(later), later);
        assert_eq!(
            laid("/* a /* b */ */ 'a' || 'b'\n"),
            "/* a /* b */ */ 'a'\n|| 'b'\n"
        );
    }

    // the safety net

    #[test]
    fn the_net_lets_whitespace_in_code_change_and_nothing_else() {
        let before = "SELECT 'a  b' || ( 1 ) -- c  \n";
        assert_eq!(
            only_whitespace_changed(before, "SELECT 'a  b'\n  ||(1) -- c  \n"),
            Ok(())
        );
        // a space in a string, a comment's text, a character of code, code moved over a string
        for after in [
            "SELECT 'a b' || ( 1 ) -- c  \n",
            "SELECT 'a  b' || ( 1 ) -- c\n",
            "SELECT 'a  b' | ( 1 ) -- c  \n",
            "SELECT ( 1 ) || 'a  b' -- c  \n",
        ] {
            assert!(only_whitespace_changed(before, after).is_err(), "{after:?}");
        }
        let multi = "x 'a\n  b' y\n";
        assert!(only_whitespace_changed(multi, "x 'a\n b' y\n").is_err());
        assert_eq!(only_whitespace_changed(multi, "x\n'a\n  b'\ny\n"), Ok(()));
    }

    #[test]
    fn a_pass_that_trimmed_a_string_would_be_refused() {
        // what the pass did before the net: it trimmed the end of the line it split
        let formatted = "x || 'foo  \nbar'\n";
        let trimmed = "x\n|| 'foo\nbar'\n";
        assert_eq!(
            only_whitespace_changed(formatted, trimmed),
            Err("laying out its || chains would change a string or a comment".to_string())
        );
    }
}
