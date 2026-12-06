use std::collections::BTreeSet;

#[derive(Default)]
pub struct Selection {
    pub ids: BTreeSet<u64>,
    pub anchor: Option<u64>,
}

impl Selection {
    pub fn single(&mut self, id: u64) {
        self.ids.clear();
        self.ids.insert(id);
        self.anchor = Some(id);
    }

    pub fn select(&mut self, visible: &[u64], id: u64, ctrl: bool, shift: bool) {
        if shift
            && let (Some(a), Some(b)) = (
                visible.iter().position(|&v| Some(v) == self.anchor),
                visible.iter().position(|&v| v == id),
            )
        {
            if !ctrl {
                self.ids.clear();
            }
            self.ids.extend(&visible[a.min(b)..=a.max(b)]);
        } else if ctrl {
            if !self.ids.remove(&id) {
                self.ids.insert(id);
            }
            self.anchor = Some(id);
        } else {
            self.single(id);
        }
    }
}

pub fn matches_name(name: &str, query: &str) -> bool {
    let q = query.trim();
    q.is_empty() || name.to_lowercase().contains(&q.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn range_only_selects_visible_profiles() {
        let mut s = Selection::default();
        s.single(9);
        s.select(&[1, 3, 7, 9], 3, false, true);
        assert_eq!(s.ids, BTreeSet::from([3, 7, 9]));
        s.select(&[1, 3, 7, 9], 7, true, false);
        assert_eq!(s.ids, BTreeSet::from([3, 9]));
        s.select(&[1, 3, 9], 1, false, true);
        assert_eq!(s.ids, BTreeSet::from([1]));
    }
    #[test]
    fn live_filter_trims_and_ignores_case() {
        assert!(matches_name("PDF 줄바꿈", " pdF "));
        assert!(matches_name("줄바꿈", "바꿈"));
        assert!(matches_name("", "  "));
        assert!(!matches_name("AA", "AB"));
    }
}
