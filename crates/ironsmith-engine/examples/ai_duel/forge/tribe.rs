// SPDX-License-Identifier: GPL-3.0-or-later
//! ComputerUtil.chooseSomeType and ComputerUtilCard.getMostProminentType.
//! A registered deck supplies the multiset of cards left in unknown zones.
use super::*;
use ironsmith::{
    Subtype,
    ability::Ability,
    effects::{ChooseCreatureTypeEffect, CreateTokenEffect},
    object::ObjectKind,
    resolution::ResolutionProgram,
    types::SubtypeFamily,
};
use ironsmith_core::AnthemValue;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Group {
    Field,
    FieldOrHand,
    Opposing,
    Deck,
    Nontoken,
    Grave,
    Library,
}

#[derive(Default)]
struct Counts {
    types: Vec<(Subtype, u32)>,
    changeling: bool,
}

impl Counts {
    fn add(&mut self, types: &[Subtype], weight: u32) {
        for &t in types.iter().filter(|t| t.is_creature_type()) {
            if let Some((_, n)) = self.types.iter_mut().find(|(key, _)| *key == t) {
                *n += weight;
            } else {
                self.types.push((t, weight));
            }
        }
    }

    fn tokens(&mut self, spell: Option<&ResolutionProgram>, abilities: &[Ability]) {
        fn visit(e: &ironsmith::Effect, counts: &mut Counts, depth: u8) {
            if depth >= 32 {
                return;
            }
            if let Some(make) = e.downcast_ref::<CreateTokenEffect>() {
                counts.add(&make.token.card.subtypes, 1);
                return;
            }
            e.visit_child_effects(&mut |child| visit(child, counts, depth + 1));
        }
        for program in spell
            .into_iter()
            .chain(abilities.iter().filter_map(|a| match &a.kind {
                AbilityKind::Activated(a) => Some(&a.effects),
                AbilityKind::Triggered(t) => Some(&t.effects),
                _ => None,
            }))
        {
            for e in program.segments.iter().flat_map(|s| &s.default_effects) {
                visit(e, self, 0);
            }
        }
    }

    fn object(&mut self, g: &GameState, id: ObjectId, tokens: bool) {
        if g.is_face_down(id) {
            return;
        }
        let Some(o) = g.object(id) else { return };
        if (!tokens && o.kind == ObjectKind::Token)
            || o.has_static_ability_id(Key::EnterAsCopyAsEnters)
        {
            return;
        }
        if o.has_static_ability_id(Key::Changeling) {
            self.changeling = true;
            return;
        }
        let weight = if o.zone == Zone::Hand || g.is_commander(id) {
            2
        } else {
            1
        };
        if o.zone == Zone::Battlefield {
            self.add(&g.calculated_subtypes(id), weight);
        } else {
            self.add(&o.subtypes, weight);
        }
        if tokens {
            self.tokens(o.spell_effect.as_deref(), &o.abilities);
        }
    }

    fn best(&self, c: &SelectOptionsContext) -> Option<usize> {
        // With equal counts Java keeps the first entry encountered while
        // walking HashMap buckets. Preserve insertion order within a bucket.
        let mut capacity = 16;
        while self.types.len() > capacity * 3 / 4 {
            capacity *= 2;
        }
        self.types
            .iter()
            .filter_map(|(t, weight)| {
                let name = t.to_string();
                let option = c
                    .options
                    .iter()
                    .find(|o| o.legal && o.description.eq_ignore_ascii_case(&name))?;
                let bucket = kinds::bucket(&name, capacity);
                Some((std::cmp::Reverse(*weight), bucket, option.index))
            })
            .min_by_key(|&(weight, bucket, _)| (weight, bucket))
            .map(|(_, _, i)| i)
    }
}

