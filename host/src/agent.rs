//! Agent operations are pure snapshot reads or mutations of a private
//! candidate catalog. Only the Windows host can commit a candidate.
use crate::{
    data::{Profile, Settings, detect, same},
    engine::{self, Rule},
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{self, Read, Write},
    path::Path,
};
use uuid::Uuid;

pub fn string<'a>(args: &'a Value, k: &str) -> Result<&'a str> {
    args[k]
        .as_str()
        .with_context(|| format!("{k} must be a string."))
}
pub fn number(args: &Value, key: &str) -> Result<u64> {
    args[key]
        .as_u64()
        .with_context(|| format!("Expected a nonnegative integer for {key}."))
}
pub fn guid(v: &Value) -> Result<Uuid> {
    Ok(v.as_str().context("Expected a group UUID.")?.parse()?)
}
fn group(s: &Settings, v: &Value) -> Result<Option<Uuid>> {
    if v.is_null() {
        return Ok(None);
    }
    let id = guid(v)?;
    s.group(id)?;
    Ok(Some(id))
}
fn list(s: &Settings) -> Value {
    let profiles = s
        .profiles
        .iter()
        .enumerate()
        .map(|(i, p)| {
            json!({"profileIndex":i,"profileName":p.regex_name,"groupId":p.group_id,
        "groupName":s.name(p.group_id),"comment":p.description,"ruleCount":p.rules().len()})
        })
        .collect::<Vec<_>>();
    json!({"profiles":profiles,"groups":s.groups.iter().map(|g|json!({"groupId":g.id,"name":g.name,"description":g.description})).collect::<Vec<_>>()})
}
fn group_list(s: &Settings, include: impl Fn(Uuid) -> bool) -> Vec<Value> {
    let mut members = HashMap::<Uuid, Vec<usize>>::new();
    for (i, p) in s.profiles.iter().enumerate() {
        if let Some(g) = p.group_id
            && include(g)
        {
            members.entry(g).or_default().push(i);
        }
    }
    s.groups
        .iter()
        .filter(|g| include(g.id))
        .map(|g| {
            json!({"groupId":g.id,"name":g.name,"description":g.description,
               "profileIndices":members.remove(&g.id).unwrap_or_default()})
        })
        .collect()
}
fn resolve(s: &Settings, a: &Value) -> Result<usize> {
    ensure!(
        a.get("profileName").is_some() ^ a.get("profileIndex").is_some(),
        "Supply either profileName or profileIndex."
    );
    let filter = if a.get("groupName").is_some() {
        ensure!(
            a.get("groupId").is_none(),
            "Specify a group name or ID only once."
        );
        let name = string(a, "groupName")?;
        Some(Some(
            s.groups
                .iter()
                .find(|g| same(&g.name, name))
                .context("Unknown groupName. Check get_regex_profiles for the exact group name.")?
                .id,
        ))
    } else {
        a.get("groupId").map(|v| group(s, v)).transpose()?
    };
    let matches = |p: &Profile| filter.is_none_or(|id| p.group_id == id);
    if a.get("profileIndex").is_some() {
        let i = number(a, "profileIndex")? as usize;
        ensure!(
            s.profiles.get(i).is_some_and(|p| matches(p)),
            "No such profile in this group."
        );
        return Ok(i);
    }
    let name = string(a, "profileName")?;
    let mut hits = s
        .profiles
        .iter()
        .enumerate()
        .filter(|(_, p)| matches(p) && same(&p.regex_name, name));
    let index = hits
        .next()
        .context("Profile not found. Check get_regex_profiles for the exact name and group.")?
        .0;
    ensure!(
        hits.next().is_none(),
        "Ambiguous profile name. Use get_regex_profiles to check groupName or choose a profileIndex with expectedRevision."
    );
    Ok(index)
}
fn apply(s: &Settings, a: &Value) -> Result<Value> {
    ensure!(
        a.get("chain").is_none(),
        "Use test_regex_chain for inline rules."
    );
    let input = string(a, "input")?;
    let i = resolve(s, a)?;
    let p = &s.profiles[i];
    let output = engine::transform(input.to_owned(), p.rules())?;
    let mut result = json!({"profileIndex":i,"profileName":p.regex_name,"groupId":p.group_id,"groupName":s.name(p.group_id),"changed":input!=output});
    result["output"] = Value::String(output);
    Ok(result)
}
fn rules(v: &Value) -> Result<Vec<Rule>> {
    v.as_array()
        .context("chain must be an array.")?
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let item = r
                .as_object()
                .with_context(|| format!("Rule {} must be an object.", i + 1))?;
            if let Some(key) = item
                .keys()
                .find(|k| !matches!(k.as_str(), "regex" | "replace"))
            {
                bail!(
                    "Rule {} has unknown field '{key}'. Use regex and replace.",
                    i + 1
                );
            }
            Ok(Rule {
                pattern: string(r, "regex")?.to_owned(),
                replacement: r
                    .get("replace")
                    .map(|_| string(r, "replace"))
                    .transpose()?
                    .unwrap_or("")
                    .into(),
            })
        })
        .collect()
}
pub fn read_only(name: &str) -> bool {
    matches!(
        name,
        "get_regex_profiles"
            | "get_regex_groups"
            | "apply_regex_profile"
            | "get_app_settings"
            | "test_regex_chain"
    )
}
fn check_revision(s: &Settings, a: &Value) -> Result<()> {
    if let Some(token) = a.get("expectedRevision") {
        ensure!(
            token.as_str().and_then(|v| v.parse::<Uuid>().ok()) == Some(s.revision),
            "Catalog changed or invalid expectedRevision. Read get_regex_profiles again and reselect the target."
        );
    }
    Ok(())
}

