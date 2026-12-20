use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{self, BufRead, Write};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Default)]
pub struct Rule {
    pub pattern: String,
    pub replacement: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Default)]
pub struct Profile {
    pub id: u64,
    #[serde(rename = "previousId", default)]
    pub previous_id: Option<u64>,
    pub group: Option<String>,
    #[serde(rename = "name", alias = "regexName")]
    pub regex_name: String,
    #[serde(rename = "note", alias = "description")]
    pub description: String,
    pub input: String,
    pub shortcut: String,
    pub failed: bool,
    pub rules: Vec<Rule>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Group {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub slot: usize,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub ko: bool,
    pub theme: String,
    pub top: bool,
    pub tray: bool,
    pub startup: bool,
    pub notification_mode: String,
    pub mcp: bool,
    pub port: u16,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Response {
    Selection {
        request: u64,
    },
    State {
        profiles: Vec<Profile>,
        #[serde(default)]
        groups: Vec<Group>,
        settings: Settings,
        focus: Option<u64>,
    },
    Metadata {
        id: u64,
    },
    GroupSaved {
        group: String,
    },
    Saved {
        id: u64,
        seq: u64,
    },
    Preview {
        id: u64,
        seq: u64,
        output: Option<String>,
        error: Option<String>,
    },
    Error {
        message: String,
        seq: Option<u64>,
    },
    Info {
        message: String,
    },
    #[serde(skip)]
    Invalid,
    Shutdown,
    Closed,
    Activate,
}

pub type Sender = std::sync::mpsc::Sender<Value>;

// Anonymous, inherited pipes. Neither opening the editor nor typing starts
// an HTTP listener. Blocking I/O stays off GPUI's event thread.
pub fn connect() -> (Sender, async_channel::Receiver<Response>) {
    let (tx, rx) = std::sync::mpsc::channel::<Value>();
    let (events, inbox) = async_channel::bounded(16);
    std::thread::spawn(move || {
        let stdout = io::stdout();
        let mut out = stdout.lock();
        for message in rx {
            if serde_json::to_writer(&mut out, &message).is_err()
                || out.write_all(b"\n").and_then(|_| out.flush()).is_err()
            {
                break;
            }
        }
    });
    std::thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            let response = serde_json::from_str(&line).unwrap_or(Response::Invalid);
            if events.send_blocking(response).is_err() {
                break;
            }
        }
    });
    (tx, inbox)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn state_preserves_literal_regex_and_unicode() {
        let json = r#"{"kind":"state","settings":{"ko":true,"theme":"Dark","top":false,"tray":false,"startup":false,"notificationMode":"Silent","mcp":false,"port":39333},"profiles":[{"id":7,"name":"줄바꿈","note":"","input":"A\nB","shortcut":"Alt + F1","failed":false,"rules":[{"pattern":"[\\r\\n]+","replacement":" "}]}]}"#;
        let Response::State {
            profiles, settings, ..
        } = serde_json::from_str(json).unwrap()
        else {
            panic!()
        };
        assert!(settings.ko);
        assert_eq!(settings.notification_mode, "Silent");
        assert_eq!(profiles[0].rules[0].pattern, r"[\r\n]+");
        assert_eq!(profiles[0].input, "A\nB");
    }
}
