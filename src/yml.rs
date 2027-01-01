//! `m.yml`: a hand-written reader and writer for the one YAML shape yman
//! stores. The format is flat — scalars, sequences of scalars, and one
//! sequence of fixed-key maps — so a full YAML implementation costs more than
//! the dependency list should pay.
//!
//! The writer is byte-compatible with the `serde_yaml` 0.9.34 output this
//! replaced, so upgrading yman never rewrites a task folder on its own, except
//! for these values (found by writing a 115-value corpus through both
//! writers; every other value came out identical, non-BMP and private-use
//! characters included):
//!
//! - `nan`, `NaN`, `inf`, `-inf` and `0X1F` are written plain by serde_yaml
//!   and quoted here.
//! - U+0007, U+0008, U+000B, U+000C and U+0085 are `\a`, `\b`, `\v`, `\f` and
//!   `\N` there and `\x07`, `\x08`, `\x0B`, `\x0C` and `\x85` here (the reader
//!   takes both).
//! - U+2028 and U+2029 are single-quoted with two trailing spaces there and
//!   double-quoted as `\u2028` and `\u2029` here.
//! - U+FEFF, U+FFFE and U+FFFF are `\uFEFF` and so on there and written plain
//!   here.
//! - Unicode whitespace at an edge (U+00A0, U+3000) is written plain there and
//!   quoted here, because written plain it would not read back.
//!
//! The reader is more forgiving than the writer: `m.yml` is a file people
//! edit by hand and resolve merge conflicts in, so it also takes comments
//! after quoted scalars and the full libyaml escape set.

use crate::task::{Attachment, Meta, TaskType, Unknown, format_ts};
use anyhow::{Result, bail};
use chrono::{DateTime, Utc};

// ---------------------------------------------------------------- rendering

pub fn render(meta: &Meta) -> String {
    let mut out = String::new();
    scalar(&mut out, "status", &meta.status);
    seq(&mut out, "tags", &meta.tags);
    match &meta.assignee {
        Some(a) => scalar(&mut out, "assignee", a),
        None => out.push_str("assignee: null\n"),
    }
    scalar(&mut out, "created", &format_ts(&meta.created));
    scalar(&mut out, "updated", &format_ts(&meta.updated));
    if meta.attachments.is_empty() {
        out.push_str("attachments: []\n");
    } else {
        out.push_str("attachments:\n");
        for a in &meta.attachments {
            // The first key rides on the `- `, the rest line up under it.
            out.push_str("- path: ");
            out.push_str(&emit(&a.path, 4));
            out.push_str("\n  name: ");
            out.push_str(&emit(&a.name, 4));
            out.push_str("\n  added: ");
            out.push_str(&emit(&format_ts(&a.added), 4));
            out.push_str("\n  by: ");
            out.push_str(&emit(&a.by, 4));
            out.push('\n');
        }
    }
    seq(&mut out, "links", &meta.links);
    seq(&mut out, "related", &meta.related);
    if let Some(k) = meta.kind {
        scalar(&mut out, "type", k.as_str());
    }
    if let Some(closed) = &meta.closed {
        scalar(&mut out, "closed", &format_ts(closed));
    }
    // Keys this version does not know, replayed byte for byte. They come last
    // because the known shape above is what upgrading must not disturb.
    for u in &meta.unknown {
        out.push_str(&u.text);
    }
    out
}

fn scalar(out: &mut String, key: &str, value: &str) {
    out.push_str(key);
    out.push_str(": ");
    out.push_str(&emit(value, 2));
    out.push('\n');
}

fn seq(out: &mut String, key: &str, values: &[String]) {
    if values.is_empty() {
        out.push_str(key);
        out.push_str(": []\n");
        return;
    }
    out.push_str(key);
    out.push_str(":\n");
    for v in values {
        out.push_str("- ");
        out.push_str(&emit(v, 2));
        out.push('\n');
    }
}

/// One scalar, as it appears after `key: ` or `- `. Quoted only when the plain
/// form would read back as something else; a value with newlines becomes a
/// literal block indented by `indent`.
fn emit(s: &str, indent: usize) -> String {
    if s.contains('\n') {
        if let Some(block) = literal_block(s, indent) {
            return block;
        }
        return double_quote(s);
    }
    if s.chars().any(is_unprintable) {
        return double_quote(s);
    }
    if plain_is_safe(s) {
        s.to_string()
    } else {
        single_quote(s)
    }
}

/// How much further in each level of the document is indented. The block
/// indentation indicator is relative to the enclosing node, so it is this
/// whatever the absolute column works out to.
const STEP: usize = 2;

/// `|-`, `|` or `|+` plus the indented body. `None` when a literal block would
/// not round-trip: leading indentation and trailing blanks on a line are lost,
/// and a line of only Unicode whitespace reads back empty.
fn literal_block(s: &str, indent: usize) -> Option<String> {
    let trailing = s.len() - s.trim_end_matches('\n').len();
    let body = &s[..s.len() - trailing];
    if body.is_empty() {
        // Nothing but newlines: a keep-chomped block of blank lines. The
        // caller writes the newline that ends the header line.
        return Some(format!("|{STEP}+{}", "\n".repeat(trailing)));
    }
    for line in body.split('\n') {
        // A trailing blank on a line does not survive a block scalar, and a
        // non-empty line of only Unicode whitespace would read back as empty.
        if line.ends_with([' ', '\t'])
            || (!line.is_empty() && reads_blank(line))
            || line.chars().any(is_unprintable)
        {
            return None;
        }
    }
    let pad = " ".repeat(indent);
    let mut out = String::from("|");
    // A body that opens with a blank line gives the reader nothing to infer
    // the indentation from, so it has to be spelled out.
    if body.starts_with(['\n', ' ', '\t']) {
        out.push_str(&STEP.to_string());
    }
    out.push_str(match trailing {
        0 => "-",
        1 => "",
        _ => "+",
    });
    for line in body.split('\n') {
        out.push('\n');
        if !line.is_empty() {
            out.push_str(&pad);
            out.push_str(line);
        }
    }
    // `|+` keeps every trailing newline; the caller writes the last one.
    for _ in 1..trailing {
        out.push('\n');
    }
    Some(out)
}

fn is_unprintable(c: char) -> bool {
    (c.is_control() && c != '\n') || c == '\u{85}' || c == '\u{2028}' || c == '\u{2029}'
}

fn plain_is_safe(s: &str) -> bool {
    if s.is_empty() || resolves_to_non_string(s) {
        return false;
    }
    // The reader trims Unicode whitespace, not just space and tab.
    if s.trim() != s {
        return false;
    }
    // A leading `---` or `...` reads as a document marker.
    if s.starts_with("---") || s.starts_with("...") {
        return false;
    }
    let first = s.chars().next().expect("non-empty");
    // Indicators that open another YAML construct when they lead a scalar.
    if "#,[]{}&*!|>'\"%@`".contains(first) {
        return false;
    }
    // `-`, `?` and `:` only matter when a space (or nothing) follows.
    if "-?:".contains(first)
        && matches!(
            s[first.len_utf8()..].chars().next(),
            None | Some(' ') | Some('\t')
        )
    {
        return false;
    }
    // `: ` opens a mapping, ` #` opens a comment, a trailing `:` makes a key.
    if s.contains(": ") || s.contains(" #") || s.ends_with(':') {
        return false;
    }
    true
}

