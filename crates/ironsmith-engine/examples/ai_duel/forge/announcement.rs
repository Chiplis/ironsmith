// SPDX-License-Identifier: GPL-3.0-or-later
//! Alternative announcements for SpellAbilityPicker. The first pass records
//! menus from a real IronSmith announcement. Each additional assignment is
//! tested on a fresh copy and checked again against the live prompt.
use super::*;

use ironsmith::targeting::validate_flat_target_assignment;

#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::forge) struct Announcement {
    pub modes: Option<Vec<usize>>,
    pub targets: Option<Vec<Target>>,
    pub x: Option<u32>,
    cards: std::collections::VecDeque<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Play {
    pub action: LegalAction,
    pub(in crate::forge) choices: Announcement,
}

impl From<LegalAction> for Play {
    fn from(action: LegalAction) -> Self {
        Self {
            action,
            choices: Announcement::default(),
        }
    }
}

fn valid_modes(c: &SelectOptionsContext, modes: &[usize]) -> bool {
    let mut points = 0usize;
    for (i, &mode) in modes.iter().enumerate() {
        let Some(o) = c.options.iter().find(|o| o.index == mode && o.legal) else {
            return false;
        };
        let used = modes[..i].iter().filter(|&&n| n == mode).count();
        if (used > 0 && !o.repeatable) || o.max_count.is_some_and(|cap| used >= cap as usize) {
            return false;
        }
        points = points.saturating_add(o.point_cost.max(1) as usize);
    }
    (c.min..=c.max).contains(&points)
}

// SpellAbilityChoicesIterator uses Commons Math's colexicographic
// combinations for fixed modes. Repeated modes advance the last position
// first, starting with the shortest sequence. Keep only a single successor.
pub(in crate::forge) fn next_modes(
    c: &SelectOptionsContext,
    previous: Option<&[usize]>,
) -> Option<Vec<usize>> {
    let legal: Vec<_> = c
        .options
        .iter()
        .filter(|o| o.legal && o.max_count != Some(0))
        .collect();
    if c.min > c.max || legal.is_empty() {
        return None;
    }
    let mut positions = previous
        .unwrap_or_default()
        .iter()
        .map(|&i| legal.iter().position(|o| o.index == i))
        .collect::<Option<Vec<_>>>()?;
    let n = legal.len();
    if legal.iter().all(|o| !o.repeatable && o.point_cost <= 1) {
        if previous.is_none() {
            positions = (0..c.max.min(n)).collect();
        } else {
            let i = (0..positions.len())
                .find(|&i| positions[i] + 1 < positions.get(i + 1).copied().unwrap_or(n))?;
            positions[i] += 1;
            for (j, x) in positions[..i].iter_mut().enumerate() {
                *x = j;
            }
        }
    } else {
        // Java's iterator counts modes, even when the card charges points.
        // Prune an entire suffix when its cheapest completion cannot fit.
        let price = |i: usize| legal[i].point_cost.max(1) as usize;
        let cheapest = (0..n).map(price).min()?;
        let capacity = legal.iter().fold(0usize, |total, o| {
            total.saturating_add(if o.repeatable {
                o.max_count.map_or(usize::MAX, |cap| cap as usize)
            } else {
                1
            })
        });
        let max_len = capacity.min(c.max / cheapest);
        if max_len == usize::MAX {
            return None;
        }
        let mut len = previous.map_or(c.min, <[usize]>::len);
        let mut spent = positions.iter().map(|&i| price(i)).sum::<usize>();
        let mut advance = previous.is_some();
        while len <= max_len {
            let start = if advance {
                let Some(i) = positions.pop() else {
                    len += 1;
                    advance = false;
                    continue;
                };
                spent -= price(i);
                i + 1
            } else if positions.len() == len {
                break;
            } else {
                0
            };
            let available = c.max - spent - (len - positions.len() - 1) * cheapest;
            let next = (start..n).find(|&i| {
                let o = legal[i];
                price(i) <= available
                    && (o.repeatable || !positions.contains(&i))
                    && o.max_count.is_none_or(|max| {
                        positions.iter().filter(|&&j| j == i).count() < max as usize
                    })
            });
            advance = next.is_none();
            if let Some(i) = next {
                spent += price(i);
                positions.push(i);
            }
        }
        if len > max_len {
            return None;
        }
    }
    let modes: Vec<_> = positions.into_iter().map(|i| legal[i].index).collect();
    valid_modes(c, &modes).then_some(modes)
}

