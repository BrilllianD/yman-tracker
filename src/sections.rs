//! `add --sections`: one markdown file, one task per `# ` heading.
//!
//! Parsed by hand, like `t.md` titles, by the same rule (`task::h1_text`): a
//! line that, after any leading whitespace, is `#` alone or `#` and whitespace
//! opens a section and is its title; everything up to the next one is the body. A
//! heading inside a fenced code block (``` or ~~~) is body text, so a shell
//! comment in an example does not split a task in two. Fences follow
//! CommonMark: three or more of one character open one, and only a run of the
//! same character, at least as long and with nothing after it, closes it. A
//! fence can be opened on a list item: any number of list markers at any
//! indentation, where a marker is `-`, `+`, `*`, or one to nine digits and `.`
//! or `)`, each followed by a space or tab (a task box `- [ ] ` and a quote
//! `> ` are not markers), count before the fence. A block opened on a list
//! item ends at the first line that is not blank, is indented no deeper than
//! the item's first marker, and is not the closing fence; a tab reaches the
//! next multiple of four. Two deviations from CommonMark are on purpose: a
//! line between the marker and the text of the item still belongs to the
//! block, and the closing fence may have any indentation. The fence line may
//! also be indented any amount (CommonMark makes four or more spaces indented
//! code), as before. A fence still open at the end of the file is refused
//! rather than swallowing every later heading. `##` and deeper are body text
//! too — a step's body can have its own structure.

use anyhow::{Result, bail};

/// `(title, body)` per section, in file order. `source` names the input in
/// errors. Every error is raised before the caller mints an id.
pub fn parse(text: &str, source: &str) -> Result<Vec<(String, String)>> {
    let source = if source == "-" { "stdin" } else { source };
    let mut out: Vec<(String, Vec<&str>)> = Vec::new();
    let mut fence: Option<Fence> = None;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for (n, line) in text.lines().enumerate() {
        let n = n + 1;
        fence.take_if(|f| f.left_by(line));
        if let Some(f) = &fence {
            if f.closed_by(line) {
                fence = None;
            }
        } else if let Some(f) = Fence::opened_by(line, n) {
            fence = Some(f);
        } else if let Some(title) = crate::task::h1_text(line) {
            if title.is_empty() {
                bail!("{source}: line {n}: empty title");
            }
            out.push((title.to_string(), Vec::new()));
            continue;
        }
        match out.last_mut() {
            Some((_, body)) => body.push(line),
            None if line.trim().is_empty() => {}
            None => bail!("{source}: line {n}: text before the first \"# \" heading"),
        }
    }
    if let Some(f) = fence {
        bail!("{source}: line {}: unclosed code fence", f.line);
    }
    if out.is_empty() {
        bail!("{source}: no \"# \" heading, so no tasks");
    }
    Ok(out
        .into_iter()
        .map(|(title, body)| (title, trim_blank_lines(&body)))
        .collect())
}

/// One open fence: its character, run length, the line it opened on, and the
/// indentation of the list item it sits on (`None` for a plain fence).
struct Fence {
    mark: char,
    len: usize,
    line: usize,
    item: Option<usize>,
}

impl Fence {
    /// A fence opened on `line` (line number `n`), after any list markers.
    fn opened_by(line: &str, n: usize) -> Option<Fence> {
        let rest = after_list_markers(line);
        let (mark, len, _) = fence_of(rest)?;
        let item = (rest.len() != line.len()).then(|| indent(line));
        Some(Fence {
            mark,
            len,
            line: n,
            item,
        })
    }

    /// A closing fence: same character, at least as long, nothing after it.
    /// List markers before it do not count.
    fn closed_by(&self, line: &str) -> bool {
        fence_of(line).is_some_and(|(mark, len, info)| {
            mark == self.mark && len >= self.len && info.is_empty()
        })
    }

    /// A fence on a list item ends at the first non-blank line indented no
    /// deeper than the item's first marker that is not the closing fence.
    fn left_by(&self, line: &str) -> bool {
        self.item.is_some_and(|item| {
            !line.trim().is_empty() && indent(line) <= item && !self.closed_by(line)
        })
    }
}

/// Leading indentation in columns; a tab reaches the next multiple of four.
fn indent(line: &str) -> usize {
    let mut col = 0;
    for b in line.bytes() {
        match b {
            b' ' => col += 1,
            b'\t' => col += 4 - col % 4,
            _ => break,
        }
    }
    col
}

/// Skip any list markers at the start of `line`: `-`, `+`, `*`, or one to
/// nine digits and `.` or `)`, each followed by a space or a tab. Nested
/// markers on one line each count. Returns `line` unchanged when there is
/// none.
fn after_list_markers(line: &str) -> &str {
    let mut rest = line;
    loop {
        let trimmed = rest.trim_start_matches([' ', '\t']);
        match list_marker(trimmed) {
            Some(after) => rest = after,
            None => return rest,
        }
    }
}