fn flag(a: &Value, name: &str) -> Result<bool> {
    a.get(name)
        .map(|v| {
            v.as_bool()
                .with_context(|| format!("{name} must be a boolean."))
        })
        .transpose()
        .map(Option::unwrap_or_default)
}

fn profiles(s: &Settings, a: &Value) -> Result<Value> {
    let summary = flag(a, "summary")?;
    let filter = a.get("groupId").map(|v| group(s, v)).transpose()?;
    let index = a
        .get("profileIndex")
        .map(|_| number(a, "profileIndex"))
        .transpose()?;
    let query = a
        .get("query")
        .map(|_| string(a, "query"))
        .transpose()?
        .unwrap_or("")
        .trim()
        .to_lowercase();
    let matches = |text: &str| !query.is_empty() && text.to_lowercase().contains(&query);
    // Resolve each group once. A profile row should be usable without the
    // model joining two tables of IDs or seeing unrelated saved examples.
    let mut groups = HashMap::new();
    if summary || !query.is_empty() {
        for g in &s.groups {
            groups.insert(
                g.id,
                (g.name.as_str(), matches(&g.name) || matches(&g.description)),
            );
        }
    }
    let mut matched_groups = std::collections::HashSet::new();
    let mut rows = Vec::new();
    for (i, p) in s.profiles.iter().enumerate() {
        if index.is_some_and(|n| n != i as u64) || filter.is_some_and(|g| p.group_id != g) {
            continue;
        }
        let group = p.group_id.and_then(|id| groups.get(&id));
        if !query.is_empty() {
            if !group.is_some_and(|(_, hit)| *hit)
                && !matches(&p.regex_name)
                && !matches(&p.description)
            {
                continue;
            }
            if let Some(id) = p.group_id {
                matched_groups.insert(id);
            }
        }
        rows.push(if summary {
            json!({"index":i, "name":p.regex_name, "comment":p.description,
                "groupId":p.group_id, "groupName":group.map(|(name,_)|name), "ruleCount":p.rules().len()})
        } else {
            p.dto(i)
        });
    }
    ensure!(
        index.is_none() || !rows.is_empty(),
        "No such profile in this group."
    );
    let mut result = json!({"revision":s.revision});
    result["profiles"] = Value::Array(rows);
    result["groups"] = Value::Array(group_list(s, |id| {
        query.is_empty() || matched_groups.contains(&id)
    }));
    Ok(result)
}