/// Would the plain form come back as null, a bool, or a number? This is the
/// YAML 1.2 core schema, which is what `serde_yaml` resolves against — `yes`
/// and `no` are plain strings, not booleans.
fn resolves_to_non_string(s: &str) -> bool {
    if matches!(
        s,
        "" | "~"
            | "null"
            | "Null"
            | "NULL"
            | "true"
            | "True"
            | "TRUE"
            | "false"
            | "False"
            | "FALSE"
    ) {
        return true;
    }
    let lower = s.to_ascii_lowercase();
    if matches!(lower.as_str(), ".inf" | "-.inf" | "+.inf" | ".nan") {
        return true;
    }
    if s.parse::<i64>().is_ok() || s.parse::<u64>().is_ok() || s.parse::<f64>().is_ok() {
        return true;
    }
    // Shapes Rust's parsers reject but a YAML reader accepts.
    let digits = lower.strip_prefix(['-', '+']).unwrap_or(&lower);
    if let Some(hex) = digits.strip_prefix("0x") {
        return !hex.is_empty() && hex.bytes().all(|b| b.is_ascii_hexdigit());
    }
    if let Some(oct) = digits.strip_prefix("0o") {
        return !oct.is_empty() && oct.bytes().all(|b| b.is_ascii_digit() && b < b'8');
    }
    if let Some(bin) = digits.strip_prefix("0b") {
        return !bin.is_empty() && bin.bytes().all(|b| b == b'0' || b == b'1');
    }
    false
}

fn single_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for ch in s.chars() {
        if ch == '\'' {
            out.push('\'');
        }
        out.push(ch);
    }
    out.push('\'');
    out
}

fn double_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0' => out.push_str("\\0"),
            '\u{1b}' => out.push_str("\\e"),
            c if is_unprintable(c) => {
                let n = c as u32;
                if n <= 0xff {
                    out.push_str(&format!("\\x{n:02X}"));
                } else {
                    out.push_str(&format!("\\u{n:04X}"));
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

// ------------------------------------------------------------------ parsing

pub fn parse(text: &str) -> Result<Meta> {
    let mut status: Option<String> = None;
    let mut tags: Vec<String> = Vec::new();
    let mut assignee: Option<String> = None;
    let mut created: Option<DateTime<Utc>> = None;
    let mut updated: Option<DateTime<Utc>> = None;
    let mut closed: Option<DateTime<Utc>> = None;
    let mut attachments: Vec<Attachment> = Vec::new();
    let mut links: Vec<String> = Vec::new();
    let mut related: Vec<String> = Vec::new();
    let mut kind: Option<TaskType> = None;
    let mut unknown: Vec<Unknown> = Vec::new();

    // A BOM would otherwise glue itself to the first key.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if is_blank(line) {
            i += 1;
            continue;
        }
        if line.starts_with([' ', '\t']) || line.starts_with("- ") || line == "-" {
            bail!("unexpected indentation on line {}", i + 1);
        }
        if line == "---" || line == "..." {
            i += 1;
            continue;
        }
        let start = i;
        let (key, rest) = split_key(line, i + 1)?;
        i += 1;
        match key.as_str() {
            "status" => status = Some(scalar_value(rest, &lines, &mut i)?),
            "assignee" => {
                assignee = opt_scalar_value(rest, &lines, &mut i)?
                    .filter(|a| !crate::task::is_unassigned(a))
            }
            "created" => {
                created = Some(timestamp(&scalar_value(rest, &lines, &mut i)?, "created")?)
            }
            "updated" => {
                updated = Some(timestamp(&scalar_value(rest, &lines, &mut i)?, "updated")?)
            }
            "closed" => {
                closed = opt_scalar_value(rest, &lines, &mut i)?
                    .map(|v| timestamp(&v, "closed"))
                    .transpose()?
            }
            "type" => {
                kind = opt_scalar_value(rest, &lines, &mut i)?
                    .filter(|v| !v.trim().is_empty())
                    .map(|v| {
                        TaskType::parse(&v).ok_or_else(|| {
                            let allowed: Vec<&str> =
                                TaskType::ALL.iter().map(|t| t.as_str()).collect();
                            anyhow::anyhow!("unknown type \"{v}\"; allowed: {}", allowed.join(", "))
                        })
                    })
                    .transpose()?
            }
            "tags" => tags = seq_value(rest, &lines, &mut i)?,
            "links" => links = seq_value(rest, &lines, &mut i)?,
            "related" => related = seq_value(rest, &lines, &mut i)?,
            "attachments" => attachments = attachments_value(rest, &lines, &mut i)?,
            // Unknown keys are kept verbatim and re-emitted after the known
            // ones, so a newer yman's fields survive an older one's rewrite.
            _ => {
                skip_block(&lines, &mut i);
                push_unknown(&mut unknown, key, &lines[start..i]);
            }
        }
    }

    // A bare `status:`, `status: null` or `status: '  '` is not a status; this
    // used to read back as the empty string and pass the check below.
    let Some(status) = status.filter(|s| !s.trim().is_empty()) else {
        bail!("missing field `status`");
    };
    let Some(created) = created else {
        bail!("missing field `created`");
    };
    let Some(updated) = updated else {
        bail!("missing field `updated`");
    };
    Ok(Meta {
        status,
        tags,
        assignee,
        created,
        updated,
        closed,
        attachments,
        links,
        related,
        kind,
        unknown,
    })
}

/// Keep the lines an unknown key owns, so `render` can replay them.
fn push_unknown(out: &mut Vec<Unknown>, key: String, block: &[&str]) {
    // `skip_block` also eats the blank and column-0 comment lines that follow the
    // value; they belong to nobody and are not preserved anywhere else.
    // Except under `|+` / `>+`: there the empty lines are the value's own.
    let keep = block
        .first()
        .and_then(|l| split_key(l, 0).ok())
        .and_then(|(_, rest)| block_header(rest))
        .is_some_and(|h| h.chomp == Some('+'));
    // Only a column-0 `#` line is a comment; an indented one inside a block
    // scalar is content.
    let mut end = block
        .iter()
        .rposition(|l| !reads_blank(l) && !l.starts_with('#'))
        .map_or(0, |p| p + 1);
    // Under `|+` / `>+` the empty lines right after the body are the value's
    // own; the first comment line ends them, and what follows belongs to nobody.
    if keep {
        while block.get(end).is_some_and(|l| reads_blank(l)) {
            end += 1;
        }
    }
    let mut text = String::new();
    for line in &block[..end] {
        text.push_str(line);
        text.push('\n');
    }
    // A repeated key is last-wins, the same as every known key. Replacing
    // rather than pushing also keeps the file from growing on every rewrite.
    out.retain(|u| u.key != key);
    out.push(Unknown { key, text });
}

