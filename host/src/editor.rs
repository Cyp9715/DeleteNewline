//! Private, inherited pipes. Neither editing nor previewing uses the TCP server.
use crate::{
    agent::{guid, number, string},
    data::{Profile, Settings},
    desktop::{Bus, Event},
    engine,
    grid::Card,
    keys::Key,
    latest::Latest,
    messages::{self, Text},
    os,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    io::{BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    sync::{
        Arc,
        mpsc::{self, Sender},
    },
    thread,
};
use uuid::Uuid;
use windows_sys::Win32::{
    System::Threading::CREATE_NO_WINDOW, UI::WindowsAndMessaging::AllowSetForegroundWindow,
};

type Preview = (u64, Arc<Profile>, bool);
pub struct Editor {
    pid: u32,
    out: Sender<Outgoing>,
    previews: Latest<Preview>,
}
impl Editor {
    pub fn open(bus: Bus, epoch: u64, placement: &std::path::Path, theme: &str) -> Result<Self> {
        let dir = os::exe_dir()?;
        let mut child = Command::new(dir.join("delete-newline-editor.exe"))
            .current_dir(dir)
            .env("DELETE_NEWLINE_WINDOW_FILE", placement)
            .env("DELETE_NEWLINE_THEME", theme)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("Could not open the GPUI editor")?;
        let pid = child.id();
        let input = child.stdout.take().unwrap();
        let mut output = std::io::BufWriter::new(child.stdin.take().unwrap());
        let (out, rx) = mpsc::channel::<Outgoing>();
        thread::Builder::new()
            .name("editor writer".into())
            .spawn(move || {
                for v in rx {
                    if serde_json::to_writer(&mut output, &v).is_err()
                        || writeln!(output).and_then(|_| output.flush()).is_err()
                    {
                        break;
                    }
                }
            })?;
        thread::Builder::new()
            .name("editor reader".into())
            .spawn(move || {
                for line in BufReader::new(input).lines().map_while(Result::ok) {
                    let request = serde_json::from_str(&line).unwrap_or(Value::Null);
                    if bus.post(Event::Editor(epoch, request)).is_err() {
                        break;
                    }
                }
                let ok = child.wait().is_ok_and(|status| status.success());
                let _ = bus.post(Event::Closed(epoch, ok));
            })?;
        Ok(Self {
            pid,
            out,
            previews: Latest::new(),
        })
    }
    pub fn send(&self, v: Value) {
        let _ = self.out.send(Outgoing::Event(v));
    }
    pub fn send_state(&self, s: &Settings, focus: Option<u64>, failed: impl Fn(Key) -> bool) {
        let _ = self.out.send(state_message(s, focus, failed));
    }
    pub fn activate(&self) {
        // Transfer permission only to our editor on a user-initiated open.
        unsafe {
            AllowSetForegroundWindow(self.pid);
        }
        self.send(json!({"kind":"activate"}));
    }
    pub fn preview(&self, seq: u64, profile: Arc<Profile>, ko: bool) -> Result<()> {
        let out = self.out.clone();
        self.previews
            .submit((seq, profile, ko), move |(seq, profile, ko)| {
                let id = profile.id;
                let response = match engine::transform(profile.sample(), profile.rules()) {
                    Ok(text) => json!({"kind":"preview","id":id,"seq":seq,"output":text}),
                    Err(e) => json!({"kind":"preview","id":id,"seq":seq,"error":messages::display(&e,ko,messages::PREVIEW)}),
                };
                let _ = out.send(Outgoing::Event(response));
            })?;
        Ok(())
    }
}

// The pipe writer can lag behind a burst of MCP edits. Keep immutable profile
// references in the queue instead of copying each saved sample for each edit.
#[derive(Serialize)]
#[serde(untagged)]
enum Outgoing {
    Event(Value),
    State {
        kind: &'static str,
        focus: Option<u64>,
        profiles: Vec<ProfileRow>,
        groups: Vec<Value>,
        settings: Value,
    },
}

struct ProfileRow {
    profile: Arc<Profile>,
    failed: bool,
}

impl Serialize for ProfileRow {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        #[derive(Serialize)]
        struct Rule<'a> {
            pattern: &'a str,
            replacement: &'a str,
        }

        let p = &self.profile;
        let mut row = serializer.serialize_struct("Profile", 8)?;
        row.serialize_field("id", &p.id)?;
        row.serialize_field("group", &p.group_id)?;
        row.serialize_field("name", &p.regex_name)?;
        row.serialize_field("note", &p.description)?;
        row.serialize_field("input", &p.editor_input())?;
        row.serialize_field("shortcut", &p.hotkey.display())?;
        row.serialize_field("failed", &self.failed)?;
        let rules = p
            .rules()
            .iter()
            .map(|r| Rule {
                pattern: &r.pattern,
                replacement: &r.replacement,
            })
            .collect::<Vec<_>>();
        row.serialize_field("rules", &rules)?;
        row.end()
    }
}

