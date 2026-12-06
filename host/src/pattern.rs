//! Adapt legacy group numbering and Windows Unicode block names at
//! compile time. The cached pattern carries the same mapping for $ tokens.
use anyhow::{Context, Result};
use fancy_regex::{Captures, Regex, RegexBuilder};
use std::{borrow::Cow, collections::HashMap};

struct Slot {
    first: usize,
    repeated: Vec<usize>,
}
pub struct Pattern {
    pub re: Regex,
    slots: Vec<Slot>,
    names: HashMap<String, usize>,
}
fn build(source: &str) -> Result<Regex> {
    RegexBuilder::new(source)
        .multi_line(true)
        .backtrack_limit(500_000)
        .delegate_size_limit(4 * 1024 * 1024)
        .delegate_dfa_size_limit(1024 * 1024)
        .max_prog_size(1_000_000)
        .build()
        .context("Invalid or unsupported regular expression")
}

impl Pattern {
    pub fn new(source: &str) -> Result<Self> {
        let normalized = blocks(source);
        let mut re = build(&normalized)?;
        let mut slots = re
            .capture_names()
            .enumerate()
            .filter_map(|(i, n)| {
                n.is_none().then_some(Slot {
                    first: i,
                    repeated: vec![],
                })
            })
            .collect::<Vec<_>>();
        let mut names = HashMap::<String, usize>::new();
        for (i, name) in re.capture_names().enumerate() {
            let Some(name) = name else { continue };
            if let Some(&slot) = names.get(name) {
                slots[slot].repeated.push(i);
            } else {
                names.insert(name.into(), slots.len());
                slots.push(Slot {
                    first: i,
                    repeated: vec![],
                });
            }
        }
        if slots.iter().enumerate().any(|(n, s)| n != s.first)
            && let Cow::Owned(mapped) = backrefs(&normalized, &slots)
        {
            re = build(&mapped)?;
        }
        Ok(Self { re, slots, names })
    }
    pub fn last(&self) -> usize {
        self.slots.len() - 1
    }
    pub fn slot(&self, key: &str) -> Result<Option<usize>> {
        if !key.is_empty() && key.bytes().all(|b| b.is_ascii_digit()) {
            let n = key.parse::<i32>().context(crate::messages::Text(
                "Invalid capture group number.",
                "치환 값의 캡처 그룹 번호가 올바르지 않습니다.",
            ))? as usize;
            Ok((n < self.slots.len()).then_some(n))
        } else {
            Ok(self.names.get(key).copied())
        }
    }
    pub fn capture<'t>(&self, caps: &Captures<'t, str>, n: usize) -> &'t str {
        let slot = &self.slots[n];
        let mut best = caps.get(slot.first);
        for &i in &slot.repeated {
            if let Some(m) = caps.get(i)
                && best.is_none_or(|last| m.end() >= last.end())
            {
                best = Some(m)
            }
        }
        best.map_or("", |m| m.as_str())
    }
}

// Inspect ASCII escape markers, leaving UTF-8, escaped backslashes and
// character class escapes unchanged. Allocate only on an actual rewrite.
fn backrefs<'a>(source: &'a str, slots: &[Slot]) -> Cow<'a, str> {
    let b = source.as_bytes();
    let (mut start, mut i, mut depth) = (0, 0, 0usize);
    let mut out = String::new();
    while i < b.len() {
        match b[i] {
            b'[' => depth += 1,
            b']' => depth = depth.saturating_sub(1),
            b'\\' if i + 1 < b.len() => {
                let slash = i;
                i += 1;
                if depth == 0 && matches!(b[i], b'1'..=b'9') {
                    let digits = i;
                    while i < b.len() && b[i].is_ascii_digit() {
                        i += 1;
                    }
                    if let Ok(n) = source[digits..i].parse::<usize>()
                        && let Some(slot) = slots.get(n)
                        && slot.first != n
                    {
                        out.push_str(&source[start..=slash]);
                        out.push_str(&slot.first.to_string());
                        start = i;
                    }
                    continue;
                }
            }
            _ => {}
        }
        i += 1;
    }
    if start == 0 {
        return Cow::Borrowed(source);
    }
    out.push_str(&source[start..]);
    Cow::Owned(out)
}

fn blocks(source: &str) -> Cow<'_, str> {
    if !source.contains("{Is") {
        return Cow::Borrowed(source);
    }
    let mut rest = source;
    let mut out = String::new();
    while let Some(slash) = rest.find('\\') {
        out.push_str(&rest[..slash]);
        rest = &rest[slash + 1..];
        if let Some(after) = rest.strip_prefix('\\') {
            out.push_str(r"\\");
            rest = after;
            continue;
        }
        if (rest.starts_with("p{Is") || rest.starts_with("P{Is"))
            && let Some(end) = rest.find('}')
        {
            let range = match &rest[4..end] {
                "HangulSyllables" => Some("AC00-D7AF"),
                "HangulJamo" => Some("1100-11FF"),
                "HangulCompatibilityJamo" => Some("3130-318F"),
                "CJKUnifiedIdeographs" => Some("4E00-9FFF"),
                "CJKSymbolsandPunctuation" => Some("3000-303F"),
                "Hiragana" => Some("3040-309F"),
                "Katakana" => Some("30A0-30FF"),
                "BasicLatin" => Some("0000-007F"),
                "Latin-1Supplement" => Some("0080-00FF"),
                "HalfwidthandFullwidthForms" => Some("FF00-FFEF"),
                _ => None,
            };
            if let Some((lo, hi)) = range.and_then(|s| s.split_once('-')) {
                out.push_str(if rest.starts_with('P') { "[^" } else { "[" });
                out.push_str(&format!(r"\x{{{lo}}}-\x{{{hi}}}]"));
                rest = &rest[end + 1..];
                continue;
            }
        }
        out.push('\\');
    }
    out.push_str(rest);
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn leaves_literal_backslashes_untouched() {
        let slots = [
            Slot {
                first: 0,
                repeated: vec![],
            },
            Slot {
                first: 2,
                repeated: vec![],
            },
        ];
        assert_eq!(backrefs(r"\\1[\1]\1", &slots), r"\\1[\1]\2");
        assert_eq!(blocks(r"\\p{IsHangulSyllables}"), r"\\p{IsHangulSyllables}");
    }
}