/// An empty line as `read_block` sees it: nothing but whitespace, Unicode
/// whitespace included (`str::trim`). The writer must never put a
/// non-empty line like that into a block, or it would not read back.
fn reads_blank(line: &str) -> bool {
    line.trim().is_empty()
}

fn is_blank(line: &str) -> bool {
    let t = line.trim();
    t.is_empty() || t.starts_with('#')
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// `key: rest` on one line. `rest` is the remainder, possibly empty.
fn split_key(line: &str, lineno: usize) -> Result<(String, &str)> {
    let line = line.trim();
    match line.find(": ") {
        Some(colon) => Ok((unquote_key(&line[..colon]), line[colon + 2..].trim_start())),
        None => match line.strip_suffix(':') {
            Some(k) => Ok((unquote_key(k), "")),
            None => bail!("line {lineno} is not `key: value`"),
        },
    }
}

fn unquote_key(k: &str) -> String {
    let k = k.trim();
    let quoted = k.len() >= 2
        && ((k.starts_with('\'') && k.ends_with('\'')) || (k.starts_with('"') && k.ends_with('"')));
    if quoted {
        return read_scalar(k).unwrap_or_else(|_| k.to_string());
    }
    k.to_string()
}

fn scalar_value(rest: &str, lines: &[&str], i: &mut usize) -> Result<String> {
    Ok(opt_scalar_value(rest, lines, i)?.unwrap_or_default())
}

/// The value of a key: inline on its own line, or a literal/folded block
/// carried by the more-indented lines that follow.
fn opt_scalar_value(rest: &str, lines: &[&str], i: &mut usize) -> Result<Option<String>> {
    if let Some(block) = block_header(rest) {
        return Ok(Some(read_block(block, lines, i, 0)?));
    }
    if bare(rest).is_empty() {
        skip_block(lines, i);
        return Ok(None);
    }
    inline_value(rest)
}

/// Without its comment. A quoted value keeps its opening quote, so it never
/// looks empty or null.
fn bare(raw: &str) -> &str {
    strip_comment(raw.trim()).trim_end()
}

/// An inline value, or `None` for nothing, a comment alone, or null.
fn inline_value(raw: &str) -> Result<Option<String>> {
    if bare(raw).is_empty() || is_null_literal(raw) {
        return Ok(None);
    }
    Ok(Some(read_scalar(raw)?))
}

fn is_null_literal(rest: &str) -> bool {
    matches!(bare(rest), "null" | "~" | "Null" | "NULL")
}

#[derive(Clone, Copy)]
struct BlockHeader {
    folded: bool,
    /// `-` strips every trailing newline, `+` keeps them all, absent keeps one.
    chomp: Option<char>,
    /// An explicit indentation indicator, relative to the enclosing node.
    indent: Option<usize>,
}

fn block_header(rest: &str) -> Option<BlockHeader> {
    let rest = strip_comment(rest.trim()).trim_end();
    let mut chars = rest.chars();
    let folded = match chars.next()? {
        '|' => false,
        '>' => true,
        _ => return None,
    };
    let mut chomp = None;
    let mut indent = None;
    for c in chars {
        match c {
            '-' | '+' => chomp = Some(c),
            '1'..='9' => indent = Some(c as usize - '0' as usize),
            _ => return None,
        }
    }
    Some(BlockHeader {
        folded,
        chomp,
        indent,
    })
}

/// Every following line more indented than `parent`, dedented by the smallest
/// indentation among them — which is the block's own indentation, whether or
/// not the header spelled it out.
fn read_block(header: BlockHeader, lines: &[&str], i: &mut usize, parent: usize) -> Result<String> {
    let mut raw: Vec<(usize, &str)> = Vec::new();
    while *i < lines.len() {
        let line = lines[*i];
        if reads_blank(line) {
            raw.push((*i, ""));
            *i += 1;
            continue;
        }
        if indent_of(line) <= parent {
            break;
        }
        raw.push((*i, line));
        *i += 1;
    }
    // An explicit indicator wins: it is there precisely because the body's own
    // indentation cannot be inferred.
    let base = match header.indent {
        Some(n) => parent + n,
        None => raw
            .iter()
            .filter(|(_, l)| !reads_blank(l))
            .map(|(_, l)| indent_of(l))
            .min()
            .unwrap_or(0),
    };
    if header.indent.is_some() {
        for &(idx, l) in &raw {
            if !reads_blank(l) && indent_of(l) < base {
                bail!(
                    "line {} is indented less than its block's indentation indicator",
                    idx + 1
                );
            }
        }
    }
    let mut blanks = 0;
    while raw.last().is_some_and(|(_, l)| reads_blank(l)) {
        raw.pop();
        blanks += 1;
    }
    // `indent_of` counts ASCII spaces only, so `base` is always a char boundary
    // of a non-blank line.
    let body: Vec<String> = raw
        .iter()
        .map(|&(_, l)| {
            if reads_blank(l) {
                String::new()
            } else {
                l[base..].to_string()
            }
        })
        .collect();
    let mut text = if header.folded {
        fold(&body)
    } else {
        body.join("\n")
    };
    // `-` strips every trailing newline, `+` keeps the blank lines that
    // followed the body, and a bare header keeps exactly one.
    match header.chomp {
        Some('-') => {}
        Some('+') => {
            let keep = blanks + usize::from(!text.is_empty());
            for _ in 0..keep {
                text.push('\n');
            }
        }
        _ => {
            if !text.is_empty() {
                text.push('\n');
            }
        }
    }
    Ok(text)
}

/// Folded style, libyaml's rule. A line is "normal" when it is non-empty and
/// does not start with a space or tab. Between two normal lines the break
/// becomes a space; a normal line followed by empty lines and then another
/// normal line loses its own break (the empty lines each stay one newline);
/// every other break, next to a more-indented line or at the ends, is kept.
fn fold(body: &[String]) -> String {
    let normal = |l: &String| !l.is_empty() && !l.starts_with([' ', '\t']);
    let mut out = String::new();
    for (n, line) in body.iter().enumerate() {
        if n > 0 {
            let prev = &body[n - 1];
            if normal(prev) && normal(line) {
                out.push(' ');
            } else if normal(prev) && line.is_empty() {
                let next = body[n..].iter().find(|l| !l.is_empty());
                if !next.is_some_and(normal) {
                    out.push('\n');
                }
            } else {
                out.push('\n');
            }
        }
        out.push_str(line);
    }
    out
}

/// A flow sequence `[a, b]` on one line, optionally followed by a comment.
/// `None` when `rest` is not one. Items are split on every `,` before they
/// are unquoted, so a quoted item cannot hold a comma.
fn flow_items(rest: &str) -> Result<Option<Vec<String>>> {
    let Some(body) = rest.strip_prefix('[') else {
        return Ok(None);
    };
    let b = body.as_bytes();
    let mut k = 0;
    let mut close = None;
    // A quote opens a quoted scalar only at an item's first non-space byte;
    // mid-word (`it's`) it is a plain character.
    let mut item_start = true;
    while k < b.len() {
        let at_start = std::mem::replace(&mut item_start, false);
        match b[k] {
            b' ' | b'\t' => {
                item_start = at_start;
                k += 1;
            }
            b',' => {
                item_start = true;
                k += 1;
            }
            q @ (b'\'' | b'"') if at_start => {
                let inner = &body[k + 1..];
                match closing_quote(inner, q as char) {
                    Some(end) => k += end + 2,
                    None => break,
                }
            }
            b']' => {
                close = Some(k);
                break;
            }
            _ => k += 1,
        }
    }
    let Some(close) = close else {
        bail!("unterminated flow sequence: {rest}");
    };
    let after = &body[close + 1..];
    let comment = after.starts_with([' ', '\t']) && after.trim_start().starts_with('#');
    if !after.is_empty() && !comment {
        bail!("text after the closing bracket of a flow sequence: {rest}");
    }
    let mut out = Vec::new();
    for item in body[..close].split(',').map(str::trim) {
        if let Some(v) = inline_value(item)? {
            out.push(v);
        }
    }
    Ok(Some(out))
}

/// The next `- ` item of a block sequence starting at `*i`: skips blank and
/// comment lines, fixes the item indentation on the first item, and stops
/// (returns `None` without consuming) at a line that is not an item at that
/// indentation. On `Some((indent, text))` `*i` is past the item's own line;
/// `text` is what follows `- ` (empty for a bare `-`).
fn next_item<'a>(
    lines: &[&'a str],
    i: &mut usize,
    item_indent: &mut Option<usize>,
) -> Option<(usize, &'a str)> {
    while *i < lines.len() {
        let line = lines[*i];
        if is_blank(line) {
            *i += 1;
            continue;
        }
        let ind = indent_of(line);
        if ind != *item_indent.get_or_insert(ind) {
            return None;
        }
        let bare = line.trim_start();
        let item = match bare.strip_prefix("- ") {
            Some(item) => item,
            None if bare == "-" => "",
            None => return None,
        };
        *i += 1;
        return Some((ind, item));
    }
    None
}

fn seq_value(rest: &str, lines: &[&str], i: &mut usize) -> Result<Vec<String>> {
    let rest = rest.trim();
    if let Some(items) = flow_items(rest)? {
        return Ok(items);
    }
    if is_null_literal(rest) {
        return Ok(Vec::new());
    }
    if !bare(rest).is_empty() {
        // A bare scalar where a list belongs; take it as a one-element list.
        return Ok(vec![read_scalar(rest)?]);
    }
    let mut out = Vec::new();
    // A block sequence may be written flush with its key or indented under it;
    // whichever the first item uses is what the rest have to match.
    let mut item_indent: Option<usize> = None;
    while let Some((ind, item)) = next_item(lines, i, &mut item_indent) {
        match block_header(item) {
            Some(h) => out.push(read_block(h, lines, i, ind)?),
            None => {
                if let Some(v) = inline_value(item)? {
                    out.push(v);
                }
            }
        }
    }
    Ok(out)
}

fn attachments_value(rest: &str, lines: &[&str], i: &mut usize) -> Result<Vec<Attachment>> {
    if bare(rest) == "[]" || is_null_literal(rest) {
        return Ok(Vec::new());
    }
    if !bare(rest).is_empty() {
        bail!("`attachments` must be a list");
    }
    let mut out = Vec::new();
    let mut item_indent: Option<usize> = None;
    while let Some((ind, first)) = next_item(lines, i, &mut item_indent) {
        let mut fields: Vec<(String, String)> = Vec::new();
        if !bare(first).is_empty() {
            let (k, v) = split_key(first, *i)?;
            // The mapping inside a `- ` item starts one level in, so that is
            // what a block scalar here has to out-indent.
            let value = match block_header(v) {
                Some(h) => read_block(h, lines, i, ind + STEP)?,
                None => inline_value(v)?.unwrap_or_default(),
            };
            fields.push((k, value));
        }
        // Continuation keys of this item are indented past the `-`; anything
        // at or before it starts the next item, or the next top-level key.
        while *i < lines.len() {
            let cont = lines[*i];
            if is_blank(cont) {
                *i += 1;
                continue;
            }
            if indent_of(cont) <= ind {
                break;
            }
            let (k, v) = split_key(cont, *i + 1)?;
            let cont_indent = indent_of(cont);
            *i += 1;
            let value = match block_header(v) {
                Some(h) => read_block(h, lines, i, cont_indent)?,
                None => inline_value(v)?.unwrap_or_default(),
            };
            fields.push((k, value));
        }
        // Last-wins, matching the top level: whoever resolved a conflict by
        // hand most likely kept the lower half.
        let get = |name: &str| {
            fields
                .iter()
                .rev()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.clone())
        };
        let (Some(_), Some(name)) = (get("path"), get("name")) else {
            bail!("an attachment is missing `path` or `name`");
        };
        let Some(added) = get("added") else {
            bail!("attachment {name} is missing `added`");
        };
        // `path` must be present but is not read: storage.md says it is always
        // `f/<name>` and every reader locates the file by `name`. Refusing a
        // mismatch would turn a cosmetic hand edit into a broken task.
        out.push(Attachment {
            path: crate::task::attachment_rel(&name),
            name,
            added: timestamp(&added, "added")?,
            by: get("by").unwrap_or_default(),
        });
    }
    Ok(out)
}

