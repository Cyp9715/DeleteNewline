//! Only the three verified Phosphor paths are embedded. GPUI rasterizes them
//! at the display scale and caches the result in its normal SVG atlas.
use gpui::{AssetSource, Result, SharedString};
use std::borrow::Cow;

pub const SETTINGS: &str = "phosphor/gear-six.svg";
pub const ADD: &str = "phosphor/plus.svg";
pub const COPY: &str = "phosphor/copy.svg";

pub struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let data: &'static [u8] = match path {
            SETTINGS => include_bytes!("icons/phosphor/gear-six.svg"),
            ADD => include_bytes!("icons/phosphor/plus.svg"),
            COPY => include_bytes!("icons/phosphor/copy.svg"),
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
        let icons = Icons.list("phosphor/").unwrap();
        assert_eq!(icons.len(), 3);
        for key in icons {
            let bytes = Icons.load(&key).unwrap().unwrap();
            assert!(matches!(bytes, Cow::Borrowed(_)));
            let svg = std::str::from_utf8(&bytes).unwrap();
            assert!(svg.contains("viewBox=\"0 0 256 256\""));
            assert_eq!(svg.matches("<path ").count(), 1);
            assert!(!svg.contains("href") && !svg.contains("script"));
        }
        assert!(Icons.load("../unknown").unwrap().is_none());
    }
}