impl Group {
    pub fn inspect(current: &mut Option<Self>, e: &ironsmith::Effect, role: Role) {
        if e.downcast_ref::<ChooseCreatureTypeEffect>()
            .is_some_and(|a| a.family == SubtypeFamily::Creature)
        {
            *current = Some(Self::Field);
        } else if *current == Some(Self::Field) {
            if role == Role::Return {
                *current = Some(Self::Grave);
            } else if let Some(d) = e.downcast_ref::<ironsmith::effects::DestroyEffect>()
                && matches!(d.spec.base(),ironsmith::ChooseSpec::All(f) if f.chosen_creature_type)
            {
                *current = Some(Self::Opposing);
            } else if matches!(role, Role::Tutor | Role::Dig) {
                *current = Some(Self::Nontoken);
            }
        }
    }
    pub fn enters(o: &Object) -> Option<Self> {
        if !o.has_static_ability_id(Key::ChooseCreatureTypeAsEnters) {
            return None;
        }
        let mut anthem = false;
        let mut draws = false;
        for a in o.abilities.iter() {
            match &a.kind {
                AbilityKind::Static(s) => {
                    if let Some(modifier) = s.anthem_payload()
                        && modifier
                            .filter
                            .as_ref()
                            .is_some_and(|f| f.chosen_creature_type)
                    {
                        if matches!(modifier.power, AnthemValue::Fixed(n) if n<0)
                            || matches!(modifier.toughness, AnthemValue::Fixed(n) if n<0)
                        {
                            return Some(Self::Opposing);
                        }
                        anthem = true;
                    }
                }
                AbilityKind::Activated(a) if !a.mana_usage_restrictions.is_empty() => {
                    return Some(Self::Nontoken);
                }
                AbilityKind::Triggered(t) => {
                    draws |= Plan::from_program(&t.effects).primary == Role::Draw
                }
                _ => {}
            }
        }
        Some(if anthem && draws {
            Self::FieldOrHand
        } else {
            Self::Deck
        })
    }

    fn counts(self, g: &GameState, p: PlayerId, m: &Memory) -> Counts {
        let mut counts = Counts::default();
        let me = &g.players[p.index()];
        let tokens = self != Self::Nontoken;
        let deck = matches!(self, Self::Deck | Self::Nontoken);
        if self == Self::Opposing {
            for foe in opponents(g, p) {
                for &id in &g.battlefield {
                    if g.current_controller(id) == Some(foe.id) {
                        counts.object(g, id, tokens)
                    }
                }
            }
            return counts;
        }
        if !matches!(self, Self::Grave | Self::Library) {
            for &id in &g.battlefield {
                if g.current_controller(id) == Some(p) {
                    counts.object(g, id, tokens)
                }
            }
        }
        if (deck || self == Self::Library)
            && let Some(list) = &m.registered_deck
        {
            for d in deck::remaining(g, p, list) {
                if d.abilities.iter().any(|a|matches!(&a.kind,AbilityKind::Static(s) if matches!(s.id(),Key::Changeling|Key::EnterAsCopyAsEnters))){continue}
                counts.add(&d.card.subtypes, 1);
                if tokens {
                    counts.tokens(d.spell_effect.as_ref(), &d.abilities);
                }
            }
        }
        if deck || self == Self::Grave {
            for &id in &me.graveyard {
                counts.object(g, id, tokens)
            }
        }
        if deck || self == Self::FieldOrHand {
            for &id in &me.hand {
                counts.object(g, id, tokens)
            }
        }
        if deck {
            for id in g.exile.iter().chain(&g.command_zone).copied().chain(
                g.stack
                    .iter()
                    .filter(|e| e.ability_id.is_none())
                    .map(|e| e.object_id),
            ) {
                if g.object(id).is_some_and(|o| o.owner == p) {
                    counts.object(g, id, tokens)
                }
            }
        }
        counts
    }
    pub fn willing(self, g: &GameState, p: PlayerId, m: &Memory) -> bool {
        if !matches!(self, Self::Field | Self::FieldOrHand | Self::Opposing) {
            return true;
        }
        let counts = self.counts(g, p, m);
        counts.changeling || !counts.types.is_empty()
    }
}

pub(super) fn option(
    g: &GameState,
    c: &SelectOptionsContext,
    m: &Memory,
    plan: &Plan,
) -> Option<usize> {
    if c.min != 1 || c.max != 1 {
        return None;
    }
    let group = plan.tribe.or_else(|| Group::enters(g.object(c.source?)?))?;
    // The banner rule consults just the remaining library if both
    // battlefield and hand are empty, before trying all owned cards.
    let visible = if group == Group::FieldOrHand
        && g.players[c.player.index()].hand.is_empty()
        && !g
            .battlefield
            .iter()
            .any(|&id| g.current_controller(id) == Some(c.player))
    {
        Group::Library
    } else {
        group
    };
    let best = visible.counts(g, c.player, m).best(c);
    best.or_else(|| {
        if group == Group::Opposing {
            let mut seen = Counts::default();
            for foe in opponents(g, c.player) {
                for &id in &foe.graveyard {
                    seen.object(g, id, true)
                }
            }
            if let Some(answer) = seen.best(c) {
                return Some(answer);
            }
        }
        Group::Nontoken.counts(g, c.player, m).best(c)
    })
}
