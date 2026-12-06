//! Errors that cross into a window or toast must be safe to show in either
//! language. Keep their typed causes for the CLI and MCP diagnostics.
use anyhow::Error;
use fancy_regex::{CompileError, ParseError, RuntimeError};
use std::fmt;

#[derive(Debug, Clone, Copy)]
pub struct Text(pub &'static str, pub &'static str);

impl Text {
    pub fn get(self, ko: bool) -> &'static str {
        if ko { self.1 } else { self.0 }
    }
}

impl fmt::Display for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

// Only app-formatted text, never the raw error returned by a dependency.
#[derive(Debug)]
pub struct Formatted(pub String);

impl fmt::Display for Formatted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug)]
pub struct BadEscape(pub char);
impl fmt::Display for BadEscape {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Unrecognized replacement escape \\{}", self.0)
    }
}

#[derive(Debug)]
pub struct RuleNumber(pub usize);
impl fmt::Display for RuleNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Rule {}", self.0)
    }
}

#[derive(Debug)]
pub struct ServerPort(pub u16);
impl fmt::Display for ServerPort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Cannot start MCP on 127.0.0.1:{}", self.0)
    }
}

pub const STARTUP: Text = Text(
    "Could not start Delete Newline.",
    "Delete Newline을 시작할 수 없습니다.",
);
pub const LOAD: Text = Text(
    "Cannot read Settings.json. The file was left untouched.",
    "Settings.json을 읽을 수 없습니다. 기존 파일은 그대로 유지됩니다.",
);
pub const SAVE: Text = Text(
    "Could not save settings. Check write access and available disk space.",
    "설정을 저장할 수 없습니다. 쓰기 권한과 디스크 여유 공간을 확인하세요.",
);
pub const PORT: Text = Text(
    "Enter a port between 1 and 65535.",
    "1부터 65535 사이의 포트를 입력하세요.",
);
pub const SELECTION: Text = Text(
    "The selection changed. Select the items again.",
    "선택한 항목이 변경되었습니다. 다시 선택하세요.",
);
pub const GROUP_NAME: Text = Text(
    "Choose a non-empty, unique group name.",
    "다른 그룹과 겹치지 않는 이름을 입력하세요.",
);
pub const PROFILE: Text = Text(
    "This profile changed in another app. Reload it before editing.",
    "다른 곳에서 변경한 프로필입니다. 새로 고친 후 편집하세요.",
);
pub const PREVIEW: Text = Text(
    "Could not run the regex chain.",
    "정규식 체인을 실행할 수 없습니다.",
);
pub const TIMEOUT: Text = Text(
    "The regular expression timed out. Simplify the pattern or shorten the input.",
    "정규식 실행 시간이 초과되었습니다. 표현식을 단순화하거나 입력을 줄이세요.",
);
pub const TOO_LARGE: Text = Text(
    "The result exceeds 64 MiB. Shorten the input or adjust the rules.",
    "변환 결과가 64 MiB를 초과했습니다. 입력을 줄이거나 규칙을 수정하세요.",
);
pub const REQUEST: Text = Text(
    "Could not complete this action. Try again.",
    "요청을 처리할 수 없습니다. 다시 시도하세요.",
);

pub fn command(op: &str) -> Text {
    match op {
        "import" => Text(
            "Could not import settings. Check the file and its JSON format.",
            "설정을 가져올 수 없습니다. 파일과 JSON 형식을 확인하세요.",
        ),
        "export" => Text(
            "Could not export settings. Check write access to the destination.",
            "설정을 내보낼 수 없습니다. 저장 위치의 쓰기 권한을 확인하세요.",
        ),
        "preview" => PREVIEW,
        "edit" | "metadata" | "setting" => SAVE,
        "shortcut" => Text(
            "Could not register this shortcut. Choose another combination.",
            "단축키를 등록할 수 없습니다. 다른 조합을 선택하세요.",
        ),
        "group" | "ungroup" | "assign" | "arrange" | "reorder" | "combine" | "delete" => SELECTION,
        _ => REQUEST,
    }
}