impl Announcement {
    // The last decision of a cached announcement is its target choice.
    pub(super) fn caches_target(&self) -> bool {
        self.targets.as_ref().is_some_and(|t| !t.is_empty()) && self.cards.is_empty()
    }
    pub(super) fn is_mode_choice(&self) -> bool {
        self.targets.is_none() && self.cards.is_empty()
    }
    pub(in crate::forge) fn choice_order(&self) -> (std::cmp::Reverse<usize>, bool) {
        (std::cmp::Reverse(self.cards.len()), self.targets.is_none())
    }
    pub fn modes(&self, c: &SelectOptionsContext) -> Option<Vec<usize>> {
        self.modes.as_ref().filter(|m| valid_modes(c, m)).cloned()
    }
}

// PossibleTargetSelector.SimilarTargetSkipper only merges visible
// noncreatures with matching names, owners, type lines and ability counts.
// In this revision the creature branch always keeps both candidates.
fn distinct_targets(g: &GameState, targets: &[Target]) -> Vec<Target> {
    let mut prior: Vec<ObjectId> = Vec::new();
    let mut result = Vec::new();
    for &t in targets {
        if let Target::Object(id) = t
            && !g.is_face_down(id)
            && let Some(o) = g.object(id)
            && matches!(o.zone, Zone::Battlefield | Zone::Graveyard | Zone::Exile)
            && !g.calculated_card_types(id).contains(&CardType::Creature)
        {
            let abilities = |x| {
                g.current_abilities(x).map_or(0, |a| {
                    a.iter()
                        .filter(|v| matches!(v.kind, AbilityKind::Activated(_)))
                        .count()
                })
            };
            if prior.iter().any(|&other| {
                g.object(other).is_some_and(|candidate| {
                    o.owner == candidate.owner
                        && o.name == candidate.name
                        && abilities(id) == abilities(other)
                        && g.calculated_card_types(id) == g.calculated_card_types(other)
                        && g.current_supertypes(id) == g.current_supertypes(other)
                        && g.current_subtypes(id) == g.current_subtypes(other)
                })
            }) {
                continue;
            }
            prior.push(id);
        }
        result.push(t)
    }
    result
}

// MultiTargetSelector advances the last selector first. A selector starts
// at each candidate and takes the next contiguous group up to its limit.
// Keep only the cursor, even for products of several large menus.
#[derive(Clone)]
pub(in crate::forge) struct TargetGroups {
    base: Announcement,
    requirements: Vec<TargetRequirementContext>,
    indices: Vec<usize>,
    finished: bool,
    // Assignments in enumeration order that the effect cache skips.
    skips: std::collections::VecDeque<bool>,
}

impl TargetGroups {
    pub(in crate::forge) fn new(g: &GameState, c: &TargetsContext, base: Announcement) -> Self {
        let mut requirements = c.requirements.clone();
        for req in &mut requirements {
            if req.max_targets == Some(1) && req.legal_target_sets.is_empty() {
                req.legal_targets = distinct_targets(g, &req.legal_targets);
            }
        }
        let finished = requirements.is_empty()
            || requirements
                .iter()
                .any(|r| r.legal_targets.len() < r.min_targets && r.legal_target_sets.is_empty());
        Self {
            base,
            indices: vec![0; requirements.len()],
            requirements,
            finished,
            skips: Default::default(),
        }
    }

    // SpellAbilityChoicesIterator.chooseTargets asks the cache about every
    // assignment before the first one is simulated. It simulates the first
    // assignment anyway when the cache covers all of them.
    fn skip_cached(&mut self, g: &GameState) {
        if self.requirements.len() != 1 {
            return;
        }
        let Some(mut skips) = with_effect_cache(|cache| {
            if cache.is_empty() {
                return None;
            }
            let mut skips = std::collections::VecDeque::new();
            for choice in self.clone() {
                if skips.len() >= 4096 {
                    return None;
                }
                skips.push_back(match choice.targets.as_deref() {
                    Some(&[Target::Object(id)]) => cache.skips(g, id),
                    _ => false,
                });
            }
            Some(skips)
        })
        .flatten() else {
            return;
        };
        if !skips.is_empty() && skips.iter().all(|&skip| skip) {
            skips[0] = false;
        }
        self.skips = skips;
    }

