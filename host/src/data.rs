use crate::grid::Card;
use crate::messages::{self, Formatted, Text};
use crate::{
    engine::{CR_LF, LINE_BREAKS, Rule},
    keys::Key,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    fs::{self, OpenOptions},
    io::{BufWriter, Write},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
use uuid::Uuid;

pub fn nullable<'de, T: Default + Deserialize<'de>, D: Deserializer<'de>>(
    d: D,
) -> std::result::Result<T, D::Error> {
    Ok(Option::deserialize(d)?.unwrap_or_default())
}
fn fresh_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Group {
    pub id: Uuid,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid_index: Option<usize>,
}
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Chain {
    #[serde(rename = "ChainItems", deserialize_with = "chain_items")]
    pub items: Vec<Rule>,
}
fn chain_items<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Vec<Rule>, D::Error> {
    Ok(Option::<Vec<Option<Rule>>>::deserialize(d)?
        .unwrap_or_default()
        .into_iter()
        .flatten()
        .collect())
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Profile {
    #[serde(skip, default = "fresh_id")]
    pub id: u64,
    // A new editor token rejects late saves. The previous token lets an open
    // form follow the same profile, without using a mutable catalog index.
    #[serde(skip)]
    pub previous_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_id: Option<Uuid>,
    #[serde(
        rename = "HotkeyName",
        alias = "RegexName",
        default,
        deserialize_with = "nullable"
    )]
    pub regex_name: String,
    #[serde(
        rename = "HotkeyComment",
        alias = "Description",
        default,
        deserialize_with = "nullable"
    )]
    pub description: String,
    #[serde(default, deserialize_with = "nullable")]
    pub hotkey: Key,
    #[serde(default, deserialize_with = "nullable")]
    pub regex_chain: Chain,
    #[serde(default, deserialize_with = "nullable")]
    pub input_text: String,
    #[serde(default)]
    pub test_input_line_ending: Option<u8>,
}
fn normalize(text: &str, ending: u8) -> String {
    if ending == 1 && !text.contains('\r') {
        return text.to_owned();
    }
    let s = text.replace("\r\n", "\n").replace('\r', "\n");
    match ending {
        1 => s,
        2 => s.replace('\n', "\r"),
        _ => s.replace('\n', "\r\n"),
    }
}
pub fn detect(text: &str, legacy: bool) -> u8 {
    for (i, b) in text.bytes().enumerate() {
        if b == b'\n' {
            return 1;
        }
        if b == b'\r' {
            if text.as_bytes().get(i + 1) == Some(&b'\n') {
                return 0;
            }
            if !legacy {
                return 2;
            }
        }
    }
    0
}
impl Profile {
    pub fn new(regex_name: &str) -> Self {
        Self {
            id: fresh_id(),
            previous_id: None,
            group_id: None,
            regex_name: regex_name.into(),
            description: String::new(),
            hotkey: Key::default(),
            regex_chain: Chain::default(),
            input_text: String::new(),
            test_input_line_ending: None,
        }
    }
    pub fn renew(&mut self) {
        self.previous_id = Some(std::mem::replace(&mut self.id, fresh_id()));
    }
    pub fn rules(&self) -> &[Rule] {
        &self.regex_chain.items
    }
    pub fn sample(&self) -> String {
        if self.test_input_line_ending.is_none()
            && self.input_text.contains('\r')
            && !self.input_text.contains('\n')
        {
            normalize(&self.input_text, 0)
        } else {
            self.input_text.clone()
        }
    }
    pub fn editor_input(&self) -> std::borrow::Cow<'_, str> {
        if self.input_text.contains('\r') {
            normalize(&self.input_text, 1).into()
        } else {
            self.input_text.as_str().into()
        }
    }
    pub fn set_sample(&mut self, text: &str) {
        let ending = self
            .test_input_line_ending
            .filter(|e| *e < 3)
            .unwrap_or_else(|| detect(&self.input_text, true));
        self.input_text = if self.editor_input() == text {
            self.sample()
        } else {
            normalize(text, ending)
        };
        self.test_input_line_ending = Some(ending);
    }
    pub fn dto(&self, i: usize) -> Value {
        json!({"index":i,"groupId":self.group_id,"name":self.regex_name,"comment":self.description,"inputText":self.input_text,
            "chain":self.rules().iter().map(|r|json!({"regex":r.pattern,"replace":r.replacement})).collect::<Vec<_>>()})
    }
}