pub fn read(s: &Settings, name: &str, a: &Value) -> Result<Value> {
    check_revision(s, a)?;
    match name {
        "get_app_settings" => {
            let mut settings = s.settings_dto();
            settings["revision"] = json!(s.revision);
            Ok(settings)
        }
        "get_regex_groups" => Ok(
            json!({"revision":s.revision,"rootOrder":s.root_order(),"groups":group_list(s, |_| true),"ungrouped":s.profiles.iter().enumerate().filter_map(|(i,p)|p.group_id.is_none().then_some(i)).collect::<Vec<_>>()}),
        ),
        "get_regex_profiles" => profiles(s, a),
        "apply_regex_profile" => apply(s, a),
        "test_regex_chain" => {
            let input = string(a, "input")?;
            let output_only = flag(a, "outputOnly")?;
            ensure!(
                ["chain", "profileIndex", "index"]
                    .iter()
                    .filter(|key| a.get(**key).is_some())
                    .count()
                    == 1,
                "Supply one chain for an inline transformation or one profileIndex for a saved profile."
            );
            let inline;
            let chain = if let Some(v) = a.get("chain") {
                inline = rules(v)?;
                &inline[..]
            } else {
                let i = number(
                    a,
                    if a.get("profileIndex").is_some() {
                        "profileIndex"
                    } else {
                        "index"
                    },
                )? as usize;
                s.profiles.get(i).context("Invalid profile index")?.rules()
            };
            let output = engine::transform(input.into(), chain)?;
            let mut result = if output_only {
                json!({})
            } else {
                json!({"input":input})
            };
            result["output"] = Value::String(output);
            Ok(result)
        }
        _ => bail!("Unknown read operation"),
    }
}

// Positions are only stable within the snapshot that supplied them. Check on
// the writer thread even when a client has skipped MCP schema validation.
pub(crate) const REVISION_REQUIRED: &str = "Missing expectedRevision. Read get_regex_profiles, select the target again and pass that list's revision as expectedRevision.";

