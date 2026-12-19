use crate::protocol::{Group, Profile};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

#[derive(Debug, PartialEq)]
pub enum ProfileChange {
    Unchanged,
    Updated(u64, Option<String>),
    Removed,
}

// The position and name can both be reused. A replacement token is the
// only way to follow the same profile after a remote change.
pub fn profile_change(profiles: &[Profile], id: u64) -> ProfileChange {
    for p in profiles {
        if p.id == id {
            return ProfileChange::Unchanged;
        }
        if p.previous_id == Some(id) {
            return ProfileChange::Updated(p.id, p.group.clone());
        }
    }
    ProfileChange::Removed
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(untagged)]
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

    pub fn retain_visible(
        &mut self,
        profiles: &[Profile],
        groups: &[Group],
        open: Option<&str>,
        search: &NameFilter,
    ) {
        self.ids.retain(|id| {
            profiles
                .iter()
                .any(|p| p.id == *id && p.group.as_deref() == open && search.matches(&p.regex_name))
        });
        self.groups.retain(|id| {
            open.is_none()
                && groups.iter().any(|g| {
                    &g.id == id
                        && search.matches_folder(
                            g,
                            profiles.iter().filter(|p| p.group.as_ref() == Some(id)),
                        )
                })
        });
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

    pub fn drag_selection(&self) -> Option<Arc<[CardId]>> {
        (self.len() > 1).then(|| {
            // Both sets are sorted, with Profile before Group in CardId.
            self.ids
                .iter()
                .copied()
                .map(CardId::Profile)
                .chain(self.groups.iter().cloned().map(CardId::Group))
                .collect()
        })
    }
}

// All selected cards share one immutable snapshot for the drag. An ordinary
// single-card drag needs no selection allocation.
#[derive(Clone)]
pub struct CardDrag {
    source: CardId,
    index: usize,
    selection: Option<Arc<[CardId]>>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum DropAction {
    Join,
    Insert { after: bool },
}

#[derive(Debug, PartialEq, Eq)]
pub enum DropZone {
    Before,
    Center,
    After,
}

impl DropZone {
    pub fn at(x: f32, y: f32, width: f32, height: f32) -> Self {
        // Each outer fifth reorders. The middle three fifths can group.
        let edge = width / 5.;
        if x < edge || (x < width - edge && y < 0.) {
            Self::Before
        } else if x >= width - edge || y >= height {
            Self::After
        } else {
            Self::Center
        }
    }
}

// Logical pixels per second, proportional to distance into the edge.
pub fn edge_speed(y: f32, height: f32) -> f32 {
    const EDGE: f32 = 38.;
    let top = (EDGE - y).clamp(0., EDGE);
    let bottom = (EDGE - (height - y)).clamp(0., EDGE);
    (top - bottom) * 16.
}

impl CardDrag {
    pub fn new(source: CardId, index: usize, selected: &Option<Arc<[CardId]>>) -> Self {
        let selection = selected
            .as_ref()
            .filter(|ids| ids.binary_search(&source).is_ok())
            .cloned();
        Self {
            source,
            index,
            selection,
        }
    }

    pub fn cards(&self) -> &[CardId] {
        self.selection
            .as_deref()
            .unwrap_or_else(|| std::slice::from_ref(&self.source))
    }

    pub fn profiles(&self) -> Option<Vec<u64>> {
        self.cards()
            .iter()
            .map(|card| match card {
                CardId::Profile(id) => Some(*id),
                CardId::Group(_) => None,
            })
            .collect()
    }

