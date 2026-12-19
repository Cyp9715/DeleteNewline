//! The editor, clipboard, offline command and MCP all enter through transform().
use crate::{
    messages::{self, RuleNumber, Text},
    pattern::Pattern,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Rule {
    #[serde(
        rename = "RegexExpression",
        alias = "regex",
        alias = "pattern",
        deserialize_with = "crate::data::nullable"
    )]
    pub pattern: String,
    #[serde(
        rename = "Replace",
        alias = "replace",
        alias = "replacement",
        deserialize_with = "crate::data::nullable"
    )]
    pub replacement: String,
}

pub(crate) const LINE_BREAKS: &str = r"\R+";
pub(crate) const CR_LF: &str = r"[\r\n]+";
const MAX_RESULT: usize = 64 * 1024 * 1024;
const MATCH_BUDGET: Duration = Duration::from_millis(250);
const CHAIN_BUDGET: Duration = Duration::from_secs(2);
static CACHE: Mutex<VecDeque<(String, Arc<Pattern>)>> = Mutex::new(VecDeque::new());

fn compile(pattern: &str) -> Result<Arc<Pattern>> {
    {
        let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = cache.iter().position(|(key, _)| key == pattern) {
            let hit = cache.remove(i).unwrap();
            let re = hit.1.clone();
            cache.push_front(hit);
            return Ok(re);
        }
    }
    // Keep compilation and matching outside the cache lock.
    let result = Arc::new(Pattern::new(pattern)?);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if cache.len() >= 12 {
        cache.pop_back();
    }
    cache.push_front((pattern.into(), result.clone()));
    Ok(result)
}

// Decode Regex.Unescape's replacement escapes before evaluating $ tokens.
fn unescape(s: &str) -> Result<std::borrow::Cow<'_, str>> {
    if !s.contains('\\') {
        return Ok(s.into());
    }
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        let Some(code) = chars.next() else { break };
        let value = match code {
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            'a' => '\x07',
            'b' => '\x08',
            'f' => '\x0c',
            'v' => '\x0b',
            'e' => '\x1b',
            'c' => {
                let v = chars
                    .next()
                    .context(Text(
                        "Missing control character.",
                        "치환 값의 제어 문자가 빠졌습니다.",
                    ))?
                    .to_ascii_uppercase();
                ensure!(
                    ('@'..='_').contains(&v),
                    Text(
                        "Invalid control escape.",
                        "치환 값의 제어 문자 이스케이프가 올바르지 않습니다."
                    )
                );
                (v as u8 - 64) as char
            }
            'x' | 'u' => {
                let mut n = 0;
                for _ in 0..if code == 'x' { 2 } else { 4 } {
                    n = n * 16
                        + chars.next().and_then(|v| v.to_digit(16)).context(Text(
                            "Invalid hexadecimal escape.",
                            "치환 값의 16진수 이스케이프가 올바르지 않습니다.",
                        ))?;
                }
                if (0xd800..=0xdbff).contains(&n) {
                    ensure!(
                        chars.next() == Some('\\') && chars.next() == Some('u'),
                        Text(
                            "Unpaired UTF-16 surrogate.",
                            "치환 값의 UTF-16 서로게이트 쌍이 불완전합니다."
                        )
                    );
                    let mut low = 0;
                    for _ in 0..4 {
                        low = low * 16
                            + chars.next().and_then(|v| v.to_digit(16)).context(Text(
                                "Invalid low surrogate.",
                                "치환 값의 UTF-16 하위 서로게이트가 올바르지 않습니다.",
                            ))?;
                    }
                    ensure!(
                        (0xdc00..=0xdfff).contains(&low),
                        Text(
                            "Invalid low surrogate.",
                            "치환 값의 UTF-16 하위 서로게이트가 올바르지 않습니다."
                        )
                    );
                    n = 0x10000 + (n - 0xd800) * 1024 + low - 0xdc00;
                }
                char::from_u32(n).context(Text(
                    "Invalid Unicode escape.",
                    "치환 값의 유니코드 이스케이프가 올바르지 않습니다.",
                ))?
            }
            '0'..='7' => {
                let mut n = code.to_digit(8).unwrap();
                for _ in 0..2 {
                    if let Some(d) = chars.peek().and_then(|v| v.to_digit(8)) {
                        n = n * 8 + d;
                        chars.next();
                    } else {
                        break;
                    }
                }
                (n as u8) as char
            }
            c if c.is_alphanumeric() || c == '_' => bail!(messages::BadEscape(c)),
            c => c,
        };
        out.push(value);
    }
    Ok(out.into())
}