/// Consume whatever an unrecognised key owns: every following indented or
/// `- ` line.
fn skip_block(lines: &[&str], i: &mut usize) {
    while *i < lines.len() {
        let line = lines[*i];
        if is_blank(line) {
            *i += 1;
            continue;
        }
        if indent_of(line) > 0 || line == "-" || line.starts_with("- ") {
            *i += 1;
            continue;
        }
        break;
    }
}

/// One scalar: plain (comment stripped), single-quoted, or double-quoted. A
/// quoted one may be followed by a comment, so the closing quote is found by
/// scanning, not by looking at the last character.
fn read_scalar(raw: &str) -> Result<String> {
    let s = raw.trim();
    let (quote, kind) = match s.chars().next() {
        Some('\'') => ('\'', "single"),
        Some('"') => ('"', "double"),
        _ => return Ok(strip_comment(s).trim_end().to_string()),
    };
    let body = &s[1..];
    let Some(end) = closing_quote(body, quote) else {
        bail!("unterminated {kind}-quoted string: {s}");
    };
    let after = &body[end + 1..];
    let comment = after.starts_with([' ', '\t']) && after.trim_start().starts_with('#');
    if !after.is_empty() && !comment {
        bail!("text after the closing quote of {kind}-quoted string: {s}");
    }
    let inner = &body[..end];
    if quote == '\'' {
        Ok(inner.replace("''", "'"))
    } else {
        unescape_double(inner)
    }
}