#[cfg(test)]
pub fn state(s: &Settings, focus: Option<u64>, failed: impl Fn(Key) -> bool) -> Value {
    serde_json::to_value(state_message(s, focus, failed)).unwrap()
}

fn state_message(s: &Settings, focus: Option<u64>, failed: impl Fn(Key) -> bool) -> Outgoing {
    let mut seen = HashSet::new();
    let slots: std::collections::HashMap<_, _> = if s.groups.is_empty() {
        Default::default()
    } else {
        s.grid()
            .into_iter()
            .enumerate()
            .filter_map(|(i, card)| match card {
                Card::Group(id) => Some((id, i)),
                Card::Profile(_) => None,
            })
            .collect()
    };
    let profiles = s
        .profiles
        .iter()
        .map(|p| ProfileRow {
            profile: Arc::clone(p),
            failed: failed(p.hotkey) || p.hotkey.assigned() && !seen.insert(p.hotkey),
        })
        .collect();
    let groups = s
        .groups
        .iter()
        .map(|g| {
            json!({
                "id":g.id,"name":g.name,"description":g.description,"slot":slots[&g.id]
            })
        })
        .collect();
    Outgoing::State {
        kind: "state",
        focus,
        profiles,
        groups,
        settings: json!({"ko":s.ko(),"theme":s.theme,"top":s.top_most,"tray":s.start_on_tray,
            "startup":s.startup,"notify":s.notification,"mcp":s.mcp_enabled(),"port":s.port}),
    }
}

fn indices(s: &Settings, a: &Value) -> Result<Vec<usize>> {
    let ids: Vec<u64> = serde_json::from_value(a["ids"].clone())?;
    ensure!(
        !ids.is_empty() && ids.iter().collect::<HashSet<_>>().len() == ids.len(),
        messages::SELECTION
    );
    let lookup = s
        .profiles
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id, i))
        .collect::<std::collections::HashMap<_, _>>();
    ids.iter()
        .map(|id| lookup.get(id).copied().context(messages::SELECTION))
        .collect()
}
#[derive(Deserialize)]
struct DeleteSelection {
    ids: Vec<u64>,
    #[serde(default)]
    groups: Vec<Uuid>,
}

// The editor confirms a snapshot of all affected profiles. Never expand
// a group here: MCP may have added a member while the prompt was open.
fn delete_selection(s: &mut Settings, a: &Value) -> Result<()> {
    let request = DeleteSelection::deserialize(a)?;
    let ids: HashSet<_> = request.ids.iter().copied().collect();
    let groups: HashSet<_> = request.groups.iter().copied().collect();
    ensure!(
        (!ids.is_empty() || !groups.is_empty())
            && ids.len() == request.ids.len()
            && groups.len() == request.groups.len(),
        messages::SELECTION
    );
    let changed = Text(
        "The selection changed. Nothing was deleted. Select the items again.",
        "선택한 항목이 변경되어 삭제하지 않았습니다. 다시 선택하세요.",
    );
    ensure!(
        s.groups.iter().filter(|g| groups.contains(&g.id)).count() == groups.len(),
        changed
    );
    let mut found = 0;
    for p in &s.profiles {
        let selected = ids.contains(&p.id);
        found += usize::from(selected);
        if !groups.is_empty()
            && let Some(group) = p.group_id
        {
            ensure!(groups.contains(&group) == selected, changed);
        }
    }
    ensure!(found == ids.len(), changed);
    let mut cards = s.grid();
    cards.retain(|card| match card {
        Card::Profile(id) => !ids.contains(id),
        Card::Group(id) => !groups.contains(id),
    });
    let emptied = s
        .profiles
        .iter()
        .filter(|p| ids.contains(&p.id))
        .filter_map(|p| p.group_id)
        .filter(|id| !groups.contains(id))
        .collect();
    s.profiles.retain(|p| !ids.contains(&p.id));
    s.groups.retain(|g| !groups.contains(&g.id));
    s.place_groups(&cards);
    s.remove_emptied_groups(emptied);
    Ok(())
}