    fn advance(&mut self, last: usize) {
        for i in (0..=last).rev() {
            let r = &self.requirements[i];
            let count = if !r.legal_target_sets.is_empty() {
                r.legal_target_sets.len()
            } else if r.max_targets == Some(0) {
                1
            } else {
                r.legal_targets
                    .len()
                    .saturating_sub(r.min_targets.saturating_sub(1))
                    .max(1)
            };
            self.indices[i] += 1;
            if self.indices[i] < count {
                return;
            }
            self.indices[i] = 0;
        }
        self.finished = true;
    }
}

impl Iterator for TargetGroups {
    type Item = Announcement;

    fn next(&mut self) -> Option<Announcement> {
        loop {
            let choice = self.next_assignment()?;
            if !self.skips.pop_front().unwrap_or(false) {
                return Some(choice);
            }
        }
    }
}

impl TargetGroups {
    fn next_assignment(&mut self) -> Option<Announcement> {
        while !self.finished {
            let mut answer = Vec::new();
            let mut last = self.requirements.len() - 1;
            let mut valid = true;
            for (i, r) in self.requirements.iter().enumerate() {
                let start = self.indices[i];
                if let Some(group) = r.legal_target_sets.get(start) {
                    answer.extend_from_slice(group);
                } else {
                    let end = start
                        .saturating_add(r.max_targets.unwrap_or(usize::MAX))
                        .min(r.legal_targets.len());
                    answer.extend_from_slice(&r.legal_targets[start..end]);
                }
                // If a partial selection already violates an explicit group
                // restriction, advancing later selectors cannot repair it.
                if (i == last
                    || r.distinct_player_group.is_some()
                    || r.shared_player_group.is_some())
                    && !validate_flat_target_assignment(&self.requirements[..=i], &answer)
                {
                    last = i;
                    valid = false;
                    break;
                }
            }
            self.indices[last + 1..].fill(0);
            self.advance(last);
            if valid {
                let mut a = self.base.clone();
                a.targets = Some(answer);
                return Some(a);
            }
        }
        None
    }
}

impl Trial {
    pub(in crate::forge) fn recording(
        &self,
        g: &GameState,
        p: PlayerId,
        source: ObjectId,
    ) -> Option<Announcement> {
        let (stable, play) = self.record.as_ref()?;
        if self.actor != p || *stable != g.object(source)?.stable_id.object_id() {
            return None;
        }
        Some(play.clone())
    }

    pub fn target_choices(&mut self, g: &GameState, c: &TargetsContext, answer: &mut Vec<Target>) {
        let Some(play) = self.recording(g, c.player, c.source) else {
            return;
        };
        let single = |targets: &[Target]| match (c.requirements.len(), targets) {
            (1, &[Target::Object(id)]) => Some(id),
            _ => None,
        };
        if play.targets.is_some() || !play.cards.is_empty() {
            let target = play.targets.as_deref().and_then(single);
            with_effect_cache(|cache| cache.announce_target(g, target));
            return;
        }
        let mut cursor = TargetGroups::new(g, c, play);
        cursor.skip_cached(g);
        if let Some(choice) = cursor.next() {
            *answer = choice.targets.clone().unwrap_or_default();
            let target = single(answer);
            with_effect_cache(|cache| cache.announce_target(g, target));
            if let Some((_, record)) = &mut self.record {
                *record = choice;
            }
            if !cursor.finished {
                self.target_groups = Some(Box::new(cursor));
            }
        }
    }