    // Both the indicator and the actual drop use this exact decision.
    pub fn action(
        &self,
        target: &CardId,
        index: usize,
        inside: bool,
        zone: DropZone,
    ) -> Option<DropAction> {
        if self.cards().binary_search(target).is_ok() {
            return None;
        }
        let after = match zone {
            DropZone::Before => false,
            DropZone::After => true,
            // Groups cannot nest. A center drop moves past the target,
            // including onto an adjacent card in either direction.
            DropZone::Center if inside || matches!(self.cards().last(), Some(CardId::Group(_))) => {
                self.index < index
            }
            DropZone::Center => return Some(DropAction::Join),
        };
        Some(DropAction::Insert { after })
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

#[derive(Default)]
pub struct NameFilter(String);

impl NameFilter {
    pub fn new(text: &str) -> Self {
        Self(text.trim().to_lowercase())
    }

    pub fn active(&self) -> bool {
        !self.0.is_empty()
    }

    pub fn matches(&self, name: &str) -> bool {
        !self.active() || name.contains(&self.0) || name.to_lowercase().contains(&self.0)
    }

    fn matches_folder<'a>(
        &self,
        group: &Group,
        mut members: impl Iterator<Item = &'a Profile>,
    ) -> bool {
        self.matches(&group.name) || members.any(|p| self.matches(&p.regex_name))
    }

    pub fn visible<'a>(
        &self,
        profiles: &'a [Profile],
        groups: &'a [Group],
        open: Option<&str>,
    ) -> Vec<Tile<'a>> {
        // Filter existing tiles so a matching member keeps its folder intact.
        let mut visible = tiles(profiles, groups, open);
        if self.active() {
            visible.retain(|tile| match tile {
                Tile::Single(p) => self.matches(&p.regex_name),
                Tile::Folder(g, members) => self.matches_folder(g, members.iter().copied()),
            });
        }
        visible
    }
}

