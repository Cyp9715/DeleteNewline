//! Windows subprocess and pipes for the on-demand GPUI editor.
use crate::{
    desktop::{Bus, Event},
    latest::Latest,
    os,
};
use anyhow::{Context, Result};
use delete_newline_core::{
    data::{Profile, Settings},
    editor::{Outgoing, state_message},
    engine,
    keys::Key,
    messages,
};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    sync::{
        Arc,
        mpsc::{self, Sender},
    },
    thread,
};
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
    pub fn pid(&self) -> u32 {
        self.pid
    }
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
