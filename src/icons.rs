//! Only the three verified Lucide SVGs are embedded. GPUI rasterizes them
//! at the display scale and caches the result in its normal SVG atlas.
use gpui::{AssetSource, Result, SharedString};
use std::borrow::Cow;

pub const SETTINGS: &str = "lucide/settings.svg";
pub const ADD: &str = "lucide/plus.svg";
pub const COPY: &str = "lucide/copy.svg";

pub struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let data: &'static [u8] = match path {
            SETTINGS => include_bytes!("icons/lucide/settings.svg"),
            ADD => include_bytes!("icons/lucide/plus.svg"),
            COPY => include_bytes!("icons/lucide/copy.svg"),
            _ => return Ok(None),
        };
        Ok(Some(Cow::Borrowed(data)))
    }

    fn list(&self, prefix: &str) -> Result<Vec<SharedString>> {
        Ok([SETTINGS, ADD, COPY]
            .into_iter()
            .filter(|key| key.starts_with(prefix))
            .map(SharedString::from)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_three_local_svg_assets_are_available() {
        let icons = Icons.list("lucide/").unwrap();
        assert_eq!(icons.len(), 3);
        for key in icons {
            let bytes = Icons.load(&key).unwrap().unwrap();
            assert!(matches!(bytes, Cow::Borrowed(_)));
            let svg = std::str::from_utf8(&bytes).unwrap();
            assert!(svg.contains("viewBox=\"0 0 24 24\""));
            assert!(svg.contains("stroke=\"currentColor\""));
            assert!(svg.contains("stroke-linecap=\"round\""));
            assert!(svg.contains("stroke-linejoin=\"round\""));
            assert!(svg.contains("<path "));
            assert!(!svg.contains("href") && !svg.contains("script"));
        }
        assert!(Icons.load("../unknown").unwrap().is_none());
    }
}