#[derive(Debug)]
enum Part<'a> {
    Text(&'a str),
    Slot(usize),
    Before,
    After,
    Whole,
}
fn parts<'a>(compiled: &Pattern, replacement: &'a str) -> Result<Vec<Part<'a>>> {
    let mut out = Vec::new();
    let mut rest = replacement;
    while let Some(d) = rest.find('$') {
        if d != 0 {
            out.push(Part::Text(&rest[..d]));
        }
        rest = &rest[d + 1..];
        let Some(b) = rest.as_bytes().first() else {
            out.push(Part::Text("$"));
            break;
        };
        let mut used = 1;
        let part = match b {
            b'$' => Part::Text("$"),
            b'&' => Part::Slot(0),
            b'`' => Part::Before,
            b'\'' => Part::After,
            b'_' => Part::Whole,
            b'+' => Part::Slot(compiled.last()),
            b'0'..=b'9' | b'{' => {
                let key = if *b == b'{' {
                    if let Some(end) = rest.find('}') {
                        used = end + 1;
                        &rest[1..end]
                    } else {
                        used = 0;
                        ""
                    }
                } else {
                    used = rest.bytes().take_while(u8::is_ascii_digit).count();
                    &rest[..used]
                };
                let index = compiled.slot(key)?;
                if let Some(i) = index {
                    Part::Slot(i)
                } else {
                    used = 0;
                    Part::Text("$")
                }
            }
            _ => {
                used = 0;
                Part::Text("$")
            }
        };
        out.push(part);
        rest = &rest[used..];
    }
    if !rest.is_empty() {
        out.push(Part::Text(rest));
    }
    Ok(out)
}

fn append(out: &mut String, text: &str) -> Result<()> {
    ensure!(
        text.len() <= MAX_RESULT.saturating_sub(out.len()),
        messages::TOO_LARGE
    );
    out.push_str(text);
    Ok(())
}

pub fn validate(rules: &[Rule]) -> Result<()> {
    for rule in rules {
        if rule.pattern.is_empty() {
            continue;
        }
        let compiled = compile(&rule.pattern)?;
        let replacement = unescape(&rule.replacement)?;
        parts(&compiled, &replacement)?;
    }
    Ok(())
}
pub fn transform(mut text: String, rules: &[Rule]) -> Result<String> {
    let started = Instant::now();
    for (i, rule) in rules.iter().enumerate() {
        if rule.pattern.is_empty() {
            continue;
        }
        text = apply_rule(text, rule, started).with_context(|| RuleNumber(i + 1))?;
    }
    Ok(text)
}

