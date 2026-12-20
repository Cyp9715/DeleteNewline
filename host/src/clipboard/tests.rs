use super::*;
use crate::engine::Rule;
use std::cell::Cell;

const TARGET: Target = Target {
    window: 10,
    focus: 11,
    pid: 12,
};

fn request(id: u64, replacement: &str) -> Request {
    let mut p = Profile::new("Test");
    p.regex_chain.items.push(Rule {
        pattern: r"[\r\n]+".into(),
        replacement: replacement.into(),
    });
    Request {
        guard: Guard {
            id,
            target: TARGET,
            version: 4,
            started: Instant::now(),
        },
        profile: Arc::new(p),
    }
}

// Exercise the actual UTF-16 transfer buffer, without opening the user's clipboard.
fn value(block: &Allocation) -> String {
    unsafe {
        let data = GlobalLock(block.0).cast::<u16>();
        assert!(!data.is_null());
        let buffer = std::slice::from_raw_parts(data, GlobalSize(block.0) / 2);
        let len = buffer.iter().position(|c| *c == 0).unwrap();
        let text = String::from_utf16(&buffer[..len]).unwrap();
        GlobalUnlock(block.0);
        text
    }
}

#[test]
fn time_never_authorizes_using_a_new_clipboard_value() {
    let g = request(1, " ").guard;
    for ms in [0, 62, 95, 149, 150, 151, 330, 1800, 2100] {
        let at = g.started + Duration::from_millis(ms);
        assert_eq!(g.check(Some(TARGET), 4, at), Ok(()));
        assert_eq!(g.check(Some(TARGET), 5, at), Err(Outcome::Cancelled));
    }
    assert_eq!(
        g.check(Some(TARGET), 4, g.started + DEADLINE),
        Err(Outcome::TimedOut)
    );
}

#[test]
fn stale_window_focus_or_process_cancels_the_request() {
    let g = request(1, " ").guard;
    for changed in [
        None,
        Some(Target {
            window: 4,
            ..TARGET
        }),
        Some(Target { focus: 4, ..TARGET }),
        Some(Target { pid: 4, ..TARGET }),
    ] {
        assert_eq!(g.check(changed, 4, g.started), Err(Outcome::Cancelled));
    }
}

#[test]
fn a_copy_racing_the_lock_wins_even_after_a_busy_retry() {
    let g = request(1, " ").guard;
    let seq = Cell::new(4);
    let validate = || g.check(Some(TARGET), seq.get(), Instant::now());
    assert_eq!(
        commit(validate, || None::<()>, |_| panic!()),
        Err(Outcome::Busy)
    );
    assert_eq!(
        commit(
            validate,
            || {
                seq.set(5);
                Some(())
            },
            |_| panic!()
        ),
        Err(Outcome::Cancelled)
    );
    assert_eq!(
        commit(validate, || panic!(), |_: &()| panic!()),
        Err(Outcome::Cancelled)
    );
}

#[test]
fn the_lock_covers_the_entire_publication() {
    let locked = Cell::new(false);
    struct Lock<'a>(&'a Cell<bool>);
    impl Drop for Lock<'_> {
        fn drop(&mut self) {
            self.0.set(false);
        }
    }
    let result = commit(
        || Ok(()),
        || {
            locked.set(true);
            Some(Lock(&locked))
        },
        |_| {
            assert!(locked.get());
            Err(Outcome::WriteFailed)
        },
    );
    assert_eq!(result, Err(Outcome::WriteFailed));
    assert!(!locked.get());
}

#[test]
fn superseded_jobs_and_out_of_order_editor_replies_cannot_cross_profiles() {
    let mut c = Clipboard::new(null_mut());
    c.clear();
    let a = request(c.current(), "|");
    let old = a.guard.id;
    let old_output = prepare("first\nselection".into(), &a.profile, false);
    c.clear();
    let latest = c.current();
    c.editor = Some(request(latest, " "));
    assert!(c.take_editor_request(old).is_none());
    assert!(
        c.complete(Completion {
            request: a,
            result: old_output
        })
        .is_none()
    );
    let b = c.take_editor_request(latest).unwrap();
    assert!(c.take_editor_request(latest).is_none());
    let result = prepare("second\nselection".into(), &b.profile, false).unwrap();
    assert_eq!(value(result.text.as_ref().unwrap()), "second selection");
    c.clear();
    assert!(
        c.complete(Completion {
            request: b,
            result: Ok(result)
        })
        .is_none()
    );
}

#[test]
fn starter_joins_store_paragraphs_in_editor_and_native_copy_buffers() {
    let profile = crate::data::Settings::default().starter();
    for gap in [
        "\n\n",
        "\r\n\r\n",
        "\r",
        "\u{85}",
        "\u{2028}",
        "\u{2029}",
        "\x0b\x0c\r\n\u{2029}",
    ] {
        let original = format!("바로 붙여넣을 수 있습니다.{gap}기본 제공되는 delete-newline");
        for copied in [false, true] {
            let result = prepare(original.clone(), &profile, copied).unwrap();
            assert_eq!(result.status, Outcome::Changed);
            assert_eq!(
                value(result.text.as_ref().unwrap()),
                "바로 붙여넣을 수 있습니다. 기본 제공되는 delete-newline"
            );
        }
    }
}

