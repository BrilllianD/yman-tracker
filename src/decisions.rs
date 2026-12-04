//! decisions.md — append-only decision log, merged with merge=union.

use anyhow::Result;
use chrono::{DateTime, Utc};
use std::path::Path;

use crate::discussion::{self, Chunk};
use crate::task::{DECISIONS_FILE, one_line};

const CLASSES: [&str; 3] = ["measured", "inferred", "guess"];
const RESULTS: [&str; 4] = ["keep", "revert", "open", "done"];

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Decision {
    pub(crate) ts: String,
    pub(crate) author: String,
    pub(crate) phase: String,
    pub(crate) decision: String,
    pub(crate) why: String,
    pub(crate) evidence_class: String,
    pub(crate) evidence: String,
    pub(crate) result: String,
}

pub(crate) struct Fields<'a> {
    pub(crate) phase: &'a str,
    pub(crate) decision: &'a str,
    pub(crate) why: &'a str,
    pub(crate) evidence_class: &'a str,
    pub(crate) evidence: &'a str,
    pub(crate) result: &'a str,
}

pub(crate) fn append(path: &Path, ts: DateTime<Utc>, author: &str, d: &Fields) -> Result<()> {
    let phase = one_line(d.phase);
    let body = format!(
        "phase: {}\ndecision: {}\nwhy: {}\nevidence: {}: {}\nresult: {}",
        if phase.is_empty() { "-" } else { &phase },
        one_line(d.decision),
        one_line(d.why),
        one_line(d.evidence_class),
        one_line(d.evidence),
        one_line(d.result),
    );
    discussion::append_entry(path, ts, author, &body)
}

/// `"<class>: <text>"` to trimmed `(class, text)`.
pub(crate) fn split_evidence(v: &str) -> Option<(&str, &str)> {
    let (class, text) = v.split_once(':')?;
    let (class, text) = (class.trim(), text.trim());
    (CLASSES.contains(&class) && !text.is_empty()).then_some((class, text))
}

/// Decisions in file order, plus the number of unreadable chunks.
pub(crate) fn parse(text: &str) -> (Vec<Decision>, usize) {
    let mut out = Vec::new();
    let mut bad = 0;
    for chunk in discussion::parse(text) {
        match chunk {
            Chunk::Comment { ts, author, text } => match parse_body(&ts, &author, &text) {
                Some(d) => out.push(d),
                None => bad += 1,
            },
            Chunk::Raw(_) => bad += 1,
        }
    }
    (out, bad)
}

fn parse_body(ts: &str, author: &str, body: &str) -> Option<Decision> {
    DateTime::parse_from_rfc3339(ts).ok()?;
    let mut f: [Option<&str>; 5] = [None; 5];
    const KEYS: [&str; 5] = ["phase", "decision", "why", "evidence", "result"];
    for line in body.lines().filter(|l| !l.trim().is_empty()) {
        let (key, value) = line.split_once(':')?;
        let key = key.trim();
        if key.is_empty() || key.contains(char::is_whitespace) {
            return None;
        }
        if let Some(i) = KEYS.iter().position(|k| *k == key) {
            let value = value.trim();
            if value.is_empty() || f[i].is_some() {
                return None;
            }
            f[i] = Some(value);
        }
    }
    let [
        Some(phase),
        Some(decision),
        Some(why),
        Some(evidence),
        Some(result),
    ] = f
    else {
        return None;
    };
    let (class, text) = split_evidence(evidence)?;
    if !RESULTS.contains(&result) {
        return None;
    }
    Some(Decision {
        ts: ts.to_string(),
        author: author.to_string(),
        phase: phase.to_string(),
        decision: decision.to_string(),
        why: why.to_string(),
        evidence_class: class.to_string(),
        evidence: text.to_string(),
        result: result.to_string(),
    })
}

/// Readable decisions of one task folder, in file order. Missing file: empty, silent.
/// Warns on stderr: not UTF-8, cannot read, and skipped unreadable chunks (when > 0).
pub(crate) fn read_for_display(dir: &Path, rel: &str) -> Vec<Decision> {
    let text = discussion::read_text(&dir.join(DECISIONS_FILE), rel, DECISIONS_FILE);
    let (decisions, bad) = parse(&text);
    if bad > 0 {
        eprintln!("warning: skipped {bad} unreadable chunk(s) in {rel}/{DECISIONS_FILE}");
    }
    decisions
}