pub fn display(error: &Error, ko: bool, fallback: Text) -> String {
    if let Some(Formatted(text)) = error.downcast_ref::<Formatted>() {
        return text.clone();
    }
    if let Some(ServerPort(port)) = error.downcast_ref::<ServerPort>() {
        let taken = error
            .downcast_ref::<std::io::Error>()
            .is_some_and(|e| e.kind() == std::io::ErrorKind::AddrInUse);
        return match (ko, taken) {
            (true, true) => format!(
                "MCP 서버를 시작할 수 없습니다. {port}번 포트가 이미 사용 중입니다. 다른 포트를 선택하세요."
            ),
            (true, false) => format!(
                "MCP 서버를 시작할 수 없습니다. {port}번 포트를 사용할 수 있는지 확인하세요."
            ),
            (false, true) => {
                format!("Cannot start MCP. Port {port} is in use. Choose another port.")
            }
            (false, false) => format!("Cannot start MCP. Check whether port {port} is available."),
        };
    }
    let escaped;
    let text = if let Some(BadEscape(c)) = error.downcast_ref::<BadEscape>() {
        escaped = if ko {
            format!("치환 값에서 \\{c} 이스케이프를 사용할 수 없습니다.")
        } else {
            format!("Unrecognized replacement escape \\{c}.")
        };
        escaped.as_str()
    } else if let Some(cause) = error.downcast_ref::<fancy_regex::Error>() {
        regex(cause).get(ko)
    } else {
        error
            .downcast_ref::<Text>()
            .copied()
            .unwrap_or(fallback)
            .get(ko)
    };
    if let Some(RuleNumber(n)) = error.downcast_ref::<RuleNumber>() {
        return if ko {
            format!("{n}번 규칙 · {text}")
        } else {
            format!("Rule {n} · {text}")
        };
    }
    if let Some(json) = error.downcast_ref::<serde_json::Error>()
        && json.line() > 0
        && json.column() > 0
    {
        return if ko {
            format!("{text} ({}행 {}열)", json.line(), json.column())
        } else {
            format!("{text} (line {}, column {})", json.line(), json.column())
        };
    }
    text.into()
}