    pub fn mode_choices(
        &mut self,
        g: &GameState,
        c: &SelectOptionsContext,
        answer: &mut Vec<usize>,
    ) {
        let Some(id) = c.source else { return };
        let Some(mut play) = self.recording(g, c.player, id) else {
            return;
        };
        if play.targets.is_some() || !play.cards.is_empty() {
            return;
        }
        if let Some(first) = next_modes(c, None) {
            let selected = play.modes.take().unwrap_or(first);
            if !valid_modes(c, &selected) {
                self.failed = true;
                return;
            }
            if let Some(next) = next_modes(c, Some(&selected)) {
                play.modes = Some(next);
                self.alternatives.push(play);
            }
            if let Some((_, announcement)) = &mut self.record {
                announcement.modes = Some(selected.clone());
            }
            *answer = selected;
        }
    }

    // SpellAbilityChoicesIterator.announceX only explores the maximum
    // affordable X. Record it for the live payment and for target replays.
    pub fn announce_x(&mut self, g: &GameState, c: &NumberContext) -> Option<u32> {
        if !c.is_x_value {
            return None;
        }
        let id = c.source?;
        let play = self.recording(g, c.player, id)?;
        let x = play
            .x
            .or_else(|| payable_x(g, c.player, id, c.max, None))?
            .clamp(c.min, c.max);
        self.record.as_mut()?.1.x = Some(x);
        Some(x)
    }
}

// SpellAbilityPicker intercepts single sacrifices and hidden-origin
// searches with at least two candidates. Use only names surfaced to this
// chooser. No grant to look at a zone is inferred from the spell itself.
fn card_menu<'a>(g: &GameState, c: &'a SelectObjectsContext) -> Option<Vec<(ObjectId, &'a str)>> {
    if c.max != Some(1) || c.min > 1 || c.aggregate_constraint.is_some() {
        return None;
    }
    let sacrifice =
        c.description.contains(" to sacrifice") || c.description.starts_with("Sacrifice ");
    if !sacrifice && !c.private_search {
        return None;
    }
    let mut seen = std::collections::HashSet::new();
    let mut choices = Vec::new();
    let mut count = 0;
    for item in c.candidates.iter().filter(|item| item.legal) {
        if !c.selection_satisfies_alternatives(&[item.id])
            || !c.selection_satisfies_relation_filter(g, &[item.id])
        {
            continue;
        }
        let o = g.object(item.id)?;
        if g.is_face_down(item.id) || item.name.as_str() != o.name.as_str() || item.name.is_empty()
        {
            return None;
        }
        if sacrifice && (o.zone != Zone::Battlefield || g.controller_of(o) != c.player) {
            return None;
        }
        if c.private_search && !matches!(o.zone, Zone::Library | Zone::Hand) {
            return None;
        }
        count += 1;
        if seen.insert(item.name.as_str()) {
            choices.push((item.id, item.name.as_str()))
        }
    }
    (count >= 2).then_some(choices)
}

pub(in crate::forge) fn planned_card(
    g: &GameState,
    c: &SelectObjectsContext,
    m: &mut Memory,
) -> Option<ObjectId> {
    let (source, plan) = m.intent.as_mut()?;
    let id = c.source?;
    if plan.announcement.cards.is_empty()
        || *source != g.object(id).map_or(id, |o| o.stable_id.object_id())
    {
        return None;
    }
    let cards = card_menu(g, c)?;
    let name = plan.announcement.cards.front()?;
    if let Some((id, _)) = cards.into_iter().find(|(_, n)| n == name) {
        plan.announcement.cards.pop_front();
        Some(id)
    } else {
        // Re-evaluate the live prompt when the plan no longer applies.
        plan.announcement.cards.clear();
        None
    }
}

impl Trial {
    pub fn card_choice(&mut self, g: &GameState, c: &SelectObjectsContext) -> Option<ObjectId> {
        let mut play = self.recording(g, c.player, c.source?)?;
        let cards = card_menu(g, c)?;
        let index = self.card_index;
        self.card_index += 1;
        if let Some(name) = play.cards.get(index) {
            let chosen = cards
                .into_iter()
                .find_map(|(id, n)| (n == name).then_some(id));
            self.failed |= chosen.is_none();
            return chosen;
        }
        let &(first, name) = cards.first()?;
        for &(_, other) in cards.iter().skip(1) {
            play.cards.push_back(other.to_owned());
            self.alternatives.push(play.clone());
            play.cards.pop_back();
        }
        self.record.as_mut()?.1.cards.push_back(name.to_owned());
        Some(first)
    }
}