/// Byte offset in `body` of the quote that closes it: `''` is an escaped
/// quote inside single quotes, `\` escapes the next character inside double.
fn closing_quote(body: &str, quote: char) -> Option<usize> {
    let b = body.as_bytes();
    let q = quote as u8;
    let mut i = 0;
    while i < b.len() {
        if quote == '"' && b[i] == b'\\' {
            i += 2;
        } else if b[i] == q {
            if quote == '\'' && b.get(i + 1) == Some(&q) {
                i += 2;
            } else {
                return Some(i);
            }
        } else {
            i += 1;
        }
    }
    None
}

/// A `#` opens a comment at the start of a scalar or after whitespace.
fn strip_comment(s: &str) -> &str {
    let bytes = s.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if b == b'#' && (idx == 0 || bytes[idx - 1] == b' ' || bytes[idx - 1] == b'\t') {
            return &s[..idx];
        }
    }
    s
}

fn unescape_double(s: &str) -> Result<String> {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        let Some(esc) = chars.next() else {
            bail!("trailing backslash in double-quoted string");
        };
        match esc {
            'n' => out.push('\n'),
            't' => out.push('\t'),
            'r' => out.push('\r'),
            '0' => out.push('\0'),
            'e' => out.push('\u{1b}'),
            '"' => out.push('"'),
            '\\' => out.push('\\'),
            '/' => out.push('/'),
            ' ' => out.push(' '),
            '\t' => out.push('\t'),
            // The rest of the libyaml set; the writer emits none of them, a
            // file from another tool may.
            'a' => out.push('\u{07}'),
            'b' => out.push('\u{08}'),
            'v' => out.push('\u{0B}'),
            'f' => out.push('\u{0C}'),
            'N' => out.push('\u{85}'),
            '_' => out.push('\u{A0}'),
            'L' => out.push('\u{2028}'),
            'P' => out.push('\u{2029}'),
            'x' | 'u' | 'U' => {
                let width = match esc {
                    'x' => 2,
                    'u' => 4,
                    _ => 8,
                };
                let mut code = String::with_capacity(width);
                for _ in 0..width {
                    let Some(h) = chars.next() else {
                        bail!("truncated \\{esc} escape");
                    };
                    code.push(h);
                }
                let Ok(n) = u32::from_str_radix(&code, 16) else {
                    bail!("bad \\{esc} escape: {code}");
                };
                let Some(c) = char::from_u32(n) else {
                    bail!("bad \\{esc} escape: {code}");
                };
                out.push(c);
            }
            other => bail!("unknown escape \\{other}"),
        }
    }
    Ok(out)
}

