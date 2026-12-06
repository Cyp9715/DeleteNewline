//! Private, inherited pipes. Neither editing nor previewing uses the TCP server.
use crate::{
    agent::{guid, number, string},
    data::{self, Profile, Settings},
    desktop::{Bus, Event},
    engine,
    keys::Key,
    latest::Latest,
    os,
};
use anyhow::{Context, Result, bail, ensure};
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
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

type Preview = (u64, Arc<Profile>);
pub struct Editor {
    out: Sender<Value>,
    previews: Latest<Preview>,
}
impl Editor {
    pub fn open(bus: Bus, epoch: u64) -> Result<Self> {
        let dir = os::exe_dir()?;
        let mut child = Command::new(dir.join("delete-newline-editor.exe"))
            .current_dir(dir)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("Could not open the GPUI editor")?;
        let input = child.stdout.take().unwrap();
        let mut output = std::io::BufWriter::new(child.stdin.take().unwrap());
        let (out, rx) = mpsc::channel::<Value>();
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
            out,
            previews: Latest::new(),
        })
    }
    pub fn send(&self, v: Value) {
        let _ = self.out.send(v);
    }
    pub fn preview(&self, seq: u64, profile: Arc<Profile>) -> Result<()> {
        let out = self.out.clone();
        self.previews
            .submit((seq, profile), move |(seq, profile)| {
                let id = profile.id;
                let response = match engine::transform(profile.sample(), profile.rules()) {
                    Ok(text) => json!({"kind":"preview","id":id,"seq":seq,"output":text}),
                    Err(e) => json!({"kind":"preview","id":id,"seq":seq,"error":format!("{e:#}")}),
                };
                let _ = out.send(response);
            })?;
        Ok(())
    }
}
pub fn state(s: &Settings, focus: Option<u64>, failed: impl Fn(Key) -> bool) -> Value {
    let mut seen = HashSet::new();
    let profiles=s.profiles.iter().map(|p|json!({
        "id":p.id,"group":p.group_id,"name":p.hotkey_name,"note":p.hotkey_comment,
        "input":data::normalize(&p.input_text,1),"shortcut":p.hotkey.display(),
        "failed":failed(p.hotkey)||p.hotkey.assigned()&&!seen.insert(p.hotkey),
        "rules":p.rules().iter().map(|r|json!({"pattern":r.pattern,"replacement":r.replacement})).collect::<Vec<_>>()
    })).collect::<Vec<_>>();
    json!({"kind":"state","focus":focus,"profiles":profiles,
        "groups":s.groups.iter().map(|g|json!({"id":g.id,"name":g.name})).collect::<Vec<_>>(),
        "settings":{"ko":s.ko(),"theme":s.theme,"top":s.top_most,"tray":s.start_on_tray,
            "startup":s.startup,"notify":s.notification,"mcp":s.mcp,"port":s.port}})
}
fn indices(s: &Settings, a: &Value) -> Result<Vec<usize>> {
    let ids: Vec<u64> = serde_json::from_value(a["ids"].clone())?;
    ensure!(
        !ids.is_empty() && ids.iter().collect::<HashSet<_>>().len() == ids.len(),
        "Invalid selection."
    );
    let lookup = s
        .profiles
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id, i))
        .collect::<std::collections::HashMap<_, _>>();
    ids.iter()
        .map(|id| {
            lookup
                .get(id)
                .copied()
                .context("The selected profiles have changed.")
        })
        .collect()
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
            s.upsert_group(Some(guid(&a["group"])?), string(a, "name")?)?;
        }
        "ungroup" => s.dissolve(guid(&a["group"])?)?,
        "combine" => {
            s.combine(&indices(s, a)?)?;
        }
        "assign" => s.assign(group()?, &indices(s, a)?)?,
        "reorder" => {
            let order = indices(s, a)?;
            ensure!(order.len() == s.profiles.len(), "The profile list changed.");
            s.profiles = order.into_iter().map(|i| s.profiles[i].clone()).collect();
        }
        "delete" => {
            let mut remove = indices(s, a)?;
            remove.sort_unstable();
            for i in remove.into_iter().rev() {
                s.profiles.remove(i);
            }
        }
        "new" => {
            let mut p = Profile::new(s.l("New Hotkey", "새 단축키"));
            p.group_id = group()?;
            p.regex_chain.items.push(engine::Rule::default());
            edit.focus = Some(p.id);
            s.put(None, p)?;
        }
        "shortcut" | "edit" => {
            let i = s.index(number(a, "id")?)?;
            let mut p = (*s.profiles[i]).clone();
            if op == "shortcut" {
                p.hotkey = Key {
                    key: number(a, "key")?.try_into()?,
                    modifiers: number(a, "modifiers")?.try_into()?,
                };
            } else {
                p.hotkey_name = string(a, "name")?.into();
                p.hotkey_comment = string(a, "note")?.into();
                p.set_sample(string(a, "input")?);
                p.regex_chain.items = serde_json::from_value(a["rules"].clone())?;
            }
            edit.strict = s.put(Some(i), p)?;
        }
        "setting" => {
            s.setting(string(a, "key")?, &a["value"])?;
        }
        "import" => *s = s.import(std::path::Path::new(string(a, "path")?))?,
        _ => bail!("Unknown editor command."),
    }
    Ok(edit)
}
#[cfg(test)]
mod tests {
    use super::*;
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
