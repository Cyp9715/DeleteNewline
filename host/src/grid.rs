//! The root grid interleaves folders and ungrouped profiles. Folder positions
//! are presentation metadata, independent of the indices used by MCP.
use crate::{data::Settings, messages};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Deserialize, serde::Serialize, Hash, PartialEq, Eq)]
#[serde(untagged)]
pub enum Card {
    Profile(u64),
    Group(Uuid),
}

#[derive(Deserialize)]
pub struct Move {
    cards: Vec<Card>,
    target: Card,
    after: bool,
}

impl Settings {
    // Both clients delete a selection, including the exact members they saw.
    // Never expand a pending UI confirmation after another client added a member.
    pub(crate) fn delete_selection(
        &mut self,
        profile_ids: &[u64],
        group_ids: &[Uuid],
    ) -> Result<()> {
        let ids: HashSet<_> = profile_ids.iter().copied().collect();
        let groups: HashSet<_> = group_ids.iter().copied().collect();
        ensure!(
            (!ids.is_empty() || !groups.is_empty())
                && ids.len() == profile_ids.len()
                && groups.len() == group_ids.len(),
            messages::SELECTION
        );
        let changed = crate::messages::Text(
            "The selection changed. Nothing was deleted. Select the items again.",
            "선택한 항목이 변경되어 삭제하지 않았습니다. 다시 선택하세요.",
        );
        ensure!(
            self.groups
                .iter()
                .filter(|g| groups.contains(&g.id))
                .count()
                == groups.len(),
            changed
        );
        let mut found = 0;
        for p in &self.profiles {
            let selected = ids.contains(&p.id);
            found += usize::from(selected);
            if !groups.is_empty()
                && let Some(group) = p.group_id
            {
                ensure!(groups.contains(&group) == selected, changed);
            }
        }
        ensure!(found == ids.len(), changed);
        let mut cards = self.grid();
        cards.retain(|card| match card {
            Card::Profile(id) => !ids.contains(id),
            Card::Group(id) => !groups.contains(id),
        });
        let emptied = self
            .profiles
            .iter()
            .filter(|p| ids.contains(&p.id))
            .filter_map(|p| p.group_id)
            .filter(|id| !groups.contains(id))
            .collect();
        self.profiles.retain(|p| !ids.contains(&p.id));
        self.groups.retain(|g| !groups.contains(&g.id));
        self.place_groups(&cards);
        self.remove_emptied_groups(emptied);
        Ok(())
    }

    // The wire protocol uses catalog indices. The grid uses live profile IDs,
    // which are never exposed to MCP clients or persisted in Settings.json.
    pub(crate) fn root_order(&self) -> Vec<Card> {
        let indices: HashMap<_, _> = self
            .profiles
            .iter()
            .enumerate()
            .map(|(i, p)| (p.id, i as u64))
            .collect();
        self.grid()
            .into_iter()
            .map(|card| match card {
                Card::Profile(id) => Card::Profile(indices[&id]),
                group => group,
            })
            .collect()
    }

    pub(crate) fn move_card(&mut self, card: Card, target: Card, after: bool) -> Result<()> {
        let resolve = |card| -> Result<Card> {
            match card {
                Card::Profile(i) => Ok(Card::Profile(
                    self.profiles
                        .get(usize::try_from(i)?)
                        .context("Invalid profile index.")?
                        .id,
                )),
                Card::Group(id) => {
                    self.group(id)?;
                    Ok(card)
                }
            }
        };
        let card = resolve(card)?;
        let target = resolve(target)?;
        ensure!(card != target, "Choose a different destination.");
        if let (Card::Profile(source), Card::Profile(anchor)) = (card, target) {
            let i = self.index(source)?;
            let j = self.index(anchor)?;
            if let Some(id) = self.profiles[i].group_id {
                ensure!(
                    self.profiles[j].group_id == Some(id),
                    "Use assign_regex_group before moving between groups."
                );
                // A group's members can be interleaved with other profiles.
                // Shift only its slots, without cloning rules or examples.
                let mut at = i;
                let mut step = |k: usize| {
                    if self.profiles[k].group_id == Some(id) {
                        self.profiles.swap(at, k);
                        at = k;
                    }
                };
                if i < j {
                    (i + 1..j + usize::from(after)).for_each(&mut step);
                } else {
                    (j + usize::from(after)..i).rev().for_each(&mut step);
                }
                return Ok(());
            }
        }
        self.arrange(Move {
            cards: vec![card],
            target,
            after,
        })
    }