// Keep the two original settings on disk. An older client can disable
// notifications while retaining its preferred sound for when it reenables them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum NotificationMode {
    Off,
    Silent,
    Sound,
}
impl NotificationMode {
    pub fn from_flags(enabled: bool, sound: bool) -> Self {
        match (enabled, sound) {
            (false, _) => Self::Off,
            (true, false) => Self::Silent,
            (true, true) => Self::Sound,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Settings {
    // Missing in 4.0.0. Imports keep the receiving catalog's version.
    #[serde(default)]
    pub starter_version: u8,
    // An MCP client may hold global indices across a reorder, edit or restart.
    // This token belongs to the live snapshot only, never to imported files.
    #[serde(skip)]
    pub revision: Uuid,
    #[serde(rename = "RegexCollection", deserialize_with = "nullable")]
    pub profiles: Vec<Arc<Profile>>,
    #[serde(rename = "RegexGroups", deserialize_with = "nullable")]
    pub groups: Vec<Group>,
    pub notification: bool,
    pub notification_sound: bool,
    pub start_on_tray: bool,
    pub top_most: bool,
    #[serde(rename = "AppBackgroundRequestedTheme")]
    pub theme: String,
    #[serde(rename = "Localization")]
    pub language: String,
    #[serde(rename = "McpEnabled")]
    pub mcp: bool,
    // Failure to bind on launch is temporary, even if other edits are saved.
    #[serde(skip)]
    pub mcp_unavailable: bool,
    #[serde(rename = "McpPort")]
    pub port: u16,
    #[serde(skip)]
    pub startup: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            starter_version: 1,
            revision: Uuid::nil(),
            profiles: vec![],
            groups: vec![],
            notification: true,
            notification_sound: false,
            start_on_tray: false,
            top_most: false,
            theme: "Dark".into(),
            language: crate::platform::language().into(),
            mcp: true,
            mcp_unavailable: false,
            port: 39333,
            startup: false,
        }
    }
}
// Detect duplicate and legacy settings without retaining a second profile tree.
fn setting_keys(raw: &[u8]) -> Result<HashSet<String>> {
    use serde::de::{Error, IgnoredAny, MapAccess, Visitor};
    struct Keys;
    impl<'de> Visitor<'de> for Keys {
        type Value = HashSet<String>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a settings object")
        }
        fn visit_map<M: MapAccess<'de>>(
            self,
            mut m: M,
        ) -> std::result::Result<Self::Value, M::Error> {
            let mut keys = HashSet::new();
            while let Some(key) = m.next_key::<String>()? {
                if !keys.insert(key) {
                    return Err(M::Error::custom("Duplicate setting"));
                }
                m.next_value::<IgnoredAny>()?;
            }
            Ok(keys)
        }
    }
    let mut de = serde_json::Deserializer::from_slice(raw);
    let keys = de.deserialize_map(Keys)?;
    de.end()?;
    Ok(keys)
}
pub fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || a.to_lowercase() == b.to_lowercase()
}
impl Settings {
    pub fn notification_mode(&self) -> NotificationMode {
        NotificationMode::from_flags(self.notification, self.notification_sound)
    }
    pub fn set_notification_mode(&mut self, mode: NotificationMode) {
        self.notification = mode != NotificationMode::Off;
        self.notification_sound = mode == NotificationMode::Sound;
    }
    pub fn mcp_enabled(&self) -> bool {
        self.mcp && !self.mcp_unavailable
    }
    pub fn set_mcp(&mut self, enabled: bool) {
        self.mcp = enabled;
        self.mcp_unavailable = false;
    }
    pub fn ko(&self) -> bool {
        self.language == "ko-KR"
    }
    pub fn l(&self, en: &'static str, ko: &'static str) -> &'static str {
        if self.ko() { ko } else { en }
    }
    const STARTER_LABELS: [(&str, &str); 2] = [
        (
            "Remove line breaks",
            "Replace line breaks with a single space.",
        ),
        ("줄바꿈 정리", "줄바꿈을 공백 한 칸으로 바꿉니다."),
    ];
    const ALT_F1: Key = Key {
        modifiers: 2,
        key: 112,
    };
    pub fn starter(&self) -> Profile {
        let (name, description) = Self::STARTER_LABELS[usize::from(self.ko())];
        let mut p = Profile::new(name);
        p.description = description.into();
        p.hotkey = Self::ALT_F1;
        p.regex_chain.items.push(Rule {
            pattern: LINE_BREAKS.into(),
            replacement: " ".into(),
        });
        p
    }
    fn upgrade_starter(&mut self) -> bool {
        if self.starter_version != 0 {
            return false;
        }
        self.starter_version = 1;
        // 4.0.0 had no persistent profile IDs. Require a unique Alt+F1
        // binding and the complete original preset in either language.
        let mut bound = self
            .profiles
            .iter_mut()
            .filter(|p| p.hotkey == Self::ALT_F1);
        let (Some(p), None) = (bound.next(), bound.next()) else {
            return false;
        };
        if p.group_id.is_some()
            || !p.input_text.is_empty()
            || p.test_input_line_ending.is_some()
            || !Self::STARTER_LABELS.contains(&(p.regex_name.as_str(), p.description.as_str()))
            || !matches!(p.rules(), [rule] if rule.pattern == CR_LF && rule.replacement == " ")
        {
            return false;
        }
        Arc::make_mut(p).regex_chain.items[0].pattern = LINE_BREAKS.into();
        true
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(self.port != 0, messages::PORT);
        ensure!(
            matches!(self.theme.as_str(), "Default" | "Light" | "Dark"),
            Text("Invalid theme.", "올바르지 않은 테마입니다.")
        );
        ensure!(
            matches!(self.language.as_str(), "en-US" | "ko-KR"),
            Text("Unsupported language.", "지원하지 않는 언어입니다.")
        );
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        for g in &self.groups {
            ensure!(
                !g.id.is_nil() && ids.insert(g.id),
                Text(
                    "Invalid or duplicate group ID.",
                    "그룹 ID가 올바르지 않거나 중복되었습니다."
                )
            );
            ensure!(
                !g.name.trim().is_empty() && names.insert(g.name.trim().to_lowercase()),
                messages::GROUP_NAME
            );
        }
        ensure!(
            self.profiles
                .iter()
                .all(|p| p.group_id.is_none_or(|g| ids.contains(&g))),
            Text(
                "Unknown profile group.",
                "프로필이 속한 그룹을 찾을 수 없습니다."
            )
        );
        Ok(())
    }
    pub fn index(&self, id: u64) -> Result<usize> {
        self.profiles
            .iter()
            .position(|p| p.id == id)
            .context(messages::PROFILE)
    }
    pub fn name(&self, id: Option<Uuid>) -> Option<&str> {
        let id = id?;
        self.groups
            .iter()
            .find(|g| g.id == id)
            .map(|g| g.name.as_str())
    }
    pub fn group(&self, id: Uuid) -> Result<usize> {
        self.groups.iter().position(|g| g.id == id).context(Text(
            "Unknown groupId.",
            "해당 그룹을 찾을 수 없습니다. 그룹 목록을 확인하세요.",
        ))
    }
    pub fn upsert_group(
        &mut self,
        id: Option<Uuid>,
        name: &str,
        description: Option<&str>,
    ) -> Result<Uuid> {
        let name = name.trim();
        ensure!(
            !name.is_empty()
                && !self
                    .groups
                    .iter()
                    .any(|g| Some(g.id) != id && same(&g.name, name)),
            messages::GROUP_NAME
        );
        if let Some(id) = id {
            let i = self.group(id)?;
            self.groups[i].name = name.into();
            // Older clients only send the name. An explicit empty string clears the description.
            if let Some(text) = description {
                self.groups[i].description = text.trim().into();
            }
            Ok(id)
        } else {
            let id = Uuid::new_v4();
            self.groups.push(Group {
                id,
                name: name.into(),
                description: description.unwrap_or_default().trim().into(),
                grid_index: None,
            });
            Ok(id)
        }
    }
    pub fn assign(&mut self, id: Option<Uuid>, indices: &[usize]) -> Result<()> {
        if let Some(id) = id {
            self.group(id)?;
        }
        ensure!(
            !indices.is_empty() && indices.iter().all(|&i| i < self.profiles.len()),
            messages::SELECTION
        );
        if id.is_some() && indices.iter().any(|&i| self.profiles[i].group_id.is_none()) {
            let removed: HashSet<_> = indices
                .iter()
                .map(|&i| Card::Profile(self.profiles[i].id))
                .collect();
            let mut cards = self.grid();
            cards.retain(|card| !removed.contains(card));
            self.place_groups(&cards);
        }
        let previous = indices
            .iter()
            .filter_map(|&i| self.profiles[i].group_id)
            .filter(|old| Some(*old) != id)
            .collect();
        self.set_membership(id, indices);
        self.remove_emptied_groups(previous);
        Ok(())
    }
    // Only consider groups which just lost members. An empty group created
    // explicitly through MCP may be waiting for its first profile.
    pub fn remove_emptied_groups(&mut self, mut candidates: HashSet<Uuid>) {
        if candidates.is_empty() {
            return;
        }
        for p in &self.profiles {
            if let Some(id) = p.group_id {
                candidates.remove(&id);
                if candidates.is_empty() {
                    return;
                }
            }
        }
        let mut cards = self.grid();
        cards.retain(|card| !matches!(card, Card::Group(id) if candidates.contains(id)));
        self.groups.retain(|g| !candidates.contains(&g.id));
        self.place_groups(&cards);
    }

    fn set_membership(&mut self, id: Option<Uuid>, indices: &[usize]) {
        for &i in indices {
            if self.profiles[i].group_id != id {
                let p = Arc::make_mut(&mut self.profiles[i]);
                p.group_id = id;
                p.renew();
            }
        }
    }
    pub fn combine(&mut self, indices: &[usize]) -> Result<Uuid> {
        ensure!(
            indices.len() > 1
                && indices.iter().copied().collect::<HashSet<_>>().len() == indices.len()
                && indices
                    .iter()
                    .all(|&i| self.profiles.get(i).is_some_and(|p| p.group_id.is_none())),
            Text(
                "Select different ungrouped profiles.",
                "그룹에 속하지 않은 서로 다른 프로필을 선택하세요."
            )
        );
        let prefix = self.l("Group", "그룹");
        let names: HashSet<_> = self.groups.iter().map(|g| g.name.to_lowercase()).collect();
        let mut n = 1;
        while names.contains(&format!("{prefix} {n}").to_lowercase()) {
            n += 1;
        }
        // The last profile is the drop target. Replace it in place instead
        // of jumping to the first dragged profile in the catalog.
        let mut cards = self.grid();
        let (target, sources) = indices.split_last().unwrap();
        let removed: HashSet<_> = sources
            .iter()
            .map(|&i| Card::Profile(self.profiles[i].id))
            .collect();
        cards.retain(|card| !removed.contains(card));
        let id = self.upsert_group(None, &format!("{prefix} {n}"), None)?;
        let target = Card::Profile(self.profiles[*target].id);
        if let Some(card) = cards.iter_mut().find(|c| **c == target) {
            *card = Card::Group(id);
        }
        self.place_groups(&cards);
        self.set_membership(Some(id), indices);
        Ok(id)
    }
    pub fn dissolve(&mut self, id: Uuid) -> Result<()> {
        let i = self.group(id)?;
        let mut cards = self.grid();
        cards.retain(|c| *c != Card::Group(id));
        self.groups.remove(i);
        self.place_groups(&cards);
        for p in &mut self.profiles {
            if p.group_id == Some(id) {
                let p = Arc::make_mut(p);
                p.group_id = None;
                p.renew();
            }
        }
        Ok(())
    }
    pub fn put(&mut self, index: Option<usize>, p: Profile) -> Result<Option<Key>> {
        if let Some(g) = p.group_id {
            self.group(g)?;
        }
        let prior = if let Some(i) = index {
            Some(self.profiles.get(i).context(messages::PROFILE)?.hotkey)
        } else {
            None
        };
        let changed = prior != Some(p.hotkey) && p.hotkey != Key::default();
        if changed {
            ensure!(
                p.hotkey.allowed(),
                Text(
                    "Choose a modifier and a non-reserved shortcut.",
                    "시스템에서 사용하는 단축키입니다. 다른 조합을 선택하세요."
                )
            );
            if let Some((_, owner)) = self
                .profiles
                .iter()
                .enumerate()
                .find(|(i, old)| Some(*i) != index && old.hotkey == p.hotkey)
            {
                let shortcut = p.hotkey.display();
                let name = if owner.regex_name.is_empty() {
                    self.l("Untitled", "이름 없음")
                } else {
                    &owner.regex_name
                };
                if self.ko() {
                    anyhow::bail!(Formatted(format!(
                        "‘{name}’에서 {shortcut} 단축키를 이미 사용하고 있습니다."
                    )));
                }
                anyhow::bail!(Formatted(format!(
                    "{shortcut} is already assigned to “{name}”."
                )));
            }
        }
        let strict = changed.then_some(p.hotkey);
        if let Some(i) = index {
            if self.profiles[i].group_id != p.group_id {
                // Apply the same grid/empty-folder rules as a drag, but use
                // the caller's profile identity for the committed edit.
                self.assign(p.group_id, &[i])?;
            }
            self.profiles[i] = Arc::new(p)
        } else {
            self.profiles.push(Arc::new(p))
        }
        Ok(strict)
    }
    fn first_run() -> Self {
        let mut settings = Self::default();
        settings.profiles.push(Arc::new(settings.starter()));
        settings
    }

    // Make the preset available to the CLI immediately after a fresh MSI
    // install. Never replace a catalog, even if the app starts during setup.
    #[cfg(windows)]
    pub fn install_starter(path: &Path) -> Result<bool> {
        if path.try_exists()? {
            return Ok(false);
        }
        Self::first_run().save_with(path, crate::platform::publish_new)?;
        Ok(true)
    }

    pub fn load(path: &Path, initialize: bool) -> Result<(Self, bool)> {
        match fs::read(path) {
            Ok(bytes) => Self::decode(&bytes, initialize),
            // Store installs initialize at first launch. A saved settings file
            // always belongs to an existing user, even without RegexCollection.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && initialize => {
                Ok((Self::first_run(), true))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok((Self::default(), false)),
            Err(e) => Err(e).context(messages::LOAD),
        }
    }

    // A headless MCP client can outlive the desktop. Bind each index to the
    // actual file read for this request, even if the writer is another process.
    pub(crate) fn snapshot(path: &Path) -> Result<Self> {
        use sha2::{Digest, Sha256};
        let bytes = match fs::read(path) {
            Ok(data) => data,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e).context(messages::LOAD),
        };
        let (mut settings, _) = Self::decode(&bytes, false)?;
        let mut hash = [0; 16];
        hash.copy_from_slice(&Sha256::digest(&bytes)[..16]);
        settings.revision = Uuid::from_bytes(hash);
        Ok(settings)
    }

    fn decode(bytes: &[u8], initialize: bool) -> Result<(Self, bool)> {
        let raw = bytes.strip_prefix(&[239, 187, 191]).unwrap_or(bytes);
        let keys = setting_keys(raw).context(messages::LOAD)?;
        let mut s: Self = serde_json::from_slice(raw).context(messages::LOAD)?;
        s.validate()?;
        let unknown = keys.iter().any(|k| {
            !matches!(
                k.as_str(),
                "RegexCollection"
                    | "StarterVersion"
                    | "RegexGroups"
                    | "Notification"
                    | "NotificationSound"
                    | "StartOnTray"
                    | "TopMost"
                    | "AppBackgroundRequestedTheme"
                    | "Localization"
                    | "StartupTask"
                    | "McpEnabled"
                    | "McpPort"
            )
        });
        let upgraded = initialize && s.upgrade_starter();
        Ok((
            s,
            upgraded || initialize && (!keys.contains("McpEnabled") || unknown),
        ))
    }
    pub fn import(&self, path: &Path) -> Result<Self> {
        let bytes = fs::read(path)?;
        let raw = bytes.strip_prefix(&[239, 187, 191]).unwrap_or(&bytes);
        setting_keys(raw)?;
        let v: Value = serde_json::from_slice(raw)?;
        ensure!(
            v.is_object(),
            Text(
                "Expected a settings object.",
                "설정 파일의 최상위 항목은 JSON 객체여야 합니다."
            )
        );
        let mut next = self.clone();
        if v.get("RegexCollection").is_some() {
            next.profiles = serde_json::from_value(v["RegexCollection"].clone())?;
            next.groups.clear();
        }
        if let Some(groups) = v.get("RegexGroups") {
            next.groups = serde_json::from_value(groups.clone())?;
        }
        let mut any = v.get("RegexCollection").is_some() || v.get("RegexGroups").is_some();
        for key in [
            "Notification",
            "NotificationSound",
            "StartOnTray",
            "TopMost",
            "AppBackgroundRequestedTheme",
            "Localization",
            "StartupTask",
            "McpPort",
            "McpEnabled",
        ] {
            if let Some(value) = v.get(key) {
                if key == "McpPort" {
                    next.port = serde_json::from_value(value.clone()).context(messages::PORT)?;
                } else {
                    next.setting(key, value)?;
                }
                any = true;
            }
        }
        ensure!(
            any,
            Text(
                "No supported settings in this file.",
                "이 파일에는 가져올 수 있는 설정이 없습니다."
            )
        );
        next.validate()?;
        Ok(next)
    }
    pub fn setting(&mut self, key: &str, value: &Value) -> Result<Value> {
        let boolean = || {
            value.as_bool().context(Text(
                "Expected a boolean.",
                "설정 값은 true 또는 false여야 합니다.",
            ))
        };
        let text = || {
            value
                .as_str()
                .context(Text("Expected text.", "설정 값은 문자열이어야 합니다."))
                .map(str::to_lowercase)
        };
        match key.to_ascii_lowercase().as_str() {
            "mcpenabled" => self.set_mcp(boolean()?),
            "mcpport" | "port" => {
                let n: u16 = serde_json::from_value(value.clone()).context(messages::PORT)?;
                ensure!(n > 0, messages::PORT);
                ensure!(
                    !self.mcp_enabled() || self.port == n,
                    Text(
                        "Turn MCP off before changing its port.",
                        "포트를 변경하려면 먼저 MCP 서버를 끄세요."
                    )
                );
                self.port = n;
            }
            "notification" | "enablenotification" => self.notification = boolean()?,
            "notificationsound" => self.notification_sound = boolean()?,
            "notificationmode" => {
                let mode = match text()?.as_str() {
                    "off" => NotificationMode::Off,
                    "silent" => NotificationMode::Silent,
                    "sound" => NotificationMode::Sound,
                    _ => bail!(Text(
                        "Invalid notification mode.",
                        "알림 방식이 올바르지 않습니다."
                    )),
                };
                self.set_notification_mode(mode);
                return Ok(json!(mode));
            }
            "startontray" | "enablestartontray" => self.start_on_tray = boolean()?,
            "topmost" | "enabletopmost" => self.top_most = boolean()?,
            "startuptask" | "enablestartuptask" => self.startup = boolean()?,
            "theme" | "appbackgroundrequestedtheme" => {
                self.theme = match text()?.as_str() {
                    "dark" => "Dark",
                    "light" => "Light",
                    "default" => "Default",
                    _ => bail!(Text("Invalid theme.", "올바르지 않은 테마입니다.")),
                }
                .into();
                return Ok(json!(self.theme));
            }
            "language" | "languagetag" | "localization" => {
                self.language = match text()?.as_str() {
                    "ko-kr" | "한국어" => "ko-KR",
                    "en-us" | "english" => "en-US",
                    _ => bail!(Text("Invalid language.", "언어 설정이 올바르지 않습니다.")),
                }
                .into();
                return Ok(json!(self.language));
            }
            _ => bail!("Unknown setting {key}"),
        }
        Ok(value.clone())
    }
    pub fn settings_dto(&self) -> Value {
        json!({"McpEnabled":self.mcp_enabled(),"McpPort":self.port,"McpEndpoint":format!("http://127.0.0.1:{}/mcp",self.port),
            "McpTextEndpoint":format!("http://127.0.0.1:{}/mcp/text",self.port),
            "Notification":self.notification,"NotificationSound":self.notification_sound,
            "NotificationMode":self.notification_mode(),
            "StartOnTray":self.start_on_tray,"TopMost":self.top_most,"Theme":self.theme,
            "Language":self.language,"StartupTaskSupported":cfg!(windows),"StartupTask":self.startup,
            "AvailableLanguages":[{"tag":"en-US","displayName":"English"},{"tag":"ko-KR","displayName":"한국어"}]})
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        self.save_with(path, crate::platform::replace)
    }
    fn save_with(
        &self,
        path: &Path,
        publish: impl FnOnce(&Path, &Path) -> std::io::Result<()>,
    ) -> Result<()> {
        self.validate()?;
        let dir = path.parent().context("Missing settings directory")?;
        fs::create_dir_all(dir)?;
        let temp = dir.join(format!(".delete-newline-{}.tmp", Uuid::new_v4()));
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        let result = (|| -> Result<()> {
            let mut w = BufWriter::new(file);
            serde_json::to_writer_pretty(&mut w, self)?;
            w.flush()?;
            w.get_ref().sync_all()?;
            drop(w);
            publish(&temp, path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_mcp_start_preserves_preference_and_allows_recovery() {
        let mut s = Settings {
            mcp_unavailable: true,
            ..Default::default()
        };
        assert!(!s.mcp_enabled());
        s.setting("Theme", &json!("Light")).unwrap();
        let saved = serde_json::to_value(&s).unwrap();
        assert_eq!(saved["McpEnabled"], true);
        assert!(
            serde_json::from_value::<Settings>(saved)
                .unwrap()
                .mcp_enabled()
        );
        s.setting("McpPort", &json!(39001)).unwrap();
        s.setting("McpEnabled", &json!(true)).unwrap();
        assert!(s.mcp_enabled());
        assert!(s.setting("McpPort", &json!(39002)).is_err());
        s.set_mcp(false);
        assert_eq!(serde_json::to_value(&s).unwrap()["McpEnabled"], false);
    }

    #[test]
    fn missing_theme_defaults_to_dark_and_user_choices_survive_reload() {
        let mut settings: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings.theme, "Dark");
        for choice in ["Light", "Default", "Dark"] {
            settings.setting("Theme", &json!(choice)).unwrap();
            let saved = serde_json::to_vec(&settings).unwrap();
            settings = serde_json::from_slice(&saved).unwrap();
            assert_eq!(settings.theme, choice);
        }
    }

    #[test]
    fn only_desktop_startup_upgrades_the_unmodified_400_preset_once() {
        for lang in ["en-US", "ko-KR"] {
            let mut old = Settings {
                language: lang.into(),
                ..Settings::default()
            };
            let mut preset = old.starter();
            preset.regex_chain.items[0].pattern = CR_LF.into();
            old.profiles = vec![Arc::new(Profile::new("Other")), Arc::new(preset)];
            old.language = if old.ko() { "en-US" } else { "ko-KR" }.into();
            let mut json = serde_json::to_value(old).unwrap();
            json.as_object_mut().unwrap().remove("StarterVersion");
            let bytes = serde_json::to_vec(&json).unwrap();
            let (reader, dirty) = Settings::decode(&bytes, false).unwrap();
            assert!(!dirty);
            assert_eq!(reader.profiles[1].rules()[0].pattern, CR_LF);
            let (mut desktop, dirty) = Settings::decode(&bytes, true).unwrap();
            assert!(dirty);
            assert_eq!(desktop.profiles[1].rules()[0].pattern, LINE_BREAKS);
            assert_eq!(desktop.profiles[0].regex_name, "Other");

            // An explicit edit back to the previous expression must stick.
            desktop.profiles = reader.profiles;
            let saved = serde_json::to_vec(&desktop).unwrap();
            let (reopened, dirty) = Settings::decode(&saved, true).unwrap();
            assert!(!dirty);
            assert_eq!(reopened.profiles[1].rules()[0].pattern, CR_LF);

            let file = std::env::temp_dir().join(Uuid::new_v4().to_string());
            fs::write(&file, bytes).unwrap();
            let imported = Settings::default().import(&file).unwrap();
            fs::remove_file(file).unwrap();
            let saved = serde_json::to_vec(&imported).unwrap();
            assert!(!Settings::decode(&saved, true).unwrap().1);
        }
    }

    #[test]
    fn starter_upgrade_leaves_edited_and_ambiguous_profiles_alone() {
        let mut original = Settings::first_run();
        original.starter_version = 0;
        Arc::make_mut(&mut original.profiles[0]).regex_chain.items[0].pattern = CR_LF.into();
        for edit in [
            (|p: &mut Profile| p.hotkey = Key::default()) as fn(&mut Profile),
            |p| p.regex_name.push('!'),
            |p| p.description.clear(),
            |p| p.group_id = Some(Uuid::new_v4()),
            |p| p.set_sample("A\nB"),
            |p| p.regex_chain.items[0].replacement.clear(),
            |p| p.regex_chain.items[0].pattern = "x".into(),
            |p| p.regex_chain.items.push(Rule::default()),
        ] {
            let mut s = original.clone();
            edit(Arc::make_mut(&mut s.profiles[0]));
            assert!(!s.upgrade_starter());
        }
        original.profiles.push(original.profiles[0].clone());
        assert!(!original.upgrade_starter());
    }

    #[test]
    fn only_a_new_desktop_catalog_gets_the_alt_f1_preset() {
        let file = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let (read_only, dirty) = Settings::load(&file, false).unwrap();
        assert!(read_only.profiles.is_empty() && !dirty && !file.exists());
        let (settings, dirty) = Settings::load(&file, true).unwrap();
        assert!(dirty);
        assert_eq!(settings.profiles.len(), 1);
        let preset = &settings.profiles[0];
        assert_eq!(preset.hotkey.display(), "Alt + F1");
        assert_eq!(preset.rules().len(), 1);
        assert_eq!(
            crate::engine::transform("가\r\n나\n\n다\r라".into(), preset.rules()).unwrap(),
            "가 나 다 라"
        );
        // Earlier settings files may omit the collection. Users can also
        // delete every profile or keep an empty chain bound to Alt+F1.
        for saved in [
            r#"{"McpEnabled":true}"#,
            r#"{"RegexCollection":[]}"#,
            r#"{"RegexCollection":null}"#,
        ] {
            fs::write(&file, saved).unwrap();
            assert!(Settings::load(&file, true).unwrap().0.profiles.is_empty());
        }
        fs::write(
            &file,
            r#"{"RegexCollection":[{"HotkeyName":"Custom","Hotkey":{"Modifiers":2,"Key":112}}]}"#,
        )
        .unwrap();
        let (edited, _) = Settings::load(&file, true).unwrap();
        assert_eq!(edited.profiles.len(), 1);
        assert_eq!(edited.profiles[0].regex_name, "Custom");
        assert!(edited.profiles[0].rules().is_empty());
        fs::remove_file(file).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn installer_cannot_replace_settings_created_during_setup() {
        let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let file = dir.join("Settings.json");
        let settings = Settings::first_run();
        settings
            .save_with(&file, |temp, path| {
                fs::write(path, b"{}")?;
                crate::platform::publish_new(temp, path)
            })
            .unwrap_err();
        assert!(!Settings::install_starter(&file).unwrap());
        assert_eq!(fs::read(&file).unwrap(), b"{}");
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn settings_roundtrip() {
        let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let file = dir.join("Settings.json");
        let (mut s, fresh) = Settings::load(&file, true).unwrap();
        assert!(fresh && s.mcp);
        assert_eq!(s.theme, "Dark");
        assert_eq!(s.profiles[0].hotkey.display(), "Alt + F1");
        s.language = "ko-KR".into();
        s.profiles.push(Arc::new(Profile::new("날짜")));
        s.profiles
            .push(Arc::new(Profile::new("2026-01-01T00:00:00Z")));
        s.upsert_group(None, "그룹 1", None).unwrap();
        let g = s.combine(&[0, 1]).unwrap();
        assert_eq!(s.name(Some(g)), Some("그룹 2"));
        assert!(s.combine(&[0, 2]).is_err());
        assert_eq!(s.groups.len(), 2);
        s.mcp = false;
        s.save(&file).unwrap();
        let (mut t, dirty) = Settings::load(&file, true).unwrap();
        assert!(!dirty && !t.mcp);
        assert_eq!(t.profiles[0].group_id, Some(g));
        t.dissolve(g).unwrap();
        assert!(t.profiles[0].group_id.is_none());
        assert_eq!(t.profiles[2].regex_name, "2026-01-01T00:00:00Z");
        t.profiles.clear();
        t.save(&file).unwrap();
        assert!(Settings::load(&file, true).unwrap().0.profiles.is_empty());
        fs::write(&file, b"{").unwrap();
        assert!(Settings::load(&file, true).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"{");
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn save_publishes_new_settings_while_a_cli_reader_keeps_the_old_snapshot() {
        use std::io::Read;

        let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let path = dir.join("Settings.json");
        let mut settings = Settings::default();
        settings.save(&path).unwrap();
        let before = fs::read(&path).unwrap();
        // Use the same Windows sharing flags as fs::read in Settings::load.
        let mut reader = fs::File::open(&path).unwrap();
        settings.theme = "Light".into();
        let saved = settings.save(&path);
        let mut snapshot = Vec::new();
        reader.read_to_end(&mut snapshot).unwrap();
        drop(reader);
        let current = Settings::load(&path, false).unwrap().0;
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();

        saved.unwrap();
        assert_eq!(snapshot, before);
        assert_eq!(current.theme, "Light");
    }

    #[cfg(windows)]
    #[test]
    fn save_respects_a_reader_that_denies_replacement_and_recovers_after_close() {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

        let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let path = dir.join("Settings.json");
        let mut settings = Settings::default();
        settings.save(&path).unwrap();
        let before = fs::read(&path).unwrap();
        let lock = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&path)
            .unwrap();
        settings.theme = "Light".into();
        let blocked = settings.save(&path);
        drop(lock);
        assert!(blocked.is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path, false).unwrap().0.theme, "Light");
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap(); // No abandoned temporary files.
    }

    #[test]
    fn notification_mode_updates_both_flags_and_rejects_invalid_values_atomically() {
        let mut s = Settings::default();
        assert_eq!(s.notification_mode(), NotificationMode::Silent);
        for (name, visible, sound) in [
            ("Sound", true, true),
            ("Off", false, false),
            ("Silent", true, false),
        ] {
            assert_eq!(s.setting("NotificationMode", &json!(name)).unwrap(), name);
            let saved = serde_json::to_value(&s).unwrap();
            assert!(saved.get("NotificationMode").is_none());
            assert_eq!(saved["Notification"], visible);
            assert_eq!(saved["NotificationSound"], sound);
            let restored: Settings = serde_json::from_value(saved).unwrap();
            assert_eq!(restored.settings_dto()["NotificationMode"], name);
        }
        for invalid in [json!("on"), json!(true), Value::Null] {
            assert!(s.setting("NotificationMode", &invalid).is_err());
            assert_eq!(s.notification_mode(), NotificationMode::Silent);
        }
    }

    #[test]
    fn legacy_disabled_notifications_retain_sound_without_enabling_it() {
        let mut s: Settings =
            serde_json::from_str(r#"{"Notification":false,"NotificationSound":true}"#).unwrap();
        assert_eq!(s.notification_mode(), NotificationMode::Off);
        assert!(s.notification_sound);
        s.setting("Notification", &json!(true)).unwrap();
        assert_eq!(s.notification_mode(), NotificationMode::Sound);
        s.setting("NotificationSound", &json!(false)).unwrap();
        assert_eq!(s.notification_mode(), NotificationMode::Silent);
    }

    #[test]
    fn notification_sound_is_independent_and_old_files_keep_the_preference() {
        let file = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let old = br#"{"Notification":true,"McpEnabled":true}"#;
        let (mut settings, dirty) = Settings::decode(old, true).unwrap();
        assert!(!dirty && settings.notification && !settings.notification_sound);
        settings.setting("NotificationSound", &json!(true)).unwrap();
        settings.save(&file).unwrap();
        let (saved, dirty) = Settings::load(&file, true).unwrap();
        assert!(!dirty && saved.notification && saved.notification_sound);
        assert!(
            Settings::default()
                .import(&file)
                .unwrap()
                .notification_sound
        );
        fs::write(&file, old).unwrap();
        assert!(saved.import(&file).unwrap().notification_sound);
        fs::remove_file(file).unwrap();
    }

    #[test]
    fn import_rejects_duplicates_and_partial_updates() {
        let file = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let s = Settings::default();
        for bad in [
            r#"{"McpPort":1234,"McpPort":1235}"#,
            r#"{"Notification":false,"McpPort":0}"#,
            r#"{"Notification":false,"NotificationSound":"false"}"#,
            r#"{"RegexCollection":[null]}"#,
            r#"{"RegexGroups":[{"Id":"00000000-0000-0000-0000-000000000000","Name":"x"}]}"#,
        ] {
            fs::write(&file, bad).unwrap();
            assert!(s.import(&file).is_err());
            assert!(s.notification);
        }
        fs::write(&file, r#"{"RegexCollection":null,"McpEnabled":false}"#).unwrap();
        let (loaded, dirty) = Settings::load(&file, true).unwrap();
        assert!(!dirty && !loaded.mcp && loaded.profiles.is_empty());
        fs::write(
            &file,
            r#"{"McpPort":41234,"Notification":false,"Localization":"ko-KR"}"#,
        )
        .unwrap();
        let imported = s.import(&file).unwrap();
        assert!(imported.ko() && !imported.notification && imported.port == 41234);
        fs::remove_file(file).unwrap();
    }
    #[test]
    fn line_endings() {
        for (text, n) in [("a\rb", 2), ("a\nb", 1), ("a\r\nb", 0)] {
            assert_eq!(detect(text, false), n);
            assert_eq!(normalize("a\nb", n), text)
        }
        assert_eq!(detect("a\rb", true), 0);
    }
    #[test]
    fn invalid_references_and_reserved_keys() {
        let mut s = Settings::default();
        let mut p = Profile::new("x");
        p.group_id = Some(Uuid::new_v4());
        assert!(s.put(None, p.clone()).is_err());
        p.group_id = None;
        p.hotkey = Key {
            modifiers: 1,
            key: 67,
        };
        assert!(s.put(None, p).is_err());
        assert!(s.profiles.is_empty());
    }
    #[test]
    fn port_policy() {
        let mut s = Settings::default();
        assert!(s.setting("McpPort", &json!(80)).is_err());
        s.setting("McpEnabled", &json!(false)).unwrap();
        for x in [
            json!(0),
            json!(-1),
            json!(65536),
            json!(5.5),
            json!("39333"),
        ] {
            assert!(s.setting("McpPort", &x).is_err());
        }
    }
}