/// One list marker at the start of `s`, plus its following space or tab.
fn list_marker(s: &str) -> Option<&str> {
    let first = s.chars().next()?;
    let end = match first {
        '-' | '+' | '*' => 1,
        '0'..='9' => {
            let digits = s.bytes().take_while(|b| b.is_ascii_digit()).count();
            if digits > 9 {
                return None;
            }
            let next = s[digits..].chars().next()?;
            if !matches!(next, '.' | ')') {
                return None;
            }
            digits + 1
        }
        _ => return None,
    };
    let sep = s[end..].chars().next()?;
    matches!(sep, ' ' | '\t').then(|| &s[end + sep.len_utf8()..])
}

/// A fence line: its character, run length, and what follows the run (the
/// info string on an opening fence; must be empty on a closing one). A
/// backtick run followed by an info string that itself holds a backtick is
/// inline code, not a fence (CommonMark).
fn fence_of(line: &str) -> Option<(char, usize, &str)> {
    let head = line.trim_start();
    let c = head.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let len = head.bytes().take_while(|&b| b == c as u8).count();
    let info = head[len..].trim();
    (len >= 3 && !(c == '`' && info.contains('`'))).then_some((c, len, info))
}

/// The body without blank lines at either end, as `t.md` stores it.
fn trim_blank_lines(lines: &[&str]) -> String {
    let blank = |l: &&str| l.trim().is_empty();
    let start = lines.iter().position(|l| !blank(l)).unwrap_or(lines.len());
    let end = lines
        .iter()
        .rposition(|l| !blank(l))
        .map_or(start, |i| i + 1);
    lines[start..end].join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(text: &str) -> Vec<(String, String)> {
        parse(text, "plan.md").unwrap()
    }

    #[test]
    fn one_task_per_heading_with_trimmed_bodies() {
        let got = titles("\n# One\n\nbody one\n\n## sub\nmore\n\n#  Two  \n# Three\n\nlast\n");
        assert_eq!(
            got,
            [
                ("One".into(), "body one\n\n## sub\nmore".into()),
                ("Two".into(), String::new()),
                ("Three".into(), "last".into()),
            ]
        );
    }

    #[test]
    fn fenced_headings_stay_in_the_body() {
        let got = titles("# One\n```sh\n# a comment\n~~~\n```\n#not a heading\n# Two\n");
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].1, "```sh\n# a comment\n~~~\n```\n#not a heading");
        let got = titles("# One\n~~~\n# x\n```\n# y\n~~~\n# Two\n");
        assert_eq!(got.len(), 2, "a fence closes only on its own marker");
    }

    #[test]
    fn a_leading_bom_is_skipped() {
        let got = titles("\u{feff}# One\nbody\n");
        assert_eq!(got, [("One".into(), "body".into())]);
    }

    #[test]
    fn headings_follow_the_t_md_rule() {
        let got = titles("  # One\nx\n#\tTwo\n##\n#no\n");
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!(got[0], ("One".into(), "x".into()));
        assert_eq!(got[1], ("Two".into(), "##\n#no".into()));
    }

    #[test]
    fn crlf_is_read_like_lf() {
        let got = titles("# One\r\nbody\r\n# Two\r\n");
        assert_eq!(got[0], ("One".into(), "body".into()));
        assert_eq!(got[1].0, "Two");
    }

    #[test]
    fn bad_input_is_refused_with_the_line() {
        let err = |t: &str| parse(t, "plan.md").unwrap_err().to_string();
        assert_eq!(
            err("\nintro\n# One\n"),
            "plan.md: line 2: text before the first \"# \" heading"
        );
        assert_eq!(err("# One\n#\n"), "plan.md: line 2: empty title");
        assert_eq!(err("# One\n#   \n"), "plan.md: line 2: empty title");
        assert_eq!(err("\n\n"), "plan.md: no \"# \" heading, so no tasks");
        assert_eq!(
            parse("", "-").unwrap_err().to_string(),
            "stdin: no \"# \" heading, so no tasks"
        );
    }

    #[test]
    fn an_unclosed_fence_is_refused() {
        let err = parse("# One\n\n```sh\n# not a heading\n# Two\n", "plan.md").unwrap_err();
        assert_eq!(err.to_string(), "plan.md: line 3: unclosed code fence");
    }

    #[test]
    fn a_fence_line_with_an_info_string_does_not_close() {
        let got = titles("# One\n```\n```sh\n# inside\n```\n# Two\n");
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!(got[0].1, "```\n```sh\n# inside\n```");
        assert_eq!(got[1].0, "Two");
    }

    #[test]
    fn a_backtick_in_a_backtick_info_string_is_not_a_fence() {
        let got = titles("# A\n```x``` inline\n# B\n");
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!(got[0].1, "```x``` inline");
        let got = titles("# A\n~~~ a`b\n# inside\n~~~\n# B\n");
        assert_eq!(got.len(), 2, "{got:?}");
    }

    #[test]
    fn a_longer_fence_holds_a_shorter_one() {
        let got = titles("# One\n````md\n```\n# inside\n```\n````\n# Two\n");
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!(got[1].0, "Two");
        // And a different character does not close it either.
        let got = titles("# One\n~~~\n```\n# inside\n~~~~\n# Two\n");
        assert_eq!(got.len(), 2, "{got:?}");
    }

    #[test]
    fn a_fence_opened_on_a_list_item_is_a_fence() {
        let body = "- ```sh\n  # comment\n  ```";
        let got =
            titles("# One\n- ```sh\n  # comment\n  ```\n# Two\n- ```sh\n  # comment\n  ```\n");
        assert_eq!(
            got,
            [("One".into(), body.into()), ("Two".into(), body.into())]
        );
    }

    #[test]
    fn every_list_marker_opens_a_fence() {
        for marker in [
            "- ",
            "* ",
            "+ ",
            "1. ",
            "12) ",
            "123456789. ",
            "- - ",
            "1. - ",
            "  - ",
            "\t- ",
            "-\t",
        ] {
            let got = titles(&format!(
                "# A\n{marker}~~~\n        # x\n        ~~~\n# B\n"
            ));
            assert_eq!(got.len(), 2, "{marker:?}: {got:?}");
            assert_eq!(got[0].0, "A");
            assert_eq!(got[1].0, "B");
        }
        for line in [
            "-```",
            "a ```",
            "1 ```",
            "1234567890. ```",
            "- [ ] ```",
            "> ```",
        ] {
            let got = titles(&format!("# A\n{line}\n  # B\n"));
            assert_eq!(got.len(), 2, "{line:?}: {got:?}");
            assert_eq!(got[0].0, "A");
            assert_eq!(got[1].0, "B");
        }
    }

    #[test]
    fn a_list_marker_does_not_close_a_fence() {
        let got = titles("# A\n```\n- ```\n# x\n```\n# B\n");
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!(got[0], ("A".into(), "```\n- ```\n# x\n```".into()));
        assert_eq!(got[1], ("B".into(), String::new()));
    }

    #[test]
    fn a_block_ends_with_its_list_item() {
        // Never closed, then a heading, a plain block on its own line and another heading.
        let got = titles("# A\n- ```sh\n# B\n```\nx\n```\n# C\n");
        assert_eq!(got.len(), 3, "{got:?}");
        assert_eq!(got[0], ("A".into(), "- ```sh".into()));
        assert_eq!(got[1], ("B".into(), "```\nx\n```".into()));
        assert_eq!(got[2], ("C".into(), String::new()));

        // The next item opens its own block.
        let got = titles("# A\n- ```sh\n- ```sh\n  x\n  ```\n# B\n");
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!(got[0].1, "- ```sh\n- ```sh\n  x\n  ```");
        assert_eq!(got[1].0, "B");

        // A closing fence at column 0 closes an indented item's block.
        let got = titles("# A\n  - ```sh\n   body\n```\n# B\n");
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!(got[0].1, "  - ```sh\n   body\n```");
        assert_eq!(got[1].0, "B");

        // A tab reaches the next multiple of four: 4 is deeper than item 3.
        let got = titles("# A\n   - ```\n\t# x\n\t```\n# B\n");
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!(got[0].1, "   - ```\n\t# x\n\t```");
        assert_eq!(got[1].0, "B");

        // At the item's own depth: a tab behind four spaces is column 4, no
        // deeper than item 4, so it ends the never-closed block and opens a
        // section.
        let got = titles("# A\n    - ```\n\t# B\n");
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!(got[0], ("A".into(), "    - ```".into()));
        assert_eq!(got[1].0, "B");

        // A blank line does not end the item.
        let got = titles("# A\n- ```sh\n\n  # y\n  ```\n# B\n");
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!(got[0].0, "A");
        assert_eq!(got[0].1, "- ```sh\n\n  # y\n  ```");
        assert_eq!(got[1].0, "B");

        // Never closed at the end of the file, the error names the opening line.
        let err = parse("# One\n- ```sh\n  body\n", "plan.md").unwrap_err();
        assert_eq!(err.to_string(), "plan.md: line 2: unclosed code fence");
    }
}