fn timestamp(s: &str, field: &str) -> Result<DateTime<Utc>> {
    match DateTime::parse_from_rfc3339(s.trim()) {
        Ok(ts) => Ok(ts.with_timezone(&Utc)),
        Err(e) => bail!("`{field}` is not an RFC 3339 timestamp: {s}: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::task::now;

    fn meta() -> Meta {
        let ts = DateTime::parse_from_rfc3339("2026-09-16T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        Meta {
            status: "doing".into(),
            tags: vec!["auth".into(), "bug".into()],
            assignee: Some("Ivan".into()),
            created: ts,
            updated: ts,
            closed: None,
            attachments: vec![Attachment {
                path: "f/screenshot.png".into(),
                name: "screenshot.png".into(),
                added: ts,
                by: "Ivan".into(),
            }],
            links: vec!["https://example.com/issues/12".into()],
            related: vec!["5".into()],
            kind: None,
            unknown: Vec::new(),
        }
    }

    #[test]
    fn type_renders_between_related_and_closed_and_round_trips() {
        let mut m = meta();
        m.kind = Some(crate::task::TaskType::Epic);
        m.closed = Some(m.updated);
        m.unknown.push(Unknown {
            key: "zeta".into(),
            text: "zeta: 1\n".into(),
        });
        let text = render(&m);
        assert!(
            text.ends_with("related:\n- '5'\ntype: epic\nclosed: 2026-09-16T10:00:00Z\nzeta: 1\n"),
            "{text}"
        );
        assert_eq!(parse(&text).unwrap(), m);
        assert!(!render(&meta()).contains("type"));
    }

    #[test]
    fn type_reads_folded_and_treats_bare_and_null_as_absent() {
        let base = render(&meta());
        let kind = |v: &str| parse(&format!("{base}{v}")).unwrap().kind;
        assert_eq!(kind("type: Epic\n"), Some(crate::task::TaskType::Epic));
        assert_eq!(kind("type: ' bug '\n"), Some(crate::task::TaskType::Bug));
        assert_eq!(kind("type:\n"), None);
        assert_eq!(kind("type: null\n"), None);
    }

    #[test]
    fn type_rejects_an_unknown_value() {
        let base = render(&meta());
        let err = parse(&format!("{base}type: story\n"))
            .unwrap_err()
            .to_string();
        assert_eq!(
            err,
            "unknown type \"story\"; allowed: bug, feature, chore, epic"
        );
    }

    #[test]
    fn closed_round_trips_and_is_omitted_when_unset() {
        let plain = render(&meta());
        assert!(!plain.contains("closed"));
        let mut m = meta();
        m.closed = Some(m.updated);
        let text = render(&m);
        assert!(text.ends_with("\nclosed: 2026-09-16T10:00:00Z\n"), "{text}");
        assert_eq!(parse(&text).unwrap(), m);
        assert_eq!(render(&parse(&plain).unwrap()), plain);
    }

    #[test]
    fn closed_reads_empty_null_and_missing_as_unset_and_rejects_garbage() {
        let base = render(&meta());
        for v in ["closed:\n", "closed: null\n", "closed: ~\n"] {
            assert_eq!(parse(&format!("{base}{v}")).unwrap().closed, None, "{v}");
        }
        let err = parse(&format!("{base}closed: yesterday\n"))
            .unwrap_err()
            .to_string();
        assert!(
            err.starts_with("`closed` is not an RFC 3339 timestamp: yesterday: "),
            "{err}"
        );
    }

    #[test]
    fn closed_is_a_known_key_wherever_it_sits_and_precedes_unknown_keys() {
        let mut text = String::from("closed: 2026-09-16T10:00:00Z\n");
        text.push_str(&render(&meta()));
        text.push_str("zeta: 1\n");
        let m = parse(&text).unwrap();
        assert!(m.closed.is_some());
        assert_eq!(m.unknown.len(), 1);
        let out = render(&m);
        assert!(
            out.ends_with("closed: 2026-09-16T10:00:00Z\nzeta: 1\n"),
            "{out}"
        );
        assert_eq!(render(&parse(&out).unwrap()), out);
    }

    #[test]
    fn an_attachment_path_is_derived_from_its_name() {
        let doc = |path: &str| {
            let mut text = render(&meta());
            text = text.replace("path: f/screenshot.png", &format!("path: {path}"));
            parse(&text).unwrap()
        };
        for path in ["f/other.png", "elsewhere/screenshot.png"] {
            let m = doc(path);
            assert_eq!(m.attachments[0].path, "f/screenshot.png");
            assert!(render(&m).contains("- path: f/screenshot.png"));
        }
        let text = render(&meta());
        assert_eq!(render(&parse(&text).unwrap()), text);
    }

    #[test]
    fn renders_the_documented_shape() {
        assert_eq!(
            render(&meta()),
            "status: doing\n\
             tags:\n\
             - auth\n\
             - bug\n\
             assignee: Ivan\n\
             created: 2026-09-16T10:00:00Z\n\
             updated: 2026-09-16T10:00:00Z\n\
             attachments:\n\
             - path: f/screenshot.png\n\
             \x20 name: screenshot.png\n\
             \x20 added: 2026-09-16T10:00:00Z\n\
             \x20 by: Ivan\n\
             links:\n\
             - https://example.com/issues/12\n\
             related:\n\
             - '5'\n"
        );
    }

    #[test]
    fn empty_fields_render_flow_style() {
        let ts = now();
        let m = Meta::new("todo", vec![]);
        assert_eq!(
            render(&m),
            format!(
                "status: todo\ntags: []\nassignee: null\ncreated: {ts}\nupdated: {ts}\nattachments: []\nlinks: []\nrelated: []\n",
                ts = format_ts(&m.created)
            )
        );
        assert_eq!(parse(&render(&m)).unwrap(), m);
        let _ = ts;
    }

    #[test]
    fn a_whitespace_only_line_is_not_written_as_a_block() {
        assert_eq!(literal_block("a\n\u{a0}", 2), None);
        assert!(literal_block("a\n\nb", 2).is_some());
        let mut m = meta();
        m.links = vec!["a\n\u{a0}".into()];
        assert_eq!(parse(&render(&m)).unwrap().links, m.links);
    }

    #[test]
    fn round_trips_awkward_values() {
        for value in [
            "5",
            "0x1f",
            "0b101",
            "true",
            "null",
            "~",
            "",
            " padded ",
            "a: b",
            "a #b",
            "#lead",
            "- lead",
            "---",
            "...",
            "it's",
            "say \"hi\"",
            "back\\slash",
            "два слова",
            "line\nbreak",
            "trailing\n",
            "trailing\n\n",
            "\nleading",
            " indented\nlines",
            "tab\there",
            "esc\u{1b}ape",
            "Ivan\u{a0}",
            "\u{2003}em",
            "a\n\u{a0}",
            "\u{3000}\nb",
            "a\n\u{a0}\nb",
        ] {
            let mut m = meta();
            // A blank `status` reads back as missing, so it cannot round trip
            // and is covered by `an_empty_status_is_missing` instead.
            if !value.trim().is_empty() {
                m.status = value.to_string();
            }
            m.tags = vec![value.to_string()];
            // A blank assignee reads back as unassigned by design.
            m.assignee = (!crate::task::is_unassigned(value)).then(|| value.to_string());
            m.attachments[0].name = value.to_string();
            m.attachments[0].path = format!("f/{value}");
            m.links = vec![value.to_string()];
            let text = render(&m);
            let back = parse(&text).unwrap_or_else(|e| panic!("{value:?}: {e:#}\n{text}"));
            assert_eq!(back, m, "{value:?} round trip\n{text}");
        }
    }

    #[test]
    fn reads_what_a_person_would_write() {
        let text = "\
# a task someone edited by hand
status: doing      # still working on it
tags: [auth, bug]
assignee: 'Ivan'
created: 2026-09-16T10:00:00+02:00
updated: 2026-09-16T10:00:00Z
attachments:
  - path: f/a.png
    name: a.png
    added: 2026-09-16T10:00:00Z
    by: Ivan
links:
  -  https://example.com/issues/12
related: []
priority: 3
";
        let m = parse(text).unwrap();
        assert_eq!(m.status, "doing");
        assert_eq!(m.tags, ["auth", "bug"]);
        assert_eq!(m.assignee.as_deref(), Some("Ivan"));
        assert_eq!(format_ts(&m.created), "2026-09-16T08:00:00Z");
        assert_eq!(m.attachments.len(), 1);
        assert_eq!(m.attachments[0].name, "a.png");
        assert_eq!(m.links, ["https://example.com/issues/12"]);
        assert!(m.related.is_empty());
        // `priority` lives in the folder name, so the reader does not act on
        // it — but it does keep it, rather than eating it on the next write.
        assert_eq!(m.unknown.len(), 1);
        assert_eq!(m.unknown[0].key, "priority");
        assert_eq!(m.unknown[0].text, "priority: 3\n");
        assert!(render(&m).ends_with("priority: 3\n"));
    }

    #[test]
    fn reads_folded_and_literal_blocks() {
        let text = "\
status: |-
  one
  two
tags:
- >-
  folded
  onto one line
assignee: |
  keeps one newline
created: 2026-09-16T10:00:00Z
updated: 2026-09-16T10:00:00Z
";
        let m = parse(text).unwrap();
        assert_eq!(m.status, "one\ntwo");
        assert_eq!(m.tags, ["folded onto one line"]);
        assert_eq!(m.assignee.as_deref(), Some("keeps one newline\n"));
    }

    #[test]
    fn missing_required_fields_are_named() {
        let err = parse("tags: []\n").unwrap_err().to_string();
        assert_eq!(err, "missing field `status`");
        let err = parse("status: todo\n").unwrap_err().to_string();
        assert_eq!(err, "missing field `created`");
        let err = parse("status: todo\ncreated: 2026-09-16T10:00:00Z\n")
            .unwrap_err()
            .to_string();
        assert_eq!(err, "missing field `updated`");
    }

    #[test]
    fn a_bad_timestamp_says_which_field() {
        let err = parse("status: todo\ncreated: yesterday\nupdated: 2026-09-16T10:00:00Z\n")
            .unwrap_err()
            .to_string();
        assert!(
            err.starts_with("`created` is not an RFC 3339 timestamp: yesterday"),
            "{err}"
        );
    }

    #[test]
    fn conflict_markers_are_not_yaml() {
        let text = "\
status: todo
<<<<<<< HEAD
tags:
- a
=======
tags:
- b
>>>>>>> origin
created: 2026-09-16T10:00:00Z
updated: 2026-09-16T10:00:00Z
";
        assert!(parse(text).is_err());
    }

    #[test]
    fn unknown_blocks_survive_a_round_trip() {
        let text = "\
due: 2026-12-01
status: doing
custom:
  a: 1
  nested:
    deep: true
created: 2026-09-16T10:00:00Z
updated: 2026-09-16T10:00:00Z
estimate: |-
  two
  days
\"quoted\": 1
reviewers:
- ana
- bo

";
        let m = parse(text).unwrap();
        let keys: Vec<&str> = m.unknown.iter().map(|u| u.key.as_str()).collect();
        assert_eq!(keys, ["due", "custom", "estimate", "quoted", "reviewers"]);
        // The trailing blank line belongs to nobody and is not kept.
        assert_eq!(m.unknown[4].text, "reviewers:\n- ana\n- bo\n");

        let out = render(&m);
        let tail = out.split_once("related: []\n").unwrap().1;
        assert_eq!(
            tail,
            "due: 2026-12-01\n\
custom:\n  a: 1\n  nested:\n    deep: true\n\
estimate: |-\n  two\n  days\n\
\"quoted\": 1\n\
reviewers:\n- ana\n- bo\n"
        );
        assert_eq!(parse(&out).unwrap(), m);
    }

    #[test]
    fn quoted_scalar_followed_by_comment() {
        let text = "\
status: 'todo'  # x
assignee: \"Ivan # not a comment\" # but this is
tags:
  - 'it''s' # c
  - \"a\\\"b\"\t# c
created: 2026-09-16T10:00:00Z
updated: 2026-09-16T10:00:00Z
";
        let m = parse(text).unwrap();
        assert_eq!(m.status, "todo");
        assert_eq!(m.assignee.as_deref(), Some("Ivan # not a comment"));
        assert_eq!(m.tags, ["it's", "a\"b"]);
        for bad in ["status: 'todo' x", "status: 'todo'#x", "status: 'todo"] {
            let text =
                format!("{bad}\ncreated: 2026-09-16T10:00:00Z\nupdated: 2026-09-16T10:00:00Z\n");
            assert!(parse(&text).is_err(), "{bad}");
        }
    }

    fn with_stamps(head: &str) -> String {
        let status = if head.contains("status:") {
            ""
        } else {
            "status: todo\n"
        };
        format!("{status}{head}\ncreated: 2026-09-16T10:00:00Z\nupdated: 2026-09-16T10:00:00Z\n")
    }

    #[test]
    fn an_indentation_indicator_past_the_text_is_an_error() {
        let msg = "line 2 is indented less than its block's indentation indicator";
        for bad in ["status: |3\n  я", "status: |3\n  ab"] {
            let err = parse(&with_stamps(bad)).unwrap_err();
            assert_eq!(err.to_string(), msg, "{bad}");
        }
        assert!(parse(&with_stamps("tags:\n- |4\n  я")).is_err());
        for ok in ["status: |2\n   x", "status: |1\n  x"] {
            assert_eq!(parse(&with_stamps(ok)).unwrap().status, " x\n", "{ok}");
        }
    }

    #[test]
    fn a_flow_sequence_may_carry_a_comment() {
        let m = parse(&with_stamps("tags: [a, b]  # c")).unwrap();
        assert_eq!(m.tags, ["a", "b"]);
        let m = parse(&with_stamps("related: [] # x")).unwrap();
        assert!(m.related.is_empty());
        let m = parse(&with_stamps("links: ['a]b', \"c\"] # z")).unwrap();
        assert_eq!(m.links, ["a]b", "c"]);
        let m = parse(&with_stamps("tags: ['a #b']")).unwrap();
        assert_eq!(m.tags, ["a #b"]);
        let m = parse(&with_stamps("attachments: [] # x")).unwrap();
        assert!(m.attachments.is_empty());
        let m = parse(&with_stamps("tags: [it's, b]")).unwrap();
        assert_eq!(m.tags, ["it's", "b"]);
        let m = parse(&with_stamps("tags: [a\"b, 'c']")).unwrap();
        assert_eq!(m.tags, ["a\"b", "c"]);
        let err = parse(&with_stamps("tags: [a, b] x")).unwrap_err();
        assert_eq!(
            err.to_string(),
            "text after the closing bracket of a flow sequence: [a, b] x"
        );
        assert!(parse(&with_stamps("tags: [a, b]#c")).is_err());
        let err = parse(&with_stamps("tags: [a, b")).unwrap_err();
        assert_eq!(err.to_string(), "unterminated flow sequence: [a, b");
    }

    #[test]
    fn folded_blocks_fold_like_yaml() {
        let fold = |body: &str| {
            parse(&with_stamps(&format!("assignee: >-\n{body}")))
                .unwrap()
                .assignee
                .unwrap()
        };
        assert_eq!(fold("  a\n\n  b"), "a\nb");
        assert_eq!(fold("  a\n\n\n  b"), "a\n\nb");
        assert_eq!(fold("  a\n  b"), "a b");
        assert_eq!(fold("  a\n    x\n  b"), "a\n  x\nb");
        assert_eq!(fold("  a\n\n    x"), "a\n\n  x");
        assert_eq!(fold("\n  a"), "\na");
    }

    #[test]
    fn both_sequence_readers_share_item_rules() {
        let text = with_stamps(
            "tags:\n  - a\n# comment\n  -\n  - b\nattachments:\n  - path: p\n# comment\n    name: n\n    added: 2026-09-16T10:00:00Z\n  - path: q\n    name: m\n    added: 2026-09-16T10:00:00Z",
        );
        let m = parse(&text).unwrap();
        assert_eq!(m.tags, ["a", "b"]);
        assert_eq!(m.attachments.len(), 2);
        for key in ["tags", "attachments"] {
            let item = if key == "tags" {
                "x"
            } else {
                "path: p\n    name: n\n    added: 2026-09-16T10:00:00Z"
            };
            let text = with_stamps(&format!("{key}:\n  - {item}\n- x"));
            let err = parse(&text).unwrap_err();
            assert!(
                err.to_string()
                    .starts_with("unexpected indentation on line"),
                "{key}"
            );
        }
    }

    #[test]
    fn a_bom_is_not_part_of_the_first_key() {
        let m = parse(
            "\u{feff}status: todo\ncreated: 2026-09-16T10:00:00Z\nupdated: 2026-09-16T10:00:00Z\n",
        )
        .unwrap();
        assert_eq!(m.status, "todo");
        assert!(m.unknown.is_empty());
    }

    #[test]
    fn libyaml_escapes_are_read() {
        let text = "\
status: \"\\a\\b\\v\\f\\N\\_\\L\\P\\\t.\"
created: 2026-09-16T10:00:00Z
updated: 2026-09-16T10:00:00Z
";
        let m = parse(text).unwrap();
        assert_eq!(
            m.status,
            "\u{07}\u{08}\u{0B}\u{0C}\u{85}\u{A0}\u{2028}\u{2029}\t."
        );
    }

    #[test]
    fn keep_block_keeps_trailing_blank_lines() {
        let text = "\
status: todo
created: 2026-09-16T10:00:00Z
updated: 2026-09-16T10:00:00Z
notes: |+
  kept

# a comment belongs to nobody
";
        let m = parse(text).unwrap();
        assert_eq!(m.unknown[0].text, "notes: |+\n  kept\n\n");
        let again = parse(&render(&m)).unwrap();
        assert_eq!(again, m);
        // Without `+` the blank line is the file's, not the value's.
        let m = parse(&text.replace("|+", "|")).unwrap();
        assert_eq!(m.unknown[0].text, "notes: |\n  kept\n");
    }

    #[test]
    fn keep_block_drops_a_comment_before_a_trailing_blank() {
        let text = "status: todo\ncreated: 2026-09-16T10:00:00Z\nupdated: 2026-09-16T10:00:00Z\nnotes: |+\n  k\n\n# c\n\n";
        let m = parse(text).unwrap();
        assert_eq!(m.unknown[0].text, "notes: |+\n  k\n\n");
        assert_eq!(parse(&render(&m)).unwrap(), m);
    }

    #[test]
    fn keep_block_keeps_an_indented_hash_line() {
        let text = "status: todo\ncreated: 2026-09-16T10:00:00Z\nupdated: 2026-09-16T10:00:00Z\nnotes: |+\n  k\n  # x\n\n";
        let m = parse(text).unwrap();
        assert_eq!(m.unknown[0].text, "notes: |+\n  k\n  # x\n\n");
        assert_eq!(parse(&render(&m)).unwrap(), m);
    }

    #[test]
    fn plain_block_keeps_an_indented_hash_line() {
        let text = "status: todo\ncreated: 2026-09-16T10:00:00Z\nupdated: 2026-09-16T10:00:00Z\nnotes: |\n  k\n  # x\n";
        let m = parse(text).unwrap();
        assert_eq!(m.unknown[0].text, "notes: |\n  k\n  # x\n");
        assert_eq!(parse(&render(&m)).unwrap(), m);
    }

    #[test]
    fn unknown_duplicate_keys_are_last_wins() {
        let text = "\
status: todo
due: 1
created: 2026-09-16T10:00:00Z
updated: 2026-09-16T10:00:00Z
due: 2
";
        let m = parse(text).unwrap();
        assert_eq!(m.unknown.len(), 1);
        assert_eq!(m.unknown[0].text, "due: 2\n");
        assert_eq!(parse(&render(&m)).unwrap(), m);
    }

    #[test]
    fn an_attachment_takes_the_last_duplicate_key() {
        let text = "\
status: todo
created: 2026-09-16T10:00:00Z
updated: 2026-09-16T10:00:00Z
attachments:
- path: f/a.png
  name: a.png
  added: 2026-09-16T10:00:00Z
  by: ana
  by: bo
";
        let m = parse(text).unwrap();
        assert_eq!(m.attachments[0].by, "bo");
    }

    #[test]
    fn an_empty_status_is_missing() {
        for rest in ["", " null", " ~", " ''", " '  '"] {
            let text = format!(
                "status:{rest}\ncreated: 2026-09-16T10:00:00Z\nupdated: 2026-09-16T10:00:00Z\n"
            );
            let err = parse(&text).unwrap_err().to_string();
            assert_eq!(err, "missing field `status`", "status:{rest}");
        }
    }

    #[test]
    fn a_comment_after_null_or_nothing_is_not_data() {
        let doc = |head: &str| parse(&with_stamps(head)).unwrap();
        for head in ["assignee: null # x", "assignee: # x"] {
            assert_eq!(doc(head).assignee, None, "{head}");
        }
        for head in ["closed: null # x", "closed: # x"] {
            assert_eq!(doc(head).closed, None, "{head}");
        }
        for head in ["type: null # x", "type: # x"] {
            assert_eq!(doc(head).kind, None, "{head}");
        }
        for head in ["tags: null", "related: ~", "links: NULL # x", "tags: # x"] {
            let m = doc(head);
            let list = match head.split(':').next().unwrap() {
                "tags" => &m.tags,
                "related" => &m.related,
                _ => &m.links,
            };
            assert!(list.is_empty(), "{head}");
        }
        assert_eq!(doc("tags: # x\n- a").tags, ["a"]);
        let err = parse(&with_stamps("status: null # x")).unwrap_err();
        assert_eq!(err.to_string(), "missing field `status`");
        let m = parse(&with_stamps("due: null # x")).unwrap();
        assert_eq!(m.unknown[0].text, "due: null # x\n");
    }

    #[test]
    fn null_inside_a_list_or_attachment_is_no_value() {
        let tags = |head: &str| parse(&with_stamps(head)).unwrap().tags;
        for line in ["- null", "- ~ # x", "- # x", "-"] {
            let head = format!("tags:\n- a\n{line}\n- b");
            assert_eq!(tags(&head), ["a", "b"], "{line}");
        }
        assert_eq!(tags("tags: [a, null]"), ["a"]);
        for (line, kept) in [("- ''", ""), ("- 'null'", "null"), ("- '# x'", "# x")] {
            let head = format!("tags:\n{line}");
            assert_eq!(tags(&head), [kept], "{line}");
        }
        let m = parse(&with_stamps("assignee: 'null' # x")).unwrap();
        assert_eq!(m.assignee.as_deref(), Some("null"));

        let doc = |head: &str| parse(&with_stamps(head)).unwrap();
        assert!(doc("attachments: null # x").attachments.is_empty());
        let item =
            "attachments: # x\n- path: f/a.png\n  name: a.png\n  added: 2026-09-16T10:00:00Z";
        assert_eq!(doc(item).attachments.len(), 1);
        let item =
            "attachments:\n- # x\n  path: f/a.png\n  name: a.png\n  added: 2026-09-16T10:00:00Z";
        assert_eq!(doc(item).attachments.len(), 1);
        let with_by = |field: &str| {
            doc(&format!(
                "attachments:\n- path: f/a.png\n  name: a.png\n  added: 2026-09-16T10:00:00Z\n  {field}"
            ))
            .attachments[0]
                .by
                .clone()
        };
        assert_eq!(with_by("by: null # x"), "");
        let with_name = |field: &str| {
            doc(&format!(
                "attachments:\n- path: f/a.png\n  {field}\n  added: 2026-09-16T10:00:00Z"
            ))
            .attachments[0]
                .name
                .clone()
        };
        assert_eq!(with_name("name: null"), "");
        assert_eq!(with_name("name:"), "");

        let err = parse(&with_stamps("attachments:\n- null")).unwrap_err();
        assert_eq!(err.to_string(), "line 3 is not `key: value`");
        for head in ["tags: null\n- a", "tags: []\n- a"] {
            let err = parse(&with_stamps(head)).unwrap_err();
            assert_eq!(
                err.to_string(),
                "unexpected indentation on line 3",
                "{head}"
            );
        }
    }

    #[test]
    fn a_conflict_inside_an_unknown_block_still_fails() {
        let text = "\
status: todo
created: 2026-09-16T10:00:00Z
updated: 2026-09-16T10:00:00Z
reviewers:
<<<<<<< HEAD
- ana
=======
- bo
>>>>>>> origin
";
        assert!(parse(text).is_err());
    }
}