// The host supplies the display slots, including those of empty groups.
// Member order and the order of ungrouped profiles follow the shared catalog.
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
    let mut members: HashMap<_, Vec<_>> = HashMap::with_capacity(groups.len());
    let mut singles = Vec::new();
    for profile in profiles {
        if let Some(group) = profile.group.as_deref() {
            members.entry(group).or_default().push(profile);
        } else {
            singles.push(Tile::Single(profile));
        }
    }
    let mut slots = Vec::new();
    slots.resize_with(singles.len() + groups.len(), || None);
    for group in groups {
        let tile = Tile::Folder(group, members.remove(group.id.as_str()).unwrap_or_default());
        if let Some(slot @ None) = slots.get_mut(group.slot) {
            *slot = Some(tile);
        } else {
            singles.push(tile);
        }
    }
    let mut rest = singles.into_iter();
    slots
        .into_iter()
        .filter_map(|slot| slot.or_else(|| rest.next()))
        .collect()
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
    fn card_search_uses_names_and_keeps_folder_scope_and_display_order() {
        let mut profiles = [
            profile(1, None),
            profile(2, Some("a")),
            profile(3, Some("a")),
            profile(4, None),
        ];
        profiles[0].regex_name = "PDF 정리".into();
        profiles[1].regex_name = "새 pdf 정리".into();
        profiles[2].description = "PDF 정리".into();
        profiles[3].regex_name = "pdf 원문".into();
        let groups = [Group {
            id: "a".into(),
            name: "PDF 문서".into(),
            description: String::new(),
            slot: 1,
        }];
        let folder = CardId::Group("a".into());
        let ids = |q, open| {
            NameFilter::new(q)
                .visible(&profiles, &groups, open)
                .iter()
                .map(Tile::id)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ids(" \t ", None),
            [CardId::Profile(1), folder.clone(), CardId::Profile(4)]
        );
        assert_eq!(
            ids(" pDf ", None),
            [CardId::Profile(1), folder.clone(), CardId::Profile(4)]
        );
        assert_eq!(ids("정리", None), [CardId::Profile(1), folder.clone()]);
        assert_eq!(ids("문서", None), [folder]);
        assert_eq!(ids("정리", Some("a")), [CardId::Profile(2)]);
        assert!(ids("문서", Some("a")).is_empty());
        assert!(ids("원문", Some("a")).is_empty());
        assert!(ids(".*", None).is_empty());
    }

    #[test]
    fn filtered_range_and_refresh_never_select_a_hidden_card() {
        let mut profiles = [profile(1, None), profile(2, None), profile(3, None)];
        profiles[0].regex_name = "Clean".into();
        profiles[2].regex_name = "Cleanup".into();
        let query = NameFilter::new("clean");
        let visible: Vec<_> = query
            .visible(&profiles, &[], None)
            .iter()
            .map(Tile::id)
            .collect();
        let mut selected = Selection::default();
        selected.single(1);
        selected.select(&visible, CardId::Profile(3), false, true);
        assert_eq!(selected.deletion_ids(&profiles), [1, 3]);
        profiles[0].regex_name = "Renamed".into();
        selected.retain_visible(&profiles, &[], None, &query);
        assert_eq!(selected.deletion_ids(&profiles), [3]);
    }

    #[test]
    fn matching_members_keep_one_complete_folder_until_the_last_match_is_gone() {
        let mut profiles = [2, 3, 4].map(|id| profile(id, Some("g")));
        profiles[0].regex_name = "Clean".into();
        profiles[2].regex_name = "Cleanup".into();
        let groups = [Group {
            id: "g".into(),
            name: "Documents".into(),
            description: "Clean".into(),
            slot: 0,
        }];
        let search = NameFilter::new("clean");
        let visible = search.visible(&profiles, &groups, None);
        let [Tile::Folder(folder, members)] = visible.as_slice() else {
            panic!("Expected a single folder");
        };
        assert_eq!(folder.id, "g");
        assert_eq!(members.iter().map(|p| p.id).collect::<Vec<_>>(), [2, 3, 4]);
        let mut selected = Selection::default();
        selected.select(&[], visible[0].id(), false, false);
        profiles[0].regex_name.clear();
        selected.retain_visible(&profiles, &groups, None, &search);
        assert_eq!(selected.deletion_ids(&profiles), [2, 3, 4]);
        profiles[2].regex_name.clear();
        selected.retain_visible(&profiles, &groups, None, &search);
        assert!(selected.is_empty());
        assert!(search.visible(&profiles, &groups, None).is_empty());
    }

    #[test]
    fn a_detail_view_follows_edits_and_moves_but_never_a_reused_position() {
        let mut rows = [profile(1, None), profile(2, None)];
        rows.swap(0, 1);
        assert_eq!(profile_change(&rows, 1), ProfileChange::Unchanged);
        rows[1] = profile(3, Some("docs"));
        rows[1].previous_id = Some(1);
        assert_eq!(
            profile_change(&rows, 1),
            ProfileChange::Updated(3, Some("docs".into()))
        );
        assert_eq!(profile_change(&rows[..1], 1), ProfileChange::Removed);
        assert_eq!(profile_change(&[], 3), ProfileChange::Removed);
    }

    #[test]
    fn selection_survives_a_drag_and_only_contains_visible_members() {
        let mut s = Selection::default();
        s.single(9);
        let order = [1, 3, 7, 9].map(CardId::Profile);
        s.select(&order, CardId::Profile(3), false, true);
        let selection = s.drag_selection();
        let drag = CardDrag::new(CardId::Profile(7), 2, &selection);
        assert_eq!(drag.profiles().unwrap(), [3, 7, 9]);
        assert_eq!(
            CardDrag::new(CardId::Profile(1), 0, &selection)
                .profiles()
                .unwrap(),
            [1]
        );
        s.select(&order, CardId::Profile(7), true, false);
        assert_eq!(s.ids, BTreeSet::from([3, 9]));
        s.select(
            &[1, 3, 9].map(CardId::Profile),
            CardId::Profile(1),
            false,
            true,
        );
        assert_eq!(s.ids, BTreeSet::from([1]));
        assert_eq!(drag.profiles().unwrap(), [3, 7, 9]);
    }
    #[test]
    fn range_selection_uses_display_order_and_counts_collapsed_groups_once() {
        let groups = ["a", "empty", "b"].map(|id| Group {
            id: id.into(),
            description: String::new(),
            name: id.into(),
            slot: match id {
                "a" => 3,
                "b" => 1,
                _ => 5,
            },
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
        assert_eq!(selection.drag_selection().unwrap().len(), 4);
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
        selection.retain_visible(
            &[profile(2, Some("other"))],
            &[],
            None,
            &NameFilter::default(),
        );
        assert!(selection.is_empty());
        selection.select(&[CardId::Profile(1)], CardId::Profile(1), false, true);
        assert_eq!(selection.ids, BTreeSet::from([1]));
    }

    #[test]
    fn row_gaps_never_group_and_scroll_only_runs_at_viewport_edges() {
        assert_eq!(DropZone::at(125., -2., 320., 96.), DropZone::Before);
        assert_eq!(DropZone::at(125., 98., 320., 96.), DropZone::After);
        assert_eq!(edge_speed(44., 540.), 0.);
        assert_eq!(edge_speed(440., 540.), 0.);
        assert!(edge_speed(3., 540.) > edge_speed(22., 540.));
        assert_eq!(edge_speed(3., 540.), -edge_speed(537., 540.));
    }

    #[test]
    fn drag_preview_and_drop_distinguish_edges_from_grouping() {
        use DropAction::{Insert, Join};
        let group = CardId::Group("folder".into());
        let p = CardId::Profile(1);
        let other = CardId::Profile(2);
        let drag = CardDrag::new(p.clone(), 0, &None);
        for target in [&group, &other] {
            for x in [-4., 0., 27., 48., 63.9] {
                assert_eq!(
                    drag.action(target, 1, false, DropZone::at(x, 40., 320., 96.)),
                    Some(Insert { after: false })
                );
            }
            for x in [256., 272., 293., 320., 324.] {
                assert_eq!(
                    drag.action(target, 1, false, DropZone::at(x, 40., 320., 96.)),
                    Some(Insert { after: true })
                );
            }
            for x in [64., 145., 160., 255.9] {
                assert_eq!(
                    drag.action(target, 1, false, DropZone::at(x, 40., 320., 92.)),
                    Some(Join)
                );
            }
        }
        assert_eq!(
            drag.action(&p, 0, false, DropZone::at(1., 40., 320., 96.)),
            None
        );
        assert_eq!(
            drag.action(&other, 1, true, DropZone::at(150., 40., 320., 96.)),
            Some(Insert { after: true })
        );
        let back = CardDrag::new(other, 2, &None);
        assert_eq!(
            back.action(&p, 0, true, DropZone::at(150., 40., 320., 96.)),
            Some(Insert { after: false })
        );
    }

    #[test]
    fn mixed_and_folder_drags_never_create_nested_groups() {
        let a = CardId::Group("a".into());
        let b = CardId::Group("b".into());
        let profile = CardId::Profile(8);
        let mut selection = Selection::default();
        selection.single(8);
        selection.select(&[], a.clone(), true, false);
        let snapshot = selection.drag_selection();
        for (id, selected) in [(&a, &None), (&a, &snapshot), (&profile, &snapshot)] {
            let drag = CardDrag::new(id.clone(), 1, selected);
            assert!(drag.profiles().is_none());
            assert_eq!(
                drag.action(&b, 3, false, DropZone::at(160., 40., 320., 96.)),
                Some(DropAction::Insert { after: true })
            );
            assert_eq!(
                drag.action(&a, 0, false, DropZone::at(160., 40., 320., 96.)),
                None
            );
        }
        let mixed = CardDrag::new(a, 1, &snapshot);
        assert_eq!(
            serde_json::to_value(mixed.cards()).unwrap(),
            serde_json::json!([8, "a"])
        );
        assert_eq!(
            mixed.action(&profile, 0, false, DropZone::at(160., 40., 320., 96.)),
            None
        );
    }

    #[test]
    fn empty_and_populated_folders_follow_saved_slots_for_shift_selection() {
        let groups = [
            Group {
                id: "first".into(),
                description: String::new(),
                name: "A".into(),
                slot: 3,
            },
            Group {
                id: "empty".into(),
                description: String::new(),
                name: "B".into(),
                slot: 1,
            },
        ];
        let profiles = [
            profile(1, Some("first")),
            profile(2, None),
            profile(3, None),
        ];
        let order: Vec<_> = tiles(&profiles, &groups, None)
            .iter()
            .map(Tile::id)
            .collect();
        assert_eq!(
            order,
            [
                CardId::Profile(2),
                CardId::Group("empty".into()),
                CardId::Profile(3),
                CardId::Group("first".into())
            ]
        );
        let mut selection = Selection::default();
        selection.single(2);
        selection.select(&order, CardId::Profile(3), false, true);
        assert_eq!(selection.groups, BTreeSet::from(["empty".into()]));
    }

    #[test]
    fn narrow_mcp_card_keeps_controls_on_the_title_row() {
        assert!(stack_mcp_controls(crate::Editor::MIN_GRID_WIDTH));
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
                description: String::new(),
                name: "그룹 1".into(),
                slot: 0,
            },
            Group {
                id: "b".into(),
                description: String::new(),
                name: "Empty".into(),
                slot: 2,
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