fn apply_rule(mut text: String, rule: &Rule, started: Instant) -> Result<String> {
    // Compact runs in place. Only \R includes VT, FF, NEL, LS and PS.
    let unicode = rule.pattern == LINE_BREAKS;
    if (unicode || rule.pattern == CR_LF) && matches!(rule.replacement.as_str(), "" | " ") {
        let before = Instant::now();
        let mut bytes = text.into_bytes();
        let (mut read, mut written, mut start) = (0, 0, 0);
        while read < bytes.len() {
            let width = match &bytes[read..] {
                [b'\r' | b'\n', ..] => 1,
                [0x0b | 0x0c, ..] if unicode => 1,
                [0xc2, 0x85, ..] if unicode => 2,
                [0xe2, 0x80, 0xa8 | 0xa9, ..] if unicode => 3,
                _ => {
                    read += 1;
                    continue;
                }
            };
            if start != read || read == 0 {
                bytes.copy_within(start..read, written);
                written += read - start;
                if !rule.replacement.is_empty() {
                    bytes[written] = b' ';
                    written += 1;
                }
            }
            read += width;
            start = read;
        }
        if start != 0 {
            bytes.copy_within(start.., written);
            bytes.truncate(written + read - start);
            ensure!(bytes.len() <= MAX_RESULT, messages::TOO_LARGE);
        }
        // Every removed sequence is a complete UTF-8 code point. The only
        // inserted byte is ASCII space, and writes never pass the read cursor.
        text = unsafe { String::from_utf8_unchecked(bytes) };
        ensure!(
            before.elapsed() <= MATCH_BUDGET && started.elapsed() <= CHAIN_BUDGET,
            messages::TIMEOUT
        );
        return Ok(text);
    }
    let compiled = compile(&rule.pattern)?;
    let replacement = unescape(&rule.replacement)?;
    // Most cleanups replace matches with a literal or delete them. Avoid
    // building capture storage for every match unless $ tokens need it.
    let expand = replacement.contains('$');
    let parts = if expand {
        parts(&compiled, &replacement)?
    } else {
        Vec::new()
    };
    let mut out = String::new();
    let (mut pos, mut last) = (0, 0);
    let mut found = false;
    loop {
        let before = Instant::now();
        let (matched, captures) = if expand {
            let caps = compiled.re.captures_from_pos(text.as_str(), pos)?;
            let matched = caps
                .as_ref()
                .map(|c| c.get(0).context(messages::PREVIEW))
                .transpose()?;
            (matched, caps)
        } else {
            (compiled.re.find_from_pos(text.as_str(), pos)?, None)
        };
        ensure!(
            before.elapsed() <= MATCH_BUDGET && started.elapsed() <= CHAIN_BUDGET,
            messages::TIMEOUT
        );
        let Some(m) = matched else { break };
        if !found {
            out.reserve(text.len().min(1024 * 1024));
            found = true;
        }
        append(&mut out, &text[last..m.start()])?;
        if let Some(caps) = captures {
            for p in &parts {
                let add = match *p {
                    Part::Text(t) => t,
                    Part::Slot(n) => compiled.capture(&caps, n),
                    Part::Before => &text[..m.start()],
                    Part::After => &text[m.end()..],
                    Part::Whole => &text,
                };
                append(&mut out, add)?;
            }
        } else {
            append(&mut out, &replacement)?;
        }
        last = m.end();
        pos = last;
        if m.start() == last {
            let Some(next) = text[pos..].chars().next() else {
                break;
            };
            pos += next.len_utf8();
        }
    }
    if found {
        append(&mut out, &text[last..])?;
        text = out;
    }
    ensure!(started.elapsed() <= CHAIN_BUDGET, messages::TIMEOUT);
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn apply(s: &str, p: &str, r: &str) -> Result<String> {
        transform(
            s.to_owned(),
            &[Rule {
                pattern: p.into(),
                replacement: r.into(),
            }],
        )
    }
    #[test]
    fn unicode_and_crlf() {
        assert_eq!(
            apply("한글\r\n\n연습🌏\r", r"[\r\n]+", " ").unwrap(),
            "한글 연습🌏 "
        );
    }
    #[test]
    fn lookaround_and_backrefs() {
        assert_eq!(
            apply("ID: abc-abc, xy-xy", r"(?<=ID: )(\w+)-\1\b", "$1").unwrap(),
            "ID: abc, xy-xy"
        );
    }
    #[test]
    fn named_then_numeric() {
        assert_eq!(
            apply("ab", r"(?<x>a)(b)", r"${x}-$1-$2-$$-$0-$&-$+").unwrap(),
            "a-b-a-$-ab-ab-a"
        );
    }
    #[test]
    fn literal_and_escapes() {
        assert_eq!(
            apply("abc", r"(b)", r"[$`:$':$_]$7\n\t\uAC00\x20\\").unwrap(),
            "a[a:c:abc]$7\n\t가 \\c"
        );
    }
    #[test]
    fn starter_optimization_matches_general_engine() {
        for input in [
            "",
            "|\r가\r\n\n",
            "가\n\r⛵\r나",
            "a\r\nb\nc\rd",
            "안녕📚",
            "\u{2029}\u{85}가\u{2028}나\x0b\x0c\r\n다\u{2029}",
            " \t  \u{a0}…\u{2027}\u{202a}📚\r\u{2028}\n ",
        ] {
            for replacement in ["", " "] {
                assert_eq!(
                    apply(input, LINE_BREAKS, replacement).unwrap(),
                    apply(input, r"(?:\R)+", replacement).unwrap()
                );
                assert_eq!(
                    apply(input, r"[\r\n]+", replacement).unwrap(),
                    apply(input, r"(?:\r|\n)+", replacement).unwrap()
                );
            }
        }
    }
    #[test]
    fn literal_replacements_keep_match_boundaries_and_unicode() {
        for (source, pattern, expected) in [
            ("가  나\t\t다", r"[ \t]+", "가!나!다"),
            ("aabbcc", r"(.)\1", "!!!"),
            ("abc ab", r"(?<=a)b(?=c)", "a!c ab"),
            ("가😀나", r"(?=.)", "!가!😀!나"),
            ("a\nb\n", r"^", "!a\n!b\n!"),
            ("aab", r"(?:a|$)", "!!b!"),
        ] {
            assert_eq!(apply(source, pattern, "!").unwrap(), expected);
            assert_eq!(
                apply(source, pattern, "").unwrap(),
                expected.replace('!', "")
            );
        }
        assert_eq!(apply("a1b2", r"\d", r"\t").unwrap(), "a\tb\t");
        assert_eq!(apply("x", "(x)", r"\x241").unwrap(), "x");
    }

    #[test]
    fn empty_matches() {
        assert_eq!(apply("ab", ".*", "!").unwrap(), "!!");
        assert_eq!(apply("a\nb", "^", ">").unwrap(), ">a\n>b");
    }
    #[test]
    fn invalid_chain() {
        assert!(apply("a", "(", "").is_err());
        assert!(apply("a", "a", r"\q").is_err());
        assert_eq!(apply("input", "", r"\q").unwrap(), "input");
    }
    #[test]
    fn empty_result() {
        assert_eq!(apply("abc", ".*", "").unwrap(), "");
    }
    #[test]
    fn unicode_escapes() {
        assert_eq!(apply("X", "X", r"\uD83D\uDE00").unwrap(), "😀");
    }
    #[test]
    fn exponential_backtracking_is_limited() {
        let s = format!("{}!", "a".repeat(120));
        assert!(
            apply(&s, r"^(a+)+(?=b)$", "").is_err() || apply(&s, r"^(a+)+(?=b)$", "").unwrap() == s
        );
    }
}