pub fn change(s: &mut Settings, name: &str, a: &Value) -> Result<Value> {
    // Run on the single writer thread after dequeueing, not on the network
    // thread where another edit could still overtake the request.
    check_revision(s, a)?;
    ensure!(
        a.get("hotkey").is_none(),
        "Shortcuts are managed in the desktop editor."
    );
    let needs_revision = match name {
        "upsert_regex_profile" => a.get("index").is_some(),
        "delete_regex_group" => flag(a, "deleteProfiles")?,
        "delete_regex_profile"
        | "assign_regex_group"
        | "move_regex_card"
        | "insert_regex_chain_item"
        | "update_regex_chain_item"
        | "delete_regex_chain_item"
        | "move_regex_chain_item" => true,
        _ => false,
    };
    if needs_revision {
        ensure!(a.get("expectedRevision").is_some(), REVISION_REQUIRED);
    }
    let result = match name {
        "upsert_regex_group" => {
            let id = a.get("groupId").map(guid).transpose()?;
            let name = string(a, "name")?.trim();
            let description = a
                .get("description")
                .map(|_| string(a, "description"))
                .transpose()?;
            let id = s.upsert_group(id, name, description)?;
            json!({"saved":true,"groupId":id,"name":name,"description":s.groups[s.group(id)?].description})
        }
        "delete_regex_group" => {
            let id = guid(&a["groupId"])?;
            let cascade = flag(a, "deleteProfiles")?;
            let count = if cascade {
                let ids: Vec<_> = s
                    .profiles
                    .iter()
                    .filter(|p| p.group_id == Some(id))
                    .map(|p| p.id)
                    .collect();
                s.delete_selection(&ids, &[id])?;
                ids.len()
            } else {
                s.dissolve(id)?;
                0
            };
            json!({"deleted":true,"groupId":id,"profilesPreserved":!cascade,"deletedProfileCount":count})
        }
        "move_regex_card" => {
            s.move_card(
                serde_json::from_value(a["card"].clone())
                    .context("card must be a profile index or group UUID.")?,
                serde_json::from_value(a["target"].clone())
                    .context("target must be a profile index or group UUID.")?,
                a["after"].as_bool().context("after must be a boolean.")?,
            )?;
            json!({"saved":true,"rootOrder":s.root_order()})
        }
        "assign_regex_group" => {
            let id = group(s, a.get("groupId").context("groupId is required.")?)?;
            let indices: Vec<usize> = serde_json::from_value(a["profileIndices"].clone())?;
            s.assign(id, &indices)?;
            json!({"saved":true,"groupId":id,"profileIndices":indices})
        }
        "upsert_regex_profile" => {
            let index = a
                .get("index")
                .map(|_| number(a, "index").map(|n| n as usize))
                .transpose()?;
            let mut p = if let Some(i) = index {
                s.profiles
                    .get(i)
                    .context("Profile index does not exist.")?
                    .as_ref()
                    .clone()
            } else {
                ensure!(
                    a.get("chain").is_some(),
                    "chain is required for new profiles."
                );
                Profile::new(string(a, "name")?)
            };
            if a.get("name").is_some() {
                let name = string(a, "name")?.trim();
                ensure!(!name.is_empty(), "Enter a profile name.");
                p.regex_name = name.into();
            }
            if a.get("comment").is_some() {
                p.description = string(a, "comment")?.into();
            }
            if let Some(v) = a.get("inputText").or_else(|| a.get("input")) {
                p.input_text = v.as_str().context("Expected a test input string.")?.into();
                p.test_input_line_ending = Some(detect(&p.input_text, false));
            }
            if let Some(v) = a.get("groupId") {
                p.group_id = group(s, v)?;
            }
            if let Some(v) = a.get("chain") {
                p.regex_chain.items = rules(v)?;
            }
            engine::validate(p.rules())?;
            if index.is_some() {
                p.renew();
            }
            let i = index.unwrap_or(s.profiles.len());
            s.put(index, p)?;
            json!({"saved":true,"index":i,"profile":s.profiles[i].dto(i)})
        }
        "delete_regex_profile" => {
            let i = number(a, "index")? as usize;
            let id = s.profiles.get(i).context("Invalid profile index")?.id;
            s.delete_selection(&[id], &[])?;
            json!({"deleted":true,"index":i})
        }
        "insert_regex_chain_item"
        | "update_regex_chain_item"
        | "delete_regex_chain_item"
        | "move_regex_chain_item" => {
            let i = number(a, "profileIndex")? as usize;
            let mut j = number(a, "chainIndex")? as usize;
            let mut p = s
                .profiles
                .get(i)
                .context("Invalid profile index")?
                .as_ref()
                .clone();
            let items = &mut p.regex_chain.items;
            ensure!(
                j < items.len() || name.starts_with("insert") && j == items.len(),
                "Invalid chain index."
            );
            let (field, item) = match name {
                "insert_regex_chain_item" => {
                    let item = Rule {
                        pattern: string(a, "regex")?.into(),
                        replacement: a
                            .get("replace")
                            .map(|_| string(a, "replace"))
                            .transpose()?
                            .unwrap_or("")
                            .into(),
                    };
                    items.insert(j, item.clone());
                    ("insertedItem", item)
                }
                "update_regex_chain_item" => {
                    ensure!(
                        a.get("regex").is_some() || a.get("replace").is_some(),
                        "Specify regex or replace."
                    );
                    if a.get("regex").is_some() {
                        items[j].pattern = string(a, "regex")?.into();
                    }
                    if a.get("replace").is_some() {
                        items[j].replacement = string(a, "replace")?.into();
                    }
                    ("updatedItem", items[j].clone())
                }
                "move_regex_chain_item" => {
                    let to = number(a, "toIndex")? as usize;
                    ensure!(to < items.len(), "Invalid destination chain index.");
                    let item = items.remove(j);
                    items.insert(to, item.clone());
                    j = to;
                    ("movedItem", item)
                }
                _ => ("deletedItem", items.remove(j)),
            };
            if !name.starts_with("delete") {
                engine::validate(items)?;
            }
            p.renew();
            s.put(Some(i), p)?;
            json!({"saved":true,"profileIndex":i,"chainIndex":j,(field):{"regex":item.pattern,"replace":item.replacement},"profile":s.profiles[i].dto(i)})
        }
        "set_app_setting" => {
            let key = string(a, "key")?;
            let value = s.setting(key, &a["value"])?;
            let key = match key.to_ascii_lowercase().as_str() {
                "mcpenabled" => "McpEnabled",
                "port" | "mcpport" => "McpPort",
                _ => key,
            };
            json!({"saved":true,"key":key,"value":value,"settings":s.settings_dto()})
        }
        _ => bail!("Unknown tool {name}"),
    };
    Ok(result)
}