#[derive(Default)]
pub struct Edit {
    pub focus: Option<u64>,
    pub strict: Option<Key>,
}
pub fn change(s: &mut Settings, op: &str, a: &Value) -> Result<Edit> {
    let mut edit = Edit::default();
    let group = || {
        a.get("group")
            .filter(|v| !v.is_null())
            .map(guid)
            .transpose()
    };
    match op {
        "group" => {
            let description = a
                .get("description")
                .map(|_| string(a, "description"))
                .transpose()?;
            s.upsert_group(Some(guid(&a["group"])?), string(a, "name")?, description)?;
        }
        "ungroup" => s.dissolve(guid(&a["group"])?)?,
        "combine" => {
            s.combine(&indices(s, a)?)?;
        }
        "assign" => s.assign(group()?, &indices(s, a)?)?,
        "arrange" => s.arrange(crate::grid::Move::deserialize(a)?)?,
        "reorder" => {
            let order = indices(s, a)?;
            ensure!(order.len() == s.profiles.len(), messages::SELECTION);
            s.profiles = order.into_iter().map(|i| s.profiles[i].clone()).collect();
        }
        "delete" => delete_selection(s, a)?,
        "new" => {
            let mut p = Profile::new(s.l("New regex", "새 정규식"));
            p.group_id = group()?;
            p.regex_chain.items.push(engine::Rule::default());
            edit.focus = Some(p.id);
            s.put(None, p)?;
        }
        "shortcut" | "edit" | "metadata" => {
            let i = s.index(number(a, "id")?)?;
            let mut p = (*s.profiles[i]).clone();
            if op == "metadata" {
                p.regex_name = string(a, "name")?.trim().into();
                ensure!(
                    !p.regex_name.is_empty(),
                    Text("Enter a name.", "이름을 입력하세요.")
                );
                p.description = string(a, "note")?.into();
                p.group_id = group()?;
            }
            if op == "shortcut" || (op == "metadata" && !a["key"].is_null()) {
                p.hotkey = Key {
                    key: number(a, "key")?.try_into()?,
                    modifiers: number(a, "modifiers")?.try_into()?,
                };
            } else if op == "edit" {
                p.regex_name = string(a, "name")?.into();
                p.description = string(a, "note")?.into();
                p.set_sample(string(a, "input")?);
                p.regex_chain.items = serde_json::from_value(a["rules"].clone())?;
            }
            edit.strict = s.put(Some(i), p)?;
        }
        "setting" => {
            s.setting(string(a, "key")?, &a["value"])?;
        }
        "import" => *s = s.import(std::path::Path::new(string(a, "path")?))?,
        _ => bail!(messages::REQUEST),
    }
    Ok(edit)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn queued_state_shares_an_immutable_profile_until_serialized() {
        let mut s = Settings::default();
        let mut p = Profile::new("원본");
        p.input_text = "가\n📚".repeat(2048);
        p.regex_chain.items.push(engine::Rule {
            pattern: r"\s+".into(),
            replacement: " ".into(),
        });
        assert!(matches!(p.editor_input(), std::borrow::Cow::Borrowed(_)));
        s.profiles.push(Arc::new(p));
        let queued = state_message(&s, None, |_| false);
        assert_eq!(Arc::strong_count(&s.profiles[0]), 2);
        let edited = Arc::make_mut(&mut s.profiles[0]);
        edited.regex_name = "수정".into();
        edited.input_text = "A\r\nB\rC".into();
        let sent = serde_json::to_value(queued).unwrap();
        let original = &sent["profiles"][0];
        assert_eq!(original["name"], "원본");
        assert_eq!(original["input"], "가\n📚".repeat(2048));
        assert_eq!(
            original["rules"],
            json!([{"pattern":r"\s+","replacement":" "}])
        );
        assert_eq!(
            state(&s, None, |_| false)["profiles"][0]["input"],
            "A\nB\nC"
        );
    }

    #[test]
    fn metadata_round_trips_and_legacy_renames_preserve_group_descriptions() {
        let id = Uuid::new_v4();
        let mut s: Settings = serde_json::from_value(json!({
            "RegexGroups":[{"Id":id, "Name":"Docs","GridIndex":0}],
            "RegexCollection":[{"HotkeyName":"PDF","HotkeyComment":"예전 설명","GroupId":id}]
        }))
        .unwrap();
        assert_eq!(s.groups[0].description, "");
        assert_eq!(s.profiles[0].regex_name, "PDF");
        assert_eq!(s.profiles[0].description, "예전 설명");
        change(
            &mut s,
            "group",
            &json!({"group":id,"name":"문서","description":"문장 정리"}),
        )
        .unwrap();
        change(&mut s, "group", &json!({"group":id,"name":"문서 2"})).unwrap();
        let saved = serde_json::to_value(&s).unwrap();
        assert_eq!(saved["RegexCollection"][0]["HotkeyName"], "PDF");
        assert_eq!(saved["RegexCollection"][0]["HotkeyComment"], "예전 설명");
        assert_eq!(saved["RegexGroups"][0]["Description"], "문장 정리");
        let mut s: Settings = serde_json::from_value(saved).unwrap();
        let msg = state(&s, None, |_| false);
        assert_eq!(msg["groups"][0]["description"], "문장 정리");
        assert_eq!(msg["groups"][0]["slot"], 0);
        assert_eq!(msg["profiles"][0]["group"], id.to_string());
        change(
            &mut s,
            "group",
            &json!({"group":id,"name":"문서 2","description":""}),
        )
        .unwrap();
        assert_eq!(s.groups[0].description, "");
    }

    #[test]
    fn multiline_descriptions_survive_metadata_save_reload_and_display() {
        let mut s = Settings::default();
        let group = s.upsert_group(None, "Docs", None).unwrap();
        let id = change(&mut s, "new", &json!({})).unwrap().focus.unwrap();
        let note = "문장 정리\n\n3번째 줄\n다음 줄";
        let description = "첫째\n둘째\n셋째";
        change(
            &mut s,
            "group",
            &json!({"group":group,"name":"Docs","description":description}),
        )
        .unwrap();
        change(
            &mut s,
            "metadata",
            &json!({"id":id,"name":"PDF","note":note,"group":group}),
        )
        .unwrap();
        let stored = serde_json::to_vec(&s).unwrap();
        let restored: Settings = serde_json::from_slice(&stored).unwrap();
        let msg = state(&restored, None, |_| false);
        assert_eq!(msg["profiles"][0]["note"], note);
        assert_eq!(msg["groups"][0]["description"], description);
    }

    #[test]
    fn duplicate_shortcut_names_its_owner_without_mutating_another_profile() {
        let mut s = Settings {
            language: "ko-KR".into(),
            ..Default::default()
        };
        let mut p = s.starter();
        p.regex_name = "기존 규칙".into();
        s.put(None, p).unwrap();
        let id = change(&mut s, "new", &json!({})).unwrap().focus.unwrap();
        let before = state(&s, None, |_| false);
        let error = change(
            &mut s,
            "shortcut",
            &json!({"id":id,"key":112,"modifiers":2}),
        )
        .err()
        .unwrap()
        .to_string();
        assert!(
            error.contains("기존 규칙") && error.contains("Alt + F1"),
            "{error}"
        );
        assert_eq!(state(&s, None, |_| false), before);
    }
    #[test]
    fn edit_preview_and_clipboard_share_the_rules() {
        let mut s = Settings::default();
        let id = change(&mut s, "new", &json!({})).unwrap().focus.unwrap();
        change(&mut s,"edit",&json!({"id":id,"name":"PDF","note":"문서","input":"a\nb","rules":[{"pattern":"[\\r\\n]+","replacement":" "}]})).unwrap();
        let p = &s.profiles[0];
        assert_eq!(p.sample(), "a\r\nb");
        assert_eq!(engine::transform(p.sample(), p.rules()).unwrap(), "a b");
        let message = state(&s, Some(id), |_| false);
        assert_eq!(message["profiles"][0]["input"], "a\nb");
        assert!(message["settings"].get("skill").is_none());
        let v = crate::agent::read(
            &s,
            "apply_regex_profile",
            &json!({"profileName":"PDF","input":"a\nb"}),
        )
        .unwrap();
        assert_eq!(v["output"], "a b");
    }
    #[test]
    fn moving_selected_members_out_keeps_rules_hotkeys_and_other_members() {
        let mut s = Settings::default();
        let g = s.upsert_group(None, "Docs", None).unwrap();
        let mut starter = s.starter();
        starter.group_id = Some(g);
        let first = starter.id;
        s.put(None, starter).unwrap();
        let middle = change(&mut s, "new", &json!({"group":g}))
            .unwrap()
            .focus
            .unwrap();
        let last = change(&mut s, "new", &json!({"group":g}))
            .unwrap()
            .focus
            .unwrap();
        let mut expected = serde_json::to_value(&s).unwrap();
        for index in [0, 2] {
            expected["RegexCollection"][index]
                .as_object_mut()
                .unwrap()
                .remove("GroupId");
        }
        change(&mut s, "assign", &json!({"ids":[first,last],"group":null})).unwrap();
        assert_eq!(serde_json::to_value(&s).unwrap(), expected);
        assert_eq!(s.profiles[1].id, middle);
        assert_eq!(s.profiles[1].group_id, Some(g));
        assert!(s.profiles[0].group_id.is_none() && s.profiles[2].group_id.is_none());
        assert!(s.profiles[0].hotkey.assigned());
        assert_eq!(
            engine::transform("a\nb".into(), s.profiles[0].rules()).unwrap(),
            "a b"
        );
        s.validate().unwrap();
    }

    #[test]
    fn deleting_groups_and_profiles_preserves_the_other_groups_and_order() {
        let mut s = Settings::default();
        let a = s.upsert_group(None, "A", None).unwrap();
        let b = s.upsert_group(None, "B", None).unwrap();
        let keep = s.upsert_group(None, "Keep", None).unwrap();
        let ids = [None, Some(a), Some(keep), Some(b), None, Some(a)].map(|g| {
            change(&mut s, "new", &json!({"group":g}))
                .unwrap()
                .focus
                .unwrap()
        });
        let request = json!({"groups":[a,b], "ids":[ids[1],ids[3],ids[4],ids[5]]});
        change(&mut s, "delete", &request).unwrap();
        assert_eq!(s.groups.len(), 1);
        assert_eq!(s.groups[0].id, keep);
        assert_eq!(
            s.profiles.iter().map(|p| p.id).collect::<Vec<_>>(),
            [ids[0], ids[2]]
        );
        assert_eq!(s.profiles[1].group_id, Some(keep));
        s.validate().unwrap();
        change(&mut s, "delete", &json!({"ids":[ids[2]]})).unwrap();
        assert!(s.groups.is_empty());
        let empty = s.upsert_group(None, "New", None).unwrap();
        change(&mut s, "delete", &json!({"groups":[empty],"ids":[]})).unwrap();
        assert!(s.groups.is_empty());
        assert_eq!(s.profiles[0].id, ids[0]);
    }

    #[test]
    fn shortcut_and_group_can_be_edited_independently() {
        let mut s = Settings::default();
        let g = s.upsert_group(None, "Docs", None).unwrap();
        let profile = s.starter();
        let id = profile.id;
        s.put(None, profile).unwrap();
        let original = state(&s, None, |_| false);
        let edit = change(
            &mut s,
            "shortcut",
            &json!({"id":id,"key":113,"modifiers":2}),
        )
        .unwrap();
        assert_eq!(edit.strict.unwrap().display(), "Alt + F2");
        assert_eq!(s.profiles[0].group_id, None);
        change(
            &mut s,
            "metadata",
            &json!({"id":id,"name":"PDF","note":"Text","group":g}),
        )
        .unwrap();
        let p = &s.profiles[0];
        assert_eq!(p.hotkey.display(), "Alt + F2");
        assert_eq!(p.group_id, Some(g));
        assert_eq!(state(&s, None, |_| true)["profiles"][0]["failed"], true);
        change(&mut s, "shortcut", &json!({"id":id,"key":0,"modifiers":0})).unwrap();
        let changed = state(&s, None, |_| false);
        let p = &changed["profiles"][0];
        assert_eq!(p["shortcut"], "");
        assert_eq!(p["group"], g.to_string());
        assert_eq!(p["name"], "PDF");
        assert_eq!(p["note"], "Text");
        for key in ["input", "rules"] {
            assert_eq!(p[key], original["profiles"][0][key]);
        }
    }

    #[test]
    fn metadata_is_atomic_and_keeps_rules_when_a_profile_changes_groups() {
        let mut s = Settings::default();
        let old = s.upsert_group(None, "Old", None).unwrap();
        let next = s.upsert_group(None, "Next", None).unwrap();
        let empty = s.upsert_group(None, "Reserved", None).unwrap();
        s.put(None, s.starter()).unwrap();
        let id = change(&mut s, "new", &json!({"group":old}))
            .unwrap()
            .focus
            .unwrap();
        change(&mut s,"edit",&json!({"id":id,"name":"A","note":"Old","rules":[{"pattern":"a","replacement":"b"}],"input":"a"})).unwrap();
        let before = state(&s, None, |_| false);
        let mut request =
            json!({"id":id,"name":"B","note":"Description","group":next,"key":112,"modifiers":2});
        assert!(change(&mut s, "metadata", &request).is_err());
        assert_eq!(state(&s, None, |_| false), before);
        request["key"] = json!(113);
        let edit = change(&mut s, "metadata", &request).unwrap();
        assert_eq!(edit.strict.unwrap().display(), "Alt + F2");
        let p = &s.profiles[1];
        assert_eq!((p.id, p.group_id), (id, Some(next)));
        assert_eq!(p.regex_name, "B");
        assert_eq!(p.description, "Description");
        assert_eq!(engine::transform(p.sample(), p.rules()).unwrap(), "b");
        assert!(s.group(old).is_err());
        assert!(s.group(empty).is_ok());
        request["group"] = Value::Null;
        request["key"] = json!(0);
        request["modifiers"] = json!(0);
        change(&mut s, "metadata", &request).unwrap();
        assert!(!s.profiles[1].hotkey.assigned());
        assert!(s.profiles[1].group_id.is_none());
        assert_eq!(s.groups.len(), 1);
        assert_eq!(s.groups[0].id, empty);
        s.validate().unwrap();
    }

    #[test]
    fn moving_out_the_last_members_removes_only_their_groups() {
        let mut s = Settings::default();
        let a = s.upsert_group(None, "A", None).unwrap();
        let b = s.upsert_group(None, "B", None).unwrap();
        let reserved = s.upsert_group(None, "Reserved", None).unwrap();
        let ids = [a, b, a].map(|g| {
            change(&mut s, "new", &json!({"group":g}))
                .unwrap()
                .focus
                .unwrap()
        });
        change(
            &mut s,
            "assign",
            &json!({"ids":[ids[1],ids[0]],"group":null}),
        )
        .unwrap();
        assert!(s.group(b).is_err());
        assert!(s.group(a).is_ok());
        crate::agent::change(
            &mut s,
            "assign_regex_group",
            &json!({"profileIndices":[2],"groupId":null}),
        )
        .unwrap();
        assert_eq!(s.groups.len(), 1);
        assert_eq!(s.groups[0].id, reserved);
        assert_eq!(s.grid().len(), 4);
        assert!(s.profiles.iter().all(|p| p.group_id.is_none()));
        s.validate().unwrap();
    }

    #[test]
    fn stale_or_incomplete_deletions_do_not_partially_apply() {
        let mut s = Settings::default();
        let g = s.upsert_group(None, "Docs", None).unwrap();
        let first = change(&mut s, "new", &json!({"group":g}))
            .unwrap()
            .focus
            .unwrap();
        let separate = change(&mut s, "new", &json!({})).unwrap().focus.unwrap();
        let snapshot = json!({"groups":[g],"ids":[separate,first]});
        let added = change(&mut s, "new", &json!({"group":g}))
            .unwrap()
            .focus
            .unwrap();
        let before = state(&s, None, |_| false);
        for request in [
            snapshot,
            json!({"groups":[g],"ids":[]}),
            json!({"groups":[g,g],"ids":[first,added]}),
            json!({"groups":[Uuid::new_v4()],"ids":[separate]}),
            json!({"groups":[g],"ids":[first,added,u64::MAX]}),
            json!({"ids":[separate,separate]}),
            json!({"ids":[]}),
        ] {
            assert!(change(&mut s, "delete", &request).is_err());
            assert_eq!(state(&s, None, |_| false), before);
        }
    }

    #[test]
    fn drop_reorder_and_stale_edits() {
        let mut s = Settings::default();
        let a = change(&mut s, "new", &json!({})).unwrap().focus.unwrap();
        let b = change(&mut s, "new", &json!({})).unwrap().focus.unwrap();
        assert!(change(&mut s, "reorder", &json!({"ids":[a,a]})).is_err());
        change(&mut s, "reorder", &json!({"ids":[b,a]})).unwrap();
        assert_eq!(s.profiles[0].id, b);
        change(&mut s, "combine", &json!({"ids":[a,b]})).unwrap();
        assert!(change(&mut s, "delete", &json!({"ids":[a,b]})).is_err());
        let g = s.groups[0].id;
        change(&mut s, "group", &json!({"group":g,"name":"PDF"})).unwrap();
        assert_eq!(s.name(s.profiles[0].group_id), Some("PDF"));
        change(&mut s, "ungroup", &json!({"group":g})).unwrap();
        assert_eq!(s.profiles.len(), 2);
        assert!(s.profiles.iter().all(|p| p.group_id.is_none()));
    }
}