    pub fn grid(&self) -> Vec<Card> {
        // Legacy settings have no positions. Show a folder at its first
        // member, and append empty folders in their original order.
        let mut seen = HashSet::with_capacity(self.groups.len());
        let mut cards = Vec::new();
        for p in &self.profiles {
            match p.group_id {
                None => cards.push(Card::Profile(p.id)),
                Some(id) if seen.insert(id) => cards.push(Card::Group(id)),
                _ => {}
            }
        }
        for g in &self.groups {
            if !seen.contains(&g.id) {
                cards.push(Card::Group(g.id));
            }
        }
        if self.groups.iter().all(|g| g.grid_index.is_none()) {
            return cards;
        }
        // Accept partial/old imports. A duplicate or stale position must
        // never hide a card or cause an allocation based on external data.
        let mut slots = vec![None; cards.len()];
        seen.clear();
        for g in &self.groups {
            if let Some(index) = g.grid_index
                && let Some(slot @ None) = slots.get_mut(index)
            {
                *slot = Some(Card::Group(g.id));
                seen.insert(g.id);
            }
        }
        let mut rest = cards
            .into_iter()
            .filter(|c| !matches!(c, Card::Group(id) if seen.contains(id)));
        slots
            .into_iter()
            .filter_map(|slot| slot.or_else(|| rest.next()))
            .collect()
    }

    pub fn place_groups(&mut self, cards: &[Card]) {
        let positions: HashMap<_, _> = cards
            .iter()
            .enumerate()
            .filter_map(|(i, c)| {
                if let Card::Group(id) = c {
                    Some((*id, i))
                } else {
                    None
                }
            })
            .collect();
        for group in &mut self.groups {
            group.grid_index = positions.get(&group.id).copied();
        }
    }

    pub fn arrange(&mut self, request: Move) -> Result<()> {
        let moving: HashSet<_> = request.cards.iter().copied().collect();
        let changed = crate::messages::Text(
            "The cards changed. Drag again.",
            "카드가 변경되었습니다. 다시 끌어 놓으세요.",
        );
        ensure!(
            !moving.is_empty()
                && moving.len() == request.cards.len()
                && !moving.contains(&request.target),
            changed
        );
        let (block, mut rest): (Vec<_>, Vec<_>) =
            self.grid().into_iter().partition(|c| moving.contains(c));
        ensure!(block.len() == moving.len(), changed);
        let at = rest
            .iter()
            .position(|c| *c == request.target)
            .context(changed)?
            + usize::from(request.after);
        rest.splice(at..at, block);
        // A folder-only move never touches profiles. When dragging a mixed
        // selection, replace just the ungrouped slots in visible order.
        if moving.iter().any(|c| matches!(c, Card::Profile(_))) {
            let profiles: HashMap<_, _> = self
                .profiles
                .iter()
                .filter(|p| p.group_id.is_none())
                .map(|p| (p.id, p.clone()))
                .collect();
            let order = rest.iter().filter_map(|c| match c {
                Card::Profile(id) => Some(*id),
                Card::Group(_) => None,
            });
            for (profile, id) in self
                .profiles
                .iter_mut()
                .filter(|p| p.group_id.is_none())
                .zip(order)
            {
                *profile = profiles[&id].clone();
            }
        }
        self.place_groups(&rest);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Card::*, *};
    use crate::{data::Profile as Entry, editor};
    use serde_json::json;
    use std::sync::Arc;

    fn catalog() -> Settings {
        Settings {
            profiles: ["a", "b", "c", "d", "e"]
                .map(|name| Arc::new(Entry::new(name)))
                .into(),
            ..Default::default()
        }
    }