fn regex(error: &fancy_regex::Error) -> Text {
    use fancy_regex::Error as RegexError;
    const GROUP: Text = Text(
        "Check the capture group name or number in the backreference.",
        "역참조에 사용한 캡처 그룹의 이름이나 번호를 확인하세요.",
    );
    const COMPLEX: Text = Text(
        "The expression is too complex. Simplify the pattern.",
        "정규식이 너무 복잡합니다. 표현식을 단순화하세요.",
    );
    const INVALID: Text = Text(
        "The regular expression is invalid or unsupported.",
        "올바르지 않거나 지원하지 않는 정규식입니다.",
    );
    match error {
        RegexError::ParseError(_, cause) => match cause {
            ParseError::UnclosedOpenParen => Text(
                "A closing parenthesis is missing.",
                "닫는 괄호가 빠졌습니다.",
            ),
            ParseError::InvalidRepeat | ParseError::TargetNotRepeatable => Text(
                "Check the repetition operator and its target.",
                "반복 연산자와 반복할 대상을 확인하세요.",
            ),
            ParseError::RecursionExceeded => COMPLEX,
            ParseError::TrailingBackslash => Text(
                "The expression ends with an incomplete escape.",
                "정규식 끝의 이스케이프 문자가 불완전합니다.",
            ),
            ParseError::InvalidEscape(_) => Text(
                "Invalid escape in the regular expression.",
                "정규식의 이스케이프 문자가 올바르지 않습니다.",
            ),
            ParseError::InvalidHex
            | ParseError::InvalidCodepointValue
            | ParseError::UnclosedUnicodeName => Text(
                "Check the hexadecimal or Unicode escape.",
                "16진수 또는 유니코드 이스케이프를 확인하세요.",
            ),
            ParseError::InvalidClass => Text(
                "Check the character class and its brackets.",
                "문자 클래스와 대괄호를 확인하세요.",
            ),
            ParseError::UnknownFlag(_) | ParseError::ChangingUnicodeModeUnsupported => Text(
                "Unsupported regular expression flag.",
                "지원하지 않는 정규식 플래그입니다.",
            ),
            ParseError::InvalidBackref | ParseError::InvalidGroupNameBackref(_) => GROUP,
            ParseError::InvalidGroupName => Text(
                "Invalid capture group name.",
                "캡처 그룹 이름이 올바르지 않습니다.",
            ),
            _ => INVALID,
        },
        RegexError::CompileError(cause) => {
            match cause.as_ref() {
                CompileError::LookBehindNotConst
                | CompileError::VariableLookBehindRequiresFeature => Text(
                    "Use a fixed-length lookbehind.",
                    "후방 탐색에는 길이가 고정된 패턴을 사용하세요.",
                ),
                CompileError::InvalidBackref(_)
                | CompileError::InvalidGroupNameBackref(_)
                | CompileError::InvalidGroupName
                | CompileError::SubroutineCallTargetNotFound(_, _) => GROUP,
                CompileError::NamedBackrefOnly => Text(
                    "Use the capture group name for the backreference.",
                    "역참조에는 캡처 그룹 이름을 사용하세요.",
                ),
                CompileError::PatternTooComplex | CompileError::DfaBuildError(_, _) => COMPLEX,
                CompileError::LeftRecursiveSubroutineCall(_)
                | CompileError::NeverEndingRecursion => Text(
                    "Check the pattern for recursive calls.",
                    "정규식의 재귀 호출을 확인하세요.",
                ),
                CompileError::PatternCanNeverMatch => Text(
                    "This pattern cannot match any text.",
                    "일치하는 텍스트가 없는 패턴입니다.",
                ),
                _ => INVALID,
            }
        }
        RegexError::RuntimeError(
            RuntimeError::StackOverflow | RuntimeError::BacktrackLimitExceeded,
        ) => Text(
            "Backtracking limit reached. Simplify the pattern.",
            "백트래킹 한도를 초과했습니다. 정규식을 단순화하세요.",
        ),
        RegexError::RuntimeError(_) => PREVIEW,
        _ => INVALID,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        data::Settings,
        engine::{Rule, transform},
    };
    use anyhow::Context;
    use serde_json::json;

    fn check(error: Error, fallback: Text, en: &str, ko: &str) {
        let english = display(&error, false, fallback);
        let korean = display(&error, true, fallback);
        assert!(english.contains(en), "{english}");
        assert!(korean.contains(ko), "{korean}");
        assert!(
            !english.contains(ko) && !korean.contains(en),
            "{english} / {korean}"
        );
    }

    #[test]
    fn preview_numbers_rules_and_localizes_engine_errors() {
        for (pattern, replacement, en, ko) in [
            ("(", "", "parenthesis", "괄호"),
            ("a", r"\q", r"replacement escape \q", r"\q 이스케이프"),
            ("x", r"\u123", "hexadecimal", "16진수"),
            ("a", "$99999999999999", "group number", "그룹 번호"),
        ] {
            let cause = transform(
                "abc".into(),
                &[
                    Rule::default(),
                    Rule {
                        pattern: pattern.into(),
                        replacement: replacement.into(),
                    },
                ],
            )
            .unwrap_err();
            assert!(display(&cause, true, PREVIEW).starts_with("2번 규칙 · "));
            assert!(display(&cause, false, PREVIEW).starts_with("Rule 2 · "));
            check(cause, PREVIEW, en, ko);
        }
        let limit = fancy_regex::Error::RuntimeError(RuntimeError::BacktrackLimitExceeded);
        check(limit.into(), PREVIEW, "Backtracking", "백트래킹");
    }

    #[test]
    fn settings_validation_uses_the_active_language_even_when_importing_another() {
        let mut s = Settings::default();
        for (key, value, en, ko) in [
            ("McpPort", json!(65536), "port", "포트"),
            ("Theme", json!("none"), "theme", "테마"),
            ("Language", json!("unknown"), "language", "언어"),
        ] {
            check(
                s.setting(key, &value).unwrap_err(),
                command("import"),
                en,
                ko,
            );
        }
        check(s.index(0).unwrap_err(), REQUEST, "profile", "프로필");
        check(
            s.upsert_group(None, "", None).unwrap_err(),
            REQUEST,
            "group name",
            "이름",
        );
        let bad_file = serde_json::from_str::<serde_json::Value>("{\n  #}").unwrap_err();
        check(bad_file.into(), command("import"), "line 2", "2행");
    }

    #[test]
    fn localized_notifications_do_not_show_raw_system_diagnostics() {
        let busy = Err::<(), _>(std::io::Error::from(std::io::ErrorKind::AddrInUse))
            .context(ServerPort(39333))
            .unwrap_err();
        check(
            busy,
            REQUEST,
            "Port 39333 is in use",
            "39333번 포트가 이미 사용 중",
        );
        for fallback in [
            LOAD,
            SAVE,
            STARTUP,
            REQUEST,
            command("import"),
            command("export"),
            command("shortcut"),
            command("arrange"),
        ] {
            let raw = anyhow::anyhow!("private system diagnostic");
            assert_eq!(display(&raw, true, fallback), fallback.1);
            assert_eq!(display(&raw, false, fallback), fallback.0);
            assert_ne!(fallback.0, fallback.1);
        }
    }
}
