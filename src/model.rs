use crate::protocol::{Group, Profile};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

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

    pub fn drag_selection(&self) -> Option<Arc<[u64]>> {
        (self.ids.len() > 1).then(|| self.ids.iter().copied().collect())
    }
}

// Share a single snapshot across all selected cards, including during a
// concurrent catalog refresh. A single-profile drag needs no allocation.
#[derive(Clone)]
pub struct ProfileDrag {
    pub source: u64,
    selection: Option<Arc<[u64]>>,
}

impl ProfileDrag {
    pub fn new(source: u64, selected: &Option<Arc<[u64]>>) -> Self {
        let selection = selected
            .as_ref()
            .filter(|ids| ids.binary_search(&source).is_ok())
            .cloned();
        Self { source, selection }
    }
    pub fn ids(&self) -> &[u64] {
        self.selection
            .as_deref()
            .unwrap_or_else(|| std::slice::from_ref(&self.source))
    }
}

pub const CARD_GAP: f32 = 12.;
pub const COMPACT: f32 = 620.;

pub fn content_width(viewport: f32, limit: f32) -> f32 {
    let gutters = if viewport < COMPACT { 28. } else { 44. };
    (viewport - gutters).clamp(1., limit)
}

// Use logical pixels and reserve the fractional remainder. Rounding up at
// non-integer Windows display scales must not wrap just the last tile.
pub fn card_width(content: f32) -> f32 {
    let columns = ((content + CARD_GAP) / (260. + CARD_GAP)).floor().max(1.);
    ((content + CARD_GAP) / columns - CARD_GAP).floor()
}

pub enum Tile<'a> {
    Single(&'a Profile),
    Folder(&'a Group, Vec<&'a Profile>),
}

// A group occupies the slot of its first member. The global profile order
// and therefore MCP indices do not change merely because a group was made.
pub fn tiles<'a>(
    profiles: &'a [Profile],
    groups: &'a [Group],
    open: Option<&str>,
) -> Vec<Tile<'a>> {
    if open.is_some() || groups.is_empty() {
        return profiles
            .iter()
            .filter(|p| p.group.as_deref() == open)
            .map(Tile::Single)
            .collect();
    }
    let mut catalog: HashMap<_, _> = groups
        .iter()
        .map(|g| (g.id.as_str(), (g, None::<usize>)))
        .collect();
    let mut result = Vec::new();
    for profile in profiles {
        if let Some((group, slot)) = profile.group.as_deref().and_then(|id| catalog.get_mut(id)) {
            let index = *slot.get_or_insert_with(|| {
                result.push(Tile::Folder(group, Vec::new()));
                result.len() - 1
            });
            if let Tile::Folder(_, members) = &mut result[index] {
                members.push(profile);
            }
        } else {
            result.push(Tile::Single(profile));
        }
    }
    for group in groups {
        if catalog[group.id.as_str()].1.is_none() {
            result.push(Tile::Folder(group, Vec::new()));
        }
    }
    result
}

// Reorder only the visible scope, retaining all other global slots. If any
// selected card was edited or removed by MCP, discard the entire stale drop.
pub fn reorder(
    profiles: &[Profile],
    scope: Option<&str>,
    moving: &[u64],
    anchor: u64,
    after: bool,
) -> Option<Vec<u64>> {
    if moving.is_empty() || moving.contains(&anchor) {
        return None;
    }
    let selected: BTreeSet<u64> = moving.iter().copied().collect();
    let in_scope = |p: &&Profile| p.group.as_deref() == scope;
    let (block, mut rest): (Vec<_>, Vec<_>) = profiles
        .iter()
        .filter(in_scope)
        .map(|p| p.id)
        .partition(|id| selected.contains(id));
    if block.len() != moving.len() {
        return None;
    }
    let at = rest.iter().position(|id| *id == anchor)? + usize::from(after);
    rest.splice(at..at, block);
    let mut order = rest.into_iter();
    let updated: Vec<_> = profiles
        .iter()
        .map(|p| {
            if in_scope(&p) {
                order.next().unwrap()
            } else {
                p.id
            }
        })
        .collect();
    (updated.iter().copied().ne(profiles.iter().map(|p| p.id))).then_some(updated)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn profile(id: u64, group: Option<&str>) -> Profile {
        Profile {
            id,
            group: group.map(str::to_owned),
            ..Default::default()
        }
    }
    #[test]
    fn selection_survives_a_drag_and_only_contains_visible_members() {
        let mut s = Selection::default();
        s.single(9);
        s.select(&[1, 3, 7, 9], 3, false, true);
        let selection = s.drag_selection();
        let drag = ProfileDrag::new(7, &selection);
        assert_eq!(drag.ids(), &[3, 7, 9]);
        assert_eq!(ProfileDrag::new(1, &selection).ids(), &[1]);
        s.select(&[1, 3, 7, 9], 7, true, false);
        assert_eq!(s.ids, BTreeSet::from([3, 9]));
        s.select(&[1, 3, 9], 1, false, true);
        assert_eq!(s.ids, BTreeSet::from([1]));
        assert_eq!(drag.ids(), &[3, 7, 9]);
    }
    #[test]
    fn cards_fit_without_sidebar_at_every_supported_width() {
        for viewport in 460..=2500 {
            for fraction in [0., 0.25, 0.5, 0.75] {
                let usable = content_width(viewport as f32 + fraction, 1140.);
                let width = card_width(usable);
                let columns = ((usable + CARD_GAP) / (width + CARD_GAP)).floor();
                let rest = usable - (columns * width + (columns - 1.) * CARD_GAP);
                assert!((260.0..532.0).contains(&width));
                assert!(rest >= 0. && rest < columns);
            }
        }
    }
    #[test]
    fn compact_layout_keeps_the_port_and_toggles_visible() {
        let narrow = content_width(480., 720.);
        assert!(narrow < COMPACT);
        assert!(narrow - 36. > 120. + 104. + 40. + 2. * 12.);
        assert!(content_width(920., 720.) >= COMPACT);
    }
    #[test]
    fn collapsed_groups_appear_once_and_empty_agent_groups_are_drop_targets() {
        let groups = [
            Group {
                id: "a".into(),
                name: "그룹 1".into(),
            },
            Group {
                id: "b".into(),
                name: "Empty".into(),
            },
        ];
        let profiles = [
            profile(8, Some("a")),
            profile(2, None),
            profile(1, Some("a")),
        ];
        let root = tiles(&profiles, &groups, None);
        assert!(
            matches!(root.as_slice(),[Tile::Folder(g,items),Tile::Single(p),Tile::Folder(_,empty)]
            if g.id=="a" && items.len()==2 && p.id==2 && empty.is_empty())
        );
        assert!(
            matches!(tiles(&profiles,&groups,Some("a")).as_slice(),[Tile::Single(a),Tile::Single(b)] if (a.id,b.id)==(8,1))
        );
    }
    #[test]
    fn reordering_keeps_hidden_indices_and_the_original_order_of_a_selection() {
        let p = [
            profile(9, None),
            profile(4, Some("a")),
            profile(2, None),
            profile(6, Some("a")),
            profile(1, None),
        ];
        assert_eq!(
            reorder(&p, None, &[2, 9], 1, true),
            Some(vec![1, 4, 9, 6, 2])
        );
        assert_eq!(
            reorder(&p, Some("a"), &[6], 4, false),
            Some(vec![9, 6, 2, 4, 1])
        );
        assert!(reorder(&p, None, &[9, 99], 2, true).is_none());
        assert!(reorder(&p, None, &[9], 9, true).is_none());
        assert!(reorder(&p, None, &[9], 4, true).is_none());
    }
}
