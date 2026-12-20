//! Desktop notifications belong to Windows. The editor keeps its own inline
//! validation and recovery controls. No additional window or timer is needed.
use crate::{data::NotificationMode, os};
use windows::{
    Data::Xml::Dom::XmlDocument,
    UI::Notifications::{ToastNotification, ToastNotificationManager},
    core::{HSTRING, Result, h},
};

// This is the AppUserModelID of the MSI Start menu shortcut. A Store build
// instead uses its package identity, including the installed publisher ID.
const MSI_ID: &HSTRING = h!("CypSoft.DeleteNewline");

pub enum Notice<'a> {
    App(&'a str),
    Shortcut { title: &'a str, detail: &'a str },
}

fn text(raw: &str) -> HSTRING {
    // Profile names can come from imports or MCP. Keep payloads bounded and
    // avoid XML-invalid code points, even if the name contains embedded NULs.
    let clean: String = raw
        .chars()
        .take(256)
        .map(|ch| match ch {
            '\0'..='\x1f' | '\u{fffe}' | '\u{ffff}' => ' ',
            _ => ch,
        })
        .collect();
    clean.into()
}

impl Notice<'_> {
    fn build(&self, mode: NotificationMode) -> Result<ToastNotification> {
        let (title, detail) = match *self {
            Self::App(message) => ("Delete Newline", message),
            Self::Shortcut { title, detail } => (title, detail),
        };
        let xml = XmlDocument::new()?;
        xml.LoadXml(h!(r#"<toast><visual><binding template="ToastGeneric"><text/><text/></binding></visual></toast>"#))?;
        let lines = xml.GetElementsByTagName(h!("text"))?;
        // Write literal text, never interpolate user data into the markup.
        lines.Item(0)?.SetInnerText(&text(title))?;
        lines.Item(1)?.SetInnerText(&text(detail))?;
        // Critical app warnings still appear in Off mode, always silently.
        if mode != NotificationMode::Sound {
            let audio = xml.CreateElement(h!("audio"))?;
            audio.SetAttribute(h!("silent"), h!("true"))?;
            xml.DocumentElement()?.AppendChild(&audio)?;
        }
        let toast = ToastNotification::CreateToastNotification(&xml)?;
        if matches!(self, Self::Shortcut { .. }) {
            // Repeated shortcuts replace the previous result, not app warnings.
            toast.SetTag(h!("shortcut"))?;
        }
        Ok(toast)
    }

    pub fn show(&self, mode: NotificationMode) -> Result<()> {
        let notifier = if os::packaged() {
            ToastNotificationManager::CreateToastNotifier()?
        } else {
            ToastNotificationManager::CreateToastNotifierWithId(MSI_ID)?
        };
        // A new MSI identity can return ERROR_NOT_FOUND from Setting() until
        // the first Show(). Windows applies the user's policy during delivery.
        notifier.Show(&self.build(mode)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};

    #[test]
    fn installed_shortcut_registers_the_notifier_identity() {
        let wix = include_str!("../../packaging/Installer.wxs");
        assert!(wix.contains(&format!(
            r#"Key="System.AppUserModel.ID" Value="{}""#,
            MSI_ID.to_string_lossy()
        )));
    }

    #[test]
    fn native_notifications_keep_user_text_literal_and_only_tag_shortcuts() -> Result<()> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        let result = (|| {
            let title = "변환했습니다";
            let detail = "A & B </text><audio/> 😀\0 · Alt+F1";
            let shortcut = Notice::Shortcut { title, detail };
            let toast = shortcut.build(NotificationMode::Sound)?;
            let xml = toast.Content()?;
            let lines = xml.GetElementsByTagName(h!("text"))?;
            assert_eq!(lines.Length()?, 2);
            assert_eq!(lines.Item(0)?.InnerText()?.to_string_lossy(), title);
            assert_eq!(
                lines.Item(1)?.InnerText()?.to_string_lossy(),
                detail.replace('\0', " ")
            );
            assert_eq!(xml.GetElementsByTagName(h!("audio"))?.Length()?, 0);
            assert_eq!(toast.Tag()?.to_string_lossy(), "shortcut");
            let warning = Notice::App("Problem");
            assert!(warning.build(NotificationMode::Sound)?.Tag()?.is_empty());
            for (notice, mode) in [
                (&shortcut, NotificationMode::Silent),
                (&warning, NotificationMode::Silent),
                (&warning, NotificationMode::Off),
            ] {
                let muted = notice.build(mode)?;
                let xml = muted.Content()?;
                assert_eq!(xml.GetElementsByTagName(h!("text"))?.Length()?, 2);
                assert_eq!(xml.GetElementsByTagName(h!("audio"))?.Length()?, 1);
                assert_eq!(
                    xml.SelectNodes(h!("/toast/audio[@silent='true']"))?
                        .Length()?,
                    1
                );
            }
            assert_eq!(
                text(&"😀".repeat(4096)).to_string_lossy().chars().count(),
                256
            );
            Ok(())
        })();
        unsafe { RoUninitialize() };
        result
    }
}