#[test]
fn transformations_preserve_unicode_and_can_copy_unchanged_or_empty_results() {
    for (input, replace, expected, outcome) in [
        ("서울\r\n부산 😀", " ", "서울 부산 😀", Outcome::Changed),
        ("first\nsecond", "|", "first|second", Outcome::Changed),
        ("unchanged", " ", "unchanged", Outcome::Unchanged),
        ("\r\n", "", "", Outcome::Changed),
    ] {
        let r = request(1, replace);
        let p = prepare(input.into(), &r.profile, false).unwrap();
        assert_eq!(p.status, outcome);
        assert_eq!(value(p.text.as_ref().unwrap()), expected);
    }
}

#[test]
fn notification_compares_the_original_with_the_final_chain_output() {
    let rule = |pattern: &str, replacement: &str| Rule {
        pattern: pattern.into(),
        replacement: replacement.into(),
    };
    for (rules, expected, status) in [
        ([rule("X", "Y"), rule("A", "B")], "B", Outcome::Changed),
        ([rule("A", "B"), rule("B", "C")], "C", Outcome::Changed),
        ([rule("A", "B"), rule("B", "A")], "A", Outcome::Unchanged),
        ([rule("A", "A"), rule("X", "Y")], "A", Outcome::Unchanged),
        ([rule("A", "B"), rule("B", "")], "", Outcome::Changed),
    ] {
        let mut profile = Profile::new("Chain");
        profile.regex_chain.items = rules.into();
        for copied in [false, true] {
            let result = prepare("A".into(), &profile, copied).unwrap();
            assert_eq!(result.status, status);
            if copied && status == Outcome::Unchanged {
                assert!(result.text.is_none());
            } else {
                assert_eq!(value(result.text.as_ref().unwrap()), expected);
            }
        }
    }
}

#[test]
fn browser_paragraphs_are_transformed_from_the_native_copy() {
    let profile = crate::data::Settings::default().starter();
    let original = "exit code.\r\nPlatform and development\r\n\r\nAudioFlip.slnx.\r\n\r\nInstall";
    let result = prepare(original.into(), &profile, true).unwrap();
    assert_eq!(result.status, Outcome::Changed);
    assert_eq!(
        value(result.text.as_ref().unwrap()),
        "exit code. Platform and development AudioFlip.slnx. Install"
    );
}

#[test]
fn unchanged_native_copy_retains_the_apps_other_clipboard_formats() {
    let r = request(1, " ");
    let same = prepare("plain".into(), &r.profile, true).unwrap();
    assert_eq!(same.status, Outcome::Unchanged);
    assert!(same.text.is_none());
    let changed = prepare("first\r\nsecond".into(), &r.profile, true).unwrap();
    assert_eq!(changed.status, Outcome::Changed);
    assert_eq!(value(changed.text.as_ref().unwrap()), "first second");
}

#[test]
fn empty_or_invalid_input_never_yields_a_publishable_buffer() {
    let mut p = Profile::new("Test");
    assert_eq!(
        prepare(String::new(), &p, false).err(),
        Some(Outcome::Empty)
    );
    assert_eq!(
        prepare("a\0b".into(), &p, false).err(),
        Some(Outcome::WriteFailed)
    );
    p.regex_chain.items.push(Rule {
        pattern: "[".into(),
        replacement: String::new(),
    });
    assert_eq!(
        prepare("text".into(), &p, false).err(),
        Some(Outcome::Failed)
    );
}

#[test]
fn shortcut_notifications_describe_the_result_in_both_languages() {
    let mut profile = Profile::new("A & B");
    profile.hotkey = crate::keys::Key {
        modifiers: 2,
        key: 112,
    };
    for (ko, outcome, title, detail) in [
        (
            true,
            Outcome::Changed,
            "텍스트 수정됨",
            "단축키 'A & B' (Alt + F1)가 활성화되었습니다.",
        ),
        (
            false,
            Outcome::Changed,
            "Text Modified",
            "Hotkey 'A & B' (Alt + F1) has been activated.",
        ),
        (
            true,
            Outcome::Unchanged,
            "텍스트 변경되지 않음",
            "변환 결과가 원문과 같아 그대로 복사했습니다.",
        ),
        (
            false,
            Outcome::Unchanged,
            "Text Not Modified",
            "The result matches the original text. The original was copied to the clipboard.",
        ),
        (
            true,
            Outcome::Failed,
            "텍스트 변환 실패",
            "규칙이 올바르지 않거나 처리 시간이 초과되었습니다. 복사한 원문은 그대로 유지됩니다.",
        ),
        (
            false,
            Outcome::Failed,
            "Text transformation failed",
            "A rule is invalid or took too long. Your copied text has been kept unchanged.",
        ),
    ] {
        assert_eq!(outcome.title(ko), title);
        assert_eq!(outcome.detail(&profile, ko), detail);
    }
    for name in ["", "  \t"] {
        profile.regex_name = name.into();
        assert_eq!(
            Outcome::Changed.detail(&profile, true),
            "단축키 'Alt + F1'가 활성화되었습니다."
        );
        assert_eq!(
            Outcome::Changed.detail(&profile, false),
            "Hotkey 'Alt + F1' has been activated."
        );
    }
}

#[test]
fn every_hotkey_outcome_has_a_korean_and_an_english_toast() {
    use Outcome::*;
    for event in [
        Changed,
        Unchanged,
        Failed,
        Empty,
        Unavailable,
        Protected,
        TooLarge,
        Busy,
        Cancelled,
        TimedOut,
        WriteFailed,
    ] {
        assert!(
            event
                .title(true)
                .chars()
                .any(|s| ('가'..='힣').contains(&s))
        );
        assert!(event.title(false).is_ascii());
        assert!(!event.title(false).is_empty());
    }
}
