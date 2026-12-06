use crate::protocol::{Group, Profile};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardId {
    Profile(u64),
    Group(String),
}

#[derive(Default)]
pub struct Selection {
    pub ids: BTreeSet<u64>,
    pub groups: BTreeSet<String>,
    anchor: Option<CardId>,
}

impl Selection {
    pub fn len(&self) -> usize {
        self.ids.len() + self.groups.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty() && self.groups.is_empty()
    }

    pub fn single(&mut self, id: u64) {
        self.select(&[], CardId::Profile(id), false, false);
    }

    fn include(&mut self, item: &CardId) {
        match item {
            CardId::Profile(id) => {
                self.ids.insert(*id);
            }
            CardId::Group(id) => {
                self.groups.insert(id.clone());
            }
        }
    }

    pub fn select(&mut self, visible: &[CardId], id: CardId, ctrl: bool, shift: bool) {
        if !ctrl {
            self.ids.clear();
            self.groups.clear();
        }
        if shift
            && let Some(anchor) = &self.anchor
            && let (Some(a), Some(b)) = (
                visible.iter().position(|v| v == anchor),
                visible.iter().position(|v| v == &id),
            )
        {
            for item in &visible[a.min(b)..=a.max(b)] {
                self.include(item);
            }
            return;
        }
        let toggled_off = ctrl
            && !shift
            && match &id {
                CardId::Profile(p) => self.ids.remove(p),
                CardId::Group(g) => self.groups.remove(g),
            };
        if !toggled_off {
            self.include(&id);
        }
        self.anchor = Some(id);
    }

    pub fn retain_visible(&mut self, profiles: &[Profile], groups: &[Group], open: Option<&str>) {
        self.ids.retain(|id| {
            profiles
                .iter()
                .any(|p| p.id == *id && p.group.as_deref() == open)
        });
        self.groups
            .retain(|id| open.is_none() && groups.iter().any(|g| &g.id == id));
    }

    // Capture exactly what the confirmation covers, including all members of
    // collapsed groups. The host checks the snapshot before deleting anything.
    pub fn deletion_ids(&self, profiles: &[Profile]) -> Vec<u64> {
        let mut ids: Vec<_> = self.ids.iter().copied().collect();
        if !self.groups.is_empty() {
            ids.extend(
                profiles
                    .iter()
                    .filter(|p| p.group.as_ref().is_some_and(|g| self.groups.contains(g)))
                    .map(|p| p.id),
            );
        }
        ids
    }

    pub fn drag_selection(&self) -> Option<Arc<[u64]>> {
        (self.groups.is_empty() && self.ids.len() > 1).then(|| self.ids.iter().copied().collect())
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

pub fn stack_mcp_controls(width: f32) -> bool {
    width < 770.
}

pub enum Tile<'a> {
    Single(&'a Profile),
    Folder(&'a Group, Vec<&'a Profile>),
}

impl Tile<'_> {
    pub fn id(&self) -> CardId {
        match self {
            Self::Single(p) => CardId::Profile(p.id),
            Self::Folder(g, _) => CardId::Group(g.id.clone()),
        }
    }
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
        let order = [1, 3, 7, 9].map(CardId::Profile);
        s.select(&order, CardId::Profile(3), false, true);
        let selection = s.drag_selection();
        let drag = ProfileDrag::new(7, &selection);
        assert_eq!(drag.ids(), &[3, 7, 9]);
        assert_eq!(ProfileDrag::new(1, &selection).ids(), &[1]);
        s.select(&order, CardId::Profile(7), true, false);
        assert_eq!(s.ids, BTreeSet::from([3, 9]));
        s.select(
            &[1, 3, 9].map(CardId::Profile),
            CardId::Profile(1),
            false,
            true,
        );
        assert_eq!(s.ids, BTreeSet::from([1]));
        assert_eq!(drag.ids(), &[3, 7, 9]);
    }
    #[test]
    fn range_selection_uses_display_order_and_counts_collapsed_groups_once() {
        let groups = ["a", "empty", "b"].map(|id| Group {
            id: id.into(),
            name: id.into(),
        });
        let profiles = [
            profile(7, None),
            profile(3, Some("b")),
            profile(1, None),
            profile(4, Some("a")),
            profile(6, Some("b")),
            profile(2, None),
        ];
        let visible: Vec<_> = tiles(&profiles, &groups, None)
            .iter()
            .map(Tile::id)
            .collect();
        let group = |g: &str| CardId::Group(g.into());
        let mut selection = Selection::default();
        selection.select(&visible, group("a"), true, false);
        selection.select(&visible, CardId::Profile(7), false, true);
        assert_eq!(selection.len(), 4);
        assert_eq!(selection.ids, BTreeSet::from([1, 7]));
        assert_eq!(selection.groups, BTreeSet::from(["a".into(), "b".into()]));
        assert!(selection.drag_selection().is_none());
        selection.select(&visible, group("empty"), true, true);
        assert_eq!(selection.len(), 6);
        selection.select(&visible, group("b"), true, false);
        assert!(!selection.groups.contains("b"));
        let mut ids = selection.deletion_ids(&profiles);
        ids.sort_unstable();
        assert_eq!(ids, [1, 2, 4, 7]);
        selection.single(7);
        assert!(selection.groups.is_empty());
        assert_eq!(selection.deletion_ids(&profiles), [7]);
    }

    #[test]
    fn group_member_selection_excludes_other_groups_and_ungrouped_profiles() {
        let profiles = [
            profile(8, Some("a")),
            profile(1, None),
            profile(2, Some("b")),
            profile(3, Some("a")),
            profile(9, Some("b")),
            profile(7, Some("a")),
            profile(4, Some("a")),
        ];
        let order: Vec<_> = tiles(&profiles, &[], Some("a"))
            .iter()
            .map(Tile::id)
            .collect();
        let mut selection = Selection::default();
        selection.single(8);
        selection.select(&order, CardId::Profile(7), false, true);
        assert_eq!(selection.ids, BTreeSet::from([3, 7, 8]));
        selection.select(&order, CardId::Profile(3), true, false);
        assert_eq!(selection.ids, BTreeSet::from([7, 8]));
        selection.select(&order, CardId::Profile(4), true, true);
        assert_eq!(selection.deletion_ids(&profiles), [3, 4, 7, 8]);
        assert!(selection.groups.is_empty());
    }

    #[test]
    fn refresh_drops_missing_groups_and_hidden_selection() {
        let mut selection = Selection::default();
        selection.single(2);
        selection.select(&[], CardId::Group("gone".into()), true, false);
        selection.retain_visible(&[profile(2, Some("other"))], &[], None);
        assert!(selection.is_empty());
        selection.select(&[CardId::Profile(1)], CardId::Profile(1), false, true);
        assert_eq!(selection.ids, BTreeSet::from([1]));
    }

    #[test]
    fn narrow_mcp_card_keeps_controls_on_the_title_row() {
        assert!(stack_mcp_controls(720.));
        assert!(stack_mcp_controls(769.));
        assert!(!stack_mcp_controls(770.));
        assert!(!stack_mcp_controls(810.));
        assert!(!stack_mcp_controls(1060.));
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