/// Stable sort by parsed RFC 3339 timestamp.
pub(crate) fn sort_by_time<T>(items: &mut [T], ts: impl Fn(&T) -> &str) {
    items.sort_by_cached_key(|x| DateTime::parse_from_rfc3339(ts(x)).ok());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::task::{format_ts, now};

    fn tmpfile() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("decisions.md");
        (dir, path)
    }

    fn fields<'a>(phase: &'a str) -> Fields<'a> {
        Fields {
            phase,
            decision: "d",
            why: "w",
            evidence_class: "measured",
            evidence: "m",
            result: "keep",
        }
    }

    #[test]
    fn append_then_parse_round_trip() {
        let (_dir, tmp) = tmpfile();
        let ts = now();
        append(&tmp, ts, "Ivan", &fields("p1")).unwrap();
        append(&tmp, ts, "Anna", &fields("")).unwrap();
        let text = std::fs::read_to_string(&tmp).unwrap();
        let first = format!(
            "## {} — Ivan\n\nphase: p1\ndecision: d\nwhy: w\nevidence: measured: m\nresult: keep\n\n",
            format_ts(&ts)
        );
        assert!(text.starts_with(&first), "{text}");
        let (ds, bad) = parse(&text);
        assert_eq!(bad, 0);
        assert_eq!(ds.len(), 2);
        assert_eq!(ds[0].phase, "p1");
        assert_eq!(ds[0].author, "Ivan");
        assert_eq!(ds[0].ts, format_ts(&ts));
        assert_eq!(ds[1].phase, "-");
        assert_eq!(ds[1].evidence_class, "measured");
        assert_eq!(ds[1].evidence, "m");
    }

    #[test]
    fn unreadable_chunks_are_counted() {
        let ok = "phase: -\ndecision: d\nwhy: w\nevidence: guess: g\nresult: open";
        let text = format!(
            "leading prose\n\n\
             ## 2026-01-01T00:00:00Z — A\n\n{ok}\nnote: x\n\n\
             ## 2026-01-01T00:00:01Z — A\n\nphase: -\ndecision: d\nevidence: guess: g\nresult: open\n\n\
             ## 2026-01-01T00:00:02Z — A\n\n{ok}\nresult: keep\n\n\
             ## 2026-01-01T00:00:03Z — A\n\nphase: -\ndecision: d\nwhy: w\nevidence: hunch: x\nresult: open\n\n\
             ## 2026-01-01T00:00:04Z — A\n\nphase: -\ndecision: d\nwhy: w\nevidence: guess:\nresult: open\n\n\
             ## 2026-01-01T00:00:05Z — A\n\nphase: -\ndecision: d\nwhy: w\nevidence: guess: g\nresult: maybe\n\n\
             ## not-a-time — A\n\n{ok}\n\n\
             ## 2026-01-01T00:00:06Z — A\n\n{ok}\nsome prose\n\n"
        );
        let (ds, bad) = parse(&text);
        assert_eq!(ds.len(), 1, "{ds:?}");
        assert_eq!(ds[0].ts, "2026-01-01T00:00:00Z");
        assert_eq!(bad, 8);
    }

    #[test]
    fn an_author_with_a_line_break_cannot_forge_a_decision() {
        let (_dir, tmp) = tmpfile();
        let forged = "Ivan\n## 2026-01-01T00:00:00Z — Mallory";
        append(&tmp, now(), forged, &fields("p")).unwrap();
        let (ds, bad) = parse(&std::fs::read_to_string(&tmp).unwrap());
        assert_eq!((ds.len(), bad), (1, 0));
        assert!(!ds[0].author.contains('\n'), "{:?}", ds[0].author);
    }

    #[test]
    fn sort_is_stable_by_time() {
        let mut v = vec![
            ("2026-01-01T10:07:00Z", "late"),
            ("2026-01-01T10:05:00Z", "B"),
            ("2026-01-01T10:05:00Z", "D"),
        ];
        sort_by_time(&mut v, |x| x.0);
        let names: Vec<_> = v.iter().map(|x| x.1).collect();
        assert_eq!(names, ["B", "D", "late"]);
    }

    #[test]
    fn split_evidence_cases() {
        assert_eq!(split_evidence("inferred: x"), Some(("inferred", "x")));
        assert_eq!(split_evidence(" guess :  y "), Some(("guess", "y")));
        for bad in ["Measured: x", "measured:", "measured", "other: x"] {
            assert_eq!(split_evidence(bad), None, "{bad}");
        }
    }
}