    #[test]
    fn adding_earlier_profiles_keeps_target_position_and_mcp_order() {
        let mut s = catalog();
        let b = Profile(s.profiles[1].id);
        let c = Profile(s.profiles[2].id);
        let d = Profile(s.profiles[3].id);
        let group = s.combine(&[0, 4]).unwrap();
        assert_eq!(s.grid(), [b, c, d, Group(group)]);
        s.assign(Some(group), &[1]).unwrap();
        assert_eq!(s.grid(), [c, d, Group(group)]);
        assert_eq!(
            s.profiles
                .iter()
                .map(|p| p.regex_name.as_str())
                .collect::<Vec<_>>(),
            ["a", "b", "c", "d", "e"]
        );
        assert_eq!(editor::state(&s, None, |_| false)["groups"][0]["slot"], 2);
    }

    #[test]
    fn moving_groups_preserves_members_indices_and_persists_empty_groups() {
        let mut s = catalog();
        let full = s.combine(&[0, 3]).unwrap();
        let empty = s.upsert_group(None, "Other", None).unwrap();
        let unchanged = s.profiles.clone();
        let anchor = s.profiles[1].id;
        editor::change(
            &mut s,
            "arrange",
            &json!({"cards":[empty],"target":anchor,"after":false}),
        )
        .unwrap();
        editor::change(
            &mut s,
            "arrange",
            &json!({"cards":[full],"target":empty,"after":true}),
        )
        .unwrap();
        assert_eq!(s.grid()[..2], [Group(empty), Group(full)]);
        assert!(
            s.profiles
                .iter()
                .zip(&unchanged)
                .all(|(a, b)| Arc::ptr_eq(a, b))
        );
        let saved = serde_json::to_vec(&s).unwrap();
        let again: Settings = serde_json::from_slice(&saved).unwrap();
        assert_eq!(again.grid()[..2], [Group(empty), Group(full)]);
        assert_eq!(again.profiles[0].group_id, Some(full));
        assert_eq!(again.profiles[3].group_id, Some(full));
        assert_eq!(again.profiles[0].regex_name, "a");
        assert_eq!(again.profiles[3].regex_name, "d");
    }

    #[test]
    fn mixed_drop_keeps_visible_order_and_rejects_changed_sources() {
        let mut s = catalog();
        let g = s.combine(&[1, 2]).unwrap();
        let [a, hidden, _, d, e] = std::array::from_fn(|i| s.profiles[i].id);
        editor::change(
            &mut s,
            "arrange",
            &json!({"cards":[g,a],"target":e,"after":true}),
        )
        .unwrap();
        assert_eq!(s.grid(), [Profile(d), Profile(e), Profile(a), Group(g)]);
        assert_eq!(s.profiles[1].id, hidden);
        let saved = serde_json::to_vec(&s).unwrap();
        for cards in [
            json!([hidden]),
            json!([a, a]),
            json!([d, g]),
            json!([a, Uuid::new_v4()]),
            json!([]),
        ] {
            assert!(
                editor::change(
                    &mut s,
                    "arrange",
                    &json!({"cards":cards,"target":d,"after":false})
                )
                .is_err()
            );
            assert_eq!(serde_json::to_vec(&s).unwrap(), saved);
        }
        editor::change(&mut s, "delete", &json!({"ids":[e]})).unwrap();
        assert_eq!(s.grid(), [Profile(d), Profile(a), Group(g)]);
    }

    #[test]
    fn old_or_conflicting_group_positions_never_lose_cards() {
        let mut s = catalog();
        let a = s.upsert_group(None, "A", None).unwrap();
        let b = s.upsert_group(None, "B", None).unwrap();
        let c = s.upsert_group(None, "C", None).unwrap();
        Arc::make_mut(&mut s.profiles[1]).group_id = Some(a);
        assert_eq!(s.grid()[1], Group(a));
        let all: HashSet<_> = s.grid().into_iter().collect();
        s.groups[0].grid_index = Some(2);
        s.groups[1].grid_index = Some(2);
        s.groups[2].grid_index = Some(usize::MAX);
        assert_eq!(s.grid().len(), all.len());
        assert_eq!(s.grid().into_iter().collect::<HashSet<_>>(), all);
        assert!(all.contains(&Group(b)) && all.contains(&Group(c)));
    }
}