fn request(path: &Path, list_only: bool) -> Result<Value> {
    if list_only {
        return Ok(list(&Settings::load(path, false)?.0));
    }
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let mut a: Value = serde_json::from_str(raw.trim_start_matches('\u{feff}'))?;
    drop(raw);
    if let Some(v) = a.get("chain") {
        ensure!(
            a.get("profileIndex").is_none() && a.get("profileName").is_none(),
            "Use a saved profile or an inline chain."
        );
        let chain = rules(v)?;
        let Value::String(input) = a["input"].take() else {
            bail!("input must be a string")
        };
        let output = engine::transform(input, &chain)?;
        let mut response = json!({});
        response["output"] = Value::String(output);
        return Ok(response);
    }
    apply(&Settings::load(path, false)?.0, &a)
}
pub fn run(path: &Path, list_only: bool) -> i32 {
    let (response, code) = match request(path, list_only) {
        Ok(v) => (v, 0),
        Err(e) => (json!({"error":format!("{e:#}")}), 2),
    };
    let mut out = io::BufWriter::new(io::stdout().lock());
    if serde_json::to_writer(&mut out, &response).is_err()
        || writeln!(out).is_err()
        || out.flush().is_err()
    {
        return 2;
    }
    code
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_profiles_and_group_identity() {
        let mut s = Settings::default();
        let g = change(&mut s, "upsert_regex_group", &json!({"name":"문서"})).unwrap()["groupId"]
            .clone();
        for _ in 0..2 {
            change(&mut s,"upsert_regex_profile",&json!({"name":"정리","chain":[{"regex":"[\\r\\n]+","replace":" "}],"inputText":"untouched"})).unwrap();
        }
        let rev = s.revision;
        change(
            &mut s,
            "assign_regex_group",
            &json!({"groupId":g,"profileIndices":[1],"expectedRevision":rev}),
        )
        .unwrap();
        let before = serde_json::to_string(&s).unwrap();
        assert!(apply(&s, &json!({"profileName":"정리","input":"x"})).is_err());
        assert_eq!(
            apply(
                &s,
                &json!({"profileName":"정리","groupName":"문서","input":"가\r\n나"})
            )
            .unwrap()["output"],
            "가 나"
        );
        assert_eq!(before, serde_json::to_string(&s).unwrap());
        change(
            &mut s,
            "upsert_regex_group",
            &json!({"groupId":g,"name":"PDF"}),
        )
        .unwrap();
        assert_eq!(
            read(&s, "get_regex_profiles", &json!({"groupId":g})).unwrap()["profiles"][0]["index"],
            1
        );
        assert!(apply(&s, &json!({"profileIndex":0,"groupId":g,"input":"x"})).is_err());
    }
    #[test]
    fn compact_reads_exclude_saved_samples_and_keep_global_indices() {
        let mut s = Settings::default();
        let id = s.upsert_group(None, "Docs", Some("Clean text")).unwrap();
        for group in [None, Some(id)] {
            change(
                &mut s,
                "upsert_regex_profile",
                &json!({
                    "name":"Format","groupId":group,"comment":"normalize",
                    "inputText":"private sample","chain":[{"regex":"secret pattern"}]
                }),
            )
            .unwrap();
        }
        let catalog = read(
            &s,
            "get_regex_profiles",
            &json!({"groupId":id,"summary":true}),
        )
        .unwrap();
        assert_eq!(
            catalog["profiles"],
            json!([{"index":1,"groupId":id,"groupName":"Docs","name":"Format","comment":"normalize","ruleCount":1}])
        );
        assert_eq!(catalog["groups"][0]["description"], "Clean text");
        assert!(!catalog.to_string().contains("private sample"));
        assert!(!catalog.to_string().contains("secret pattern"));
        let search = |q: &str| {
            read(
                &s,
                "get_regex_profiles",
                &json!({"summary":true, "query":q}),
            )
            .unwrap()
        };
        assert_eq!(search(" clEAN text "), catalog);
        assert_eq!(search("doc"), catalog);
        assert_eq!(search("NORMALIZE")["profiles"].as_array().unwrap().len(), 2);
        for hidden in ["private sample", "secret pattern"] {
            assert_eq!(search(hidden)["profiles"], json!([]));
            assert_eq!(search(hidden)["groups"], json!([]));
        }
        let full = read(&s, "get_regex_profiles", &json!({"profileIndex":1})).unwrap();
        assert_eq!(full["profiles"], json!([s.profiles[1].dto(1)]));
        for req in [
            json!({"profileIndex":9}),
            json!({"profileIndex":1,"groupId":null}),
            json!({"summary":"true"}),
        ] {
            assert!(read(&s, "get_regex_profiles", &req).is_err());
        }
    }

    #[test]
    fn inline_output_can_be_empty_and_a_typo_cannot_silently_delete_text() {
        let s = Settings::default();
        let args = json!({"chain":[{"regex":"."}],"input":"한글😀","outputOnly":true});
        assert_eq!(
            read(&s, "test_regex_chain", &args).unwrap(),
            json!({"output":""})
        );
        assert!(
            read(
                &s,
                "test_regex_chain",
                &json!({
                    "chain":[{"regex":".","replacement":"x"}], "input":"abc"
                })
            )
            .is_err()
        );
    }

    #[test]
    fn desktop_and_agent_edit_the_same_profile_without_sharing_shortcuts() {
        use crate::editor;
        let mut s = Settings::default();
        let first = change(&mut s, "upsert_regex_profile", &json!({"name":"Pattern","inputText":"sample","chain":[{"regex":"a","replace":"b"},{"regex":"b","replace":"c"}]})).unwrap();
        assert!(first["profile"].get("hotkey").is_none());
        let id = s.profiles[0].id;
        editor::change(
            &mut s,
            "shortcut",
            &json!({"id":id,"modifiers":5,"key":119}),
        )
        .unwrap();
        let revision = s.revision;
        let edited = change(
            &mut s,
            "move_regex_chain_item",
            &json!({"profileIndex":0,"chainIndex":1,"toIndex":0,"expectedRevision":revision}),
        )
        .unwrap();
        assert_eq!(edited["chainIndex"], 0);
        assert!(edited["profile"].get("hotkey").is_none());
        assert_eq!(
            apply(&s, &json!({"profileIndex":0,"input":"a"})).unwrap()["output"],
            "b"
        );
        let state = editor::state(&s, None, |_| false);
        let shown = &state["profiles"][0];
        assert_eq!(shown["previousId"], id);
        assert_ne!(shown["id"], id);
        assert_eq!(shown["shortcut"], "Ctrl + Shift + F8");
        assert_eq!(shown["input"], "sample");
        assert_eq!(shown["rules"][0]["pattern"], "b");
        assert!(
            editor::change(
                &mut s,
                "edit",
                &json!({"id":id,"name":"late","note":"","input":"","rules":[]})
            )
            .is_err()
        );
        for args in [
            json!({"index":0,"hotkey":"Alt+F2"}),
            json!({"index":0,"name":" ","expectedRevision":revision}),
        ] {
            assert!(change(&mut s, "upsert_regex_profile", &args).is_err());
        }
        assert_eq!(state, editor::state(&s, None, |_| false));
        let saved = serde_json::to_string(&s).unwrap();
        assert!(!saved.to_lowercase().contains("previous"));
        let restored: Settings = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.profiles[0].hotkey, s.profiles[0].hotkey);
        assert_eq!(restored.profiles[0].previous_id, None);
        assert!(
            read(&restored, "get_regex_profiles", &json!({})).unwrap()["profiles"][0]
                .get("hotkey")
                .is_none()
        );
    }

    #[test]
    fn card_moves_follow_visible_slots_and_guard_group_deletion() {
        let mut s = Settings::default();
        let g = s.upsert_group(None, "Docs", None).unwrap();
        for (i, name) in ["A", "B", "C", "D", "E"].iter().enumerate() {
            change(
                &mut s,
                "upsert_regex_profile",
                &json!({"name":name,"chain":[],"groupId":(i%2==0).then_some(g)}),
            )
            .unwrap();
        }
        let rev = s.revision;
        let root =
            |s: &Settings| read(s, "get_regex_groups", &json!({})).unwrap()["rootOrder"].clone();
        assert_eq!(root(&s), json!([g, 1, 3]));
        let move_card = |s: &mut Settings, card: Value, target: Value, after: bool| {
            change(
                s,
                "move_regex_card",
                &json!({"card":card,"target":target,"after":after,"expectedRevision":rev}),
            )
        };
        let names = |s: &Settings| {
            s.profiles
                .iter()
                .map(|p| p.regex_name.as_str())
                .collect::<String>()
        };
        move_card(&mut s, json!(0), json!(4), true).unwrap();
        assert_eq!(names(&s), "CBEDA");
        move_card(&mut s, json!(4), json!(0), false).unwrap();
        assert_eq!(names(&s), "ABCDE");
        move_card(&mut s, json!(0), json!(4), false).unwrap();
        assert_eq!(names(&s), "CBADE");
        move_card(&mut s, json!(4), json!(0), true).unwrap();
        assert_eq!(names(&s), "CBEDA");
        assert!(move_card(&mut s, json!(0), json!(1), true).is_err());
        move_card(&mut s, json!(g), json!(1), true).unwrap();
        assert_eq!(root(&s), json!([1, g, 3]));
        move_card(&mut s, json!(3), json!(1), false).unwrap();
        assert_eq!(names(&s), "CDEBA");
        assert_eq!(root(&s), json!([1, 3, g]));
        change(
            &mut s,
            "delete_regex_profile",
            &json!({"index":1,"expectedRevision":rev}),
        )
        .unwrap();
        assert_eq!(root(&s), json!([2, g]));
        for args in [
            json!({"groupId":g,"deleteProfiles":true}),
            json!({"groupId":g,"deleteProfiles":true,"expectedRevision":Uuid::new_v4()}),
        ] {
            assert!(change(&mut s, "delete_regex_group", &args).is_err());
        }
        assert_eq!(names(&s), "CEBA");
        let report = change(
            &mut s,
            "delete_regex_group",
            &json!({"groupId":g,"deleteProfiles":true,"expectedRevision":rev}),
        )
        .unwrap();
        assert_eq!(report["deletedProfileCount"], 3);
        assert_eq!(names(&s), "B");
        assert_eq!(root(&s), json!([0]));
        s.validate().unwrap();
    }

    #[test]
    fn positional_writes_refuse_missing_and_stale_revisions_before_mutation() {
        let mut s = Settings::default();
        for name in ["A", "B", "C"] {
            change(
                &mut s,
                "upsert_regex_profile",
                &json!({"name":name,"chain":[
                    {"regex":"first","replace":"1"},{"regex":"second","replace":"2"}
                ]}),
            )
            .unwrap();
        }
        let old = s.revision;
        change(
            &mut s,
            "delete_regex_profile",
            &json!({"index":0,"expectedRevision":old}),
        )
        .unwrap();
        // Simulate the desktop commit. B's old position now belongs to C.
        s.revision = Uuid::new_v4();
        let snapshot = serde_json::to_vec(&s).unwrap();
        for (name, mut args) in [
            ("delete_regex_profile", json!({"index":1})),
            ("upsert_regex_profile", json!({"index":1,"name":"wrong"})),
            (
                "assign_regex_group",
                json!({"profileIndices":[1],"groupId":null}),
            ),
            (
                "move_regex_card",
                json!({"card":1,"target":0,"after":false}),
            ),
            (
                "insert_regex_chain_item",
                json!({"profileIndex":1,"chainIndex":0,"regex":"abc"}),
            ),
            (
                "update_regex_chain_item",
                json!({"profileIndex":1,"chainIndex":0,"replace":"bad"}),
            ),
            (
                "move_regex_chain_item",
                json!({"profileIndex":1,"chainIndex":0,"toIndex":1}),
            ),
            (
                "delete_regex_chain_item",
                json!({"profileIndex":1,"chainIndex":0}),
            ),
        ] {
            assert_eq!(
                change(&mut s, name, &args).unwrap_err().to_string(),
                REVISION_REQUIRED,
                "{name}"
            );
            for invalid in [json!(old), Value::Null, json!("invalid")] {
                args["expectedRevision"] = invalid;
                let err = change(&mut s, name, &args).unwrap_err();
                assert!(err.to_string().contains("Catalog changed"), "{name}");
            }
            assert_eq!(serde_json::to_vec(&s).unwrap(), snapshot);
        }
        let latest = read(&s, "get_regex_profiles", &json!({"summary":true})).unwrap();
        assert_eq!(latest["profiles"][0]["name"], "B");
        change(
            &mut s,
            "delete_regex_profile",
            &json!({"index":0,"expectedRevision":latest["revision"]}),
        )
        .unwrap();
        assert_eq!(s.profiles.len(), 1);
        assert_eq!(s.profiles[0].regex_name, "C");
    }

    #[test]
    fn chain_mutations() {
        let mut s = Settings::default();
        change(
            &mut s,
            "upsert_regex_profile",
            &json!({"name":"test","chain":[]}),
        )
        .unwrap();
        let rev = s.revision;
        for (op, r) in [("insert", "X"), ("update", "Y"), ("delete", "")] {
            change(
                &mut s,
                &format!("{op}_regex_chain_item"),
                &json!({"profileIndex":0,"chainIndex":0,"regex":"A","replace":r,"expectedRevision":rev}),
            )
            .unwrap();
            assert_eq!(
                read(&s, "test_regex_chain", &json!({"index":0,"input":"A"})).unwrap()["output"],
                if op == "delete" { "A" } else { r }
            );
        }
    }
}
