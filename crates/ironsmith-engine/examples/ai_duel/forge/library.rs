// SPDX-License-Identifier: GPL-3.0-or-later
//! ComputerUtil.scryWillMoveCardToBottomOfLibrary and the private
//! arrangements in PlayerControllerAi.
use super::*;
use ironsmith::{Supertype, cards::CardDefinition, object::ObjectKind};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Default)]
pub(super) struct Creatures {
    total: i64,
    count: i64,
    printed: BTreeMap<String, (i32, usize)>,
}

impl Creatures {
    // Forge averages the player's creatures across zones. Start from the
    // supplied deck list, so no library inspection or ordering is needed.
    pub fn registered(deck: &[CardDefinition]) -> Option<Arc<Self>> {
        if deck.is_empty() {
            return None;
        }
        let mut scores = Self::default();
        let mut view = GameState::new(vec!["A".into(), "B".into()], 20);
        let p = PlayerId::from_index(0);
        for card in deck
            .iter()
            .filter(|d| d.card.card_types.contains(&CardType::Creature))
        {
            let (score, copies) =
                scores
                    .printed
                    .entry(card.name().to_owned())
                    .or_insert_with(|| {
                        let id = view.create_object_from_definition(card, p, Zone::Library);
                        (body(&view, id).value, 0)
                    });
            *copies += 1;
            scores.count += 1;
            scores.total += i64::from(*score);
        }
        Some(Arc::new(scores))
    }

    fn average(&self, g: &GameState, p: PlayerId) -> i64 {
        let (mut sum, mut count) = (self.total, self.count);
        let mut seen = BTreeMap::<&str, usize>::new();
        for &id in &g.battlefield {
            let Some(o) = g.object(id) else { continue };
            if o.owner != p || g.is_face_down(id) {
                continue;
            }
            if o.kind != ObjectKind::Token
                && let Some(&(score, copies)) = self.printed.get(o.name.as_str())
            {
                let n = seen.entry(o.name.as_str()).or_default();
                if *n < copies {
                    sum -= i64::from(score);
                    count -= 1;
                    *n += 1;
                }
            }
            if g.controller_of(o) == p && g.calculated_card_types(id).contains(&CardType::Creature)
            {
                sum += i64::from(body(g, id).value);
                count += 1;
            }
        }
        sum.checked_div(count).unwrap_or(0)
    }
}

fn basic(card: &Object) -> bool {
    card.supertypes.contains(&Supertype::Basic) ||
        // The vanilla training fixtures omit the basic supertype.
        (BASIC.contains(&card.name.as_str()) && card.is_land())
}

pub(super) fn supplies_mana(card: &Object) -> bool {
    card.abilities.iter().any(|a| a.is_mana_ability())
        || (card.is_land()
            && card.subtypes.iter().any(|t| {
                matches!(
                    t,
                    ironsmith::Subtype::Plains
                        | ironsmith::Subtype::Island
                        | ironsmith::Subtype::Swamp
                        | ironsmith::Subtype::Mountain
                        | ironsmith::Subtype::Forest
                )
            }))
}

pub(super) struct Scry {
    settings: profile::Settings,
    lands: usize,
    held: usize,
    army: usize,
    max_cost: i32,
    average: i64,
    available: i32,
}

impl Scry {
    pub fn new(g: &GameState, p: PlayerId, m: &Memory) -> Self {
        Self::for_viewer(g, p, p, m)
    }

    fn for_viewer(g: &GameState, p: PlayerId, viewer: PlayerId, m: &Memory) -> Self {
        let settings = m.profile.settings();
        let held = if p != viewer {
            0
        } else {
            g.players[p.index()]
                .hand
                .iter()
                .filter_map(|&id| g.object(id))
                .filter(|o| o.is_land() && (basic(o) || supplies_mana(o)))
                .count()
        };
        let (mut army, mut max_cost, mut lands) = (0, 0, 0);
        let mut available = g.players[p.index()].mana_pool.total().min(10000) as i32 + held as i32;
        let mut paid = 0;
        let mut free = false;
        for &id in &g.battlefield {
            if g.is_face_down(id) || g.is_phased_out(id) {
                continue;
            }
            let Some(o) = g.object(id) else { continue };
            if g.controller_of(o) != p {
                continue;
            }
            if g.calculated_card_types(id).contains(&CardType::Creature) {
                army += 1;
                max_cost = max_cost.max(mana_value(o));
            }
            if !supplies_mana(o) && !basic(o) {
                continue;
            }
            lands += usize::from(o.is_land());
            // checkPlayable=false also counts tapped and summoning-sick sources.
            let src = production::Production::from(o, &cards::features(o), false);
            available += src.estimate;
            paid += src.paid;
            free |= src.free;
        }
        if !free && paid > 0 {
            available -= paid;
        }
        let average = if army > 3 {
            m.creature_scores
                .as_deref()
                .filter(|_| p == viewer)
                .map_or_else(|| Creatures::default().average(g, p), |s| s.average(g, p))
        } else {
            0
        };
        Self {
            settings,
            lands,
            held,
            army,
            max_cost,
            average,
            available,
        }
    }

    pub fn bottom(&self, g: &GameState, p: PlayerId, id: ObjectId) -> bool {
        let Some(card) = g.object(id) else {
            return false;
        };
        if self.lands < self.settings.scry_lands.0
            && self.held == 0
            && ((!card.is_land() && !tribute::free_mana_artifact_with(card, true))
                || !supplies_mana(card))
        {
            return true;
        }
        if card.is_land() {
            return self.lands >= self.settings.scry_lands.1
                || self.held >= (g.players[p.index()].hand.len() / 2).max(2)
                || (self.lands > 5
                    && basic(card)
                    && g.battlefield
                        .iter()
                        .filter(|&&i| {
                            !g.is_face_down(i)
                                && g.object(i)
                                    .is_some_and(|o| g.controller_of(o) == p && o.name == card.name)
                        })
                        .take(2)
                        .count()
                        == 2);
        }
        let cost = mana_value(card);
        if cost - self.available >= self.settings.scry_uncastable as i32 {
            return true;
        }
        if !card.is_creature() || self.army <= 3 {
            return false;
        }
        let score = body(g, id).value;
        i64::from(score) < self.average
            && (self.army > 4
                || (cost <= self.settings.scry_cmc
                    && self.max_cost > self.settings.scry_cmc
                    && score <= 160))
    }
}

#[derive(Clone)]
pub(super) struct Arrangement {
    source: Option<ObjectId>,
    top: Vec<ObjectId>,
    bottom: Vec<ObjectId>,
}

pub(crate) fn partition(g: &GameState, c: &PartitionContext, m: &mut Memory) -> Vec<ObjectId> {
    m.arrangement = None;
    if c.primary_label != "top of library"
        || !c.cards.iter().all(|(id, name)| {
            g.object(*id).is_some_and(|o| {
                o.owner == c.player && o.zone == Zone::Library && name == o.name.as_str()
            })
        })
    {
        return vec![];
    }
    let bail = c.secondary_label == "graveyard"
        && g.players[c.player.index()].library.len() <= m.profile.settings().surveil_min;
    let check = Scry::new(g, c.player, m);
    let (bottom, mut top): (Vec<_>, Vec<_>) = c
        .cards
        .iter()
        .map(|(id, _)| *id)
        .partition(|&id| !bail && check.bottom(g, c.player, id));
    for i in (1..top.len()).rev() {
        let j = m.roll((i + 1) as u64) as usize;
        top.swap(i, j);
    }
    m.arrangement = Some(Arrangement {
        source: c.source,
        top,
        bottom: bottom.clone(),
    });
    bottom
}

pub(crate) fn order(g: &GameState, c: &OrderContext, m: &Memory) -> Vec<ObjectId> {
    // Public prompts: damage assignment order and simultaneous triggers.
    if let Some(ids) = super::triggers::order(g, c) {
        return ids;
    }
    let ids: Vec<_> = c.items.iter().map(|v| v.0).collect();
    if !c.private || ids.len() < 2 {
        return ids;
    }
    let Some(owner) = g.object(ids[0]).map(|o| o.owner) else {
        return ids;
    };
    let known = (owner != c.player).then(|| g.known_library_positions(c.player, owner));
    if !c.items.iter().all(|(id, name)| {
        known
            .as_ref()
            .is_none_or(|visible| visible.contains_key(id))
            && g.object(*id).is_some_and(|o| {
                o.owner == owner && o.zone == Zone::Library && name == o.name.as_str()
            })
    }) {
        return ids;
    }
    if let Some(a) = &m.arrangement
        && a.source == c.source
    {
        for group in [&a.top, &a.bottom] {
            if group.len() == ids.len() && group.iter().all(|id| ids.contains(id)) {
                return group.clone();
            }
        }
    }
    // PlayerControllerAi.orderMoveToZoneList returns the order of pushes.
    // IronSmith requests the final order, with the top card first.
    let check = Scry::for_viewer(g, owner, c.player, m);
    let (mut lands, mut spells, mut bottom) = (vec![], vec![], vec![]);
    for id in ids {
        if check.bottom(g, owner, id) {
            bottom.push(id)
        } else if g.object(id).is_some_and(|o| o.is_land()) {
            lands.push(id)
        } else {
            spells.push(id)
        }
    }
    if g.are_opponents(c.player, owner) {
        if check.lands <= 5 {
            bottom.extend(spells);
            bottom.extend(lands);
        } else {
            bottom.extend(lands);
            bottom.extend(spells);
        }
        bottom
    } else {
        let keep = if check.lands <= 2 {
            lands.len()
        } else {
            lands.len().min(1)
        };
        let extras = lands.split_off(keep);
        lands.extend(spells);
        lands.extend(extras);
        lands.extend(bottom);
        lands
    }
}

// RearrangeTopOfLibraryAi checks the card now on top. A remembered group
// must still identify that exact position after any intervening moves.
pub(super) fn shuffle(g: &GameState, p: PlayerId, source: ObjectId, m: &Memory) -> bool {
    let Some((id, owner)) = m.viewed_library else {
        return false;
    };
    if id != source {
        return false;
    }
    let Some((&id, _)) = g
        .known_library_positions(p, owner)
        .iter()
        .find(|&(_, pos)| *pos == (0, 0))
    else {
        return false;
    };
    let Some(card) = g.object(id) else {
        return false;
    };
    let check = Scry::for_viewer(g, owner, p, m);
    let opp = g.are_opponents(p, owner);
    if card.is_land() {
        opp && check.lands <= check.settings.scry_lands.1
    } else {
        !opp && mana_value(card) - (check.available - check.held as i32)
            >= check.settings.scry_uncastable as i32
    }
}

// RearrangeTopOfLibraryAi defers paid activations to the last end step
// before its turn. Targeted effects compare the actor with the opponent
// with the least life among the legal candidates.
pub(super) fn rearrange(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ironsmith::resolution::ResolutionProgram,
    activation: Option<&ironsmith::ability::ActivatedAbility>,
    plan: &mut Plan,
    m: &mut Memory,
) -> bool {
    if let Some(a) = activation
        && a.timing != ironsmith::ability::ActivationTiming::SorcerySpeed
        && (a.mana_cost.costs().is_empty()
            || a.mana_cost
                .costs()
                .iter()
                .any(|cost| cost.requires_tap() || cost.mana_cost_ref().is_some()))
    {
        let next = g
            .turn_store
            .extra_turns
            .last()
            .copied()
            .or_else(|| g.next_player_in_game_after(g.turn.active_player));
        if g.turn.step != Some(Step::End) || next != Some(p) {
            return false;
        }
    }
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        program,
        p,
        Some(id),
        None,
    );
    let Some(req) = reqs.first() else { return true };
    let legal = |q| req.legal_targets.contains(&Target::Player(q));
    let foe = opponents(g, p)
        .filter(|op| legal(op.id))
        .min_by_key(|op| op.life)
        .map(|op| op.id);
    let who = match (legal(p), foe) {
        (true, Some(q)) => {
            if m.percent_roll() < 50 {
                p
            } else {
                q
            }
        }
        (true, None) => p,
        (false, Some(q)) => q,
        _ => return false,
    };
    plan.announcement.targets = Some(vec![Target::Player(who)]);
    true
}

// PeekAndRevealAi. The preferred opponent is sampled even when only
// inspecting our own library. Remember the chosen player before testing
// for an empty library or an unpayable X. No card faces are visible yet.
pub(super) fn peek(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ironsmith::resolution::ResolutionProgram,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    use ironsmith_core::{
        LookAtTopCardsEffect, RevealTopEffect, effect_capabilities::EffectKind as K,
    };
    let mut instructions = program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .map(cards::instruction);
    let first = instructions.next()?;
    let targeted = first.0.effect_kind() == K::TargetOnlyEffect;
    let main = if targeted {
        instructions.next()?
    } else {
        first
    };
    // Look-and-keep, pile divisions and other follow-up choices have
    // separate handlers. An ordinary public reveal uses RevealAi.
    if instructions.next().is_some() {
        return None;
    }
    let variable = if let Some(look) = main.downcast_ref::<LookAtTopCardsEffect>() {
        if look.viewer != ironsmith::PlayerFilter::You
            || (!targeted && look.player != ironsmith::PlayerFilter::You)
        {
            return None;
        }
        matches!(look.count.unhinted(), ironsmith::Value::X)
    } else if targeted && main.downcast_ref::<RevealTopEffect>().is_some() {
        false
    } else {
        return None;
    };
    let opponent = multiplayer::preferred(g, p, false, memory);
    let owner = if targeted {
        let Some(enemy) = opponent else {
            return Some(0);
        };
        let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            program,
            p,
            Some(id),
            None,
        );
        if !matches!(reqs.as_slice(),[one] if one.legal_targets.contains(&Target::Player(enemy))) {
            return Some(0);
        }
        plan.announcement.targets = Some(vec![Target::Player(enemy)]);
        enemy
    } else {
        p
    };
    if g.players[owner.index()].library.is_empty() {
        return Some(0);
    }
    if variable {
        let x = payable_x(g, p, id, 99, Some(memory))?;
        if x == 0 {
            return Some(0);
        }
        plan.pay_x = Some(x);
    }
    Some(600)
}

// DigAi handles choosing from the top of a library separately from a
// draw, search or scry. Resolve the cards only when the engine supplies
// the private choice, never while deciding whether to cast the spell.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Dig {
    depth: usize,
    choices: u8,
    reveal: bool,
    hand: bool,
    grave: bool,
}

impl Dig {
    pub(super) fn inspect(program: &ironsmith::resolution::ResolutionProgram) -> Option<Self> {
        let mut effects = program.segments.iter().flat_map(|s| &s.default_effects);
        let look = cards::instruction(effects.next()?)
            .downcast_ref::<ironsmith_core::LookAtTopCardsEffect>()?;
        if look.player != ironsmith::PlayerFilter::You
            || look.viewer != ironsmith::PlayerFilter::You
        {
            return None;
        }
        let mut result = Self {
            depth: look.count.constant_integer()?.try_into().ok()?,
            reveal: look.reveal,
            ..Self::default()
        };
        for effect in effects {
            result.visit(effect, 0);
        }
        (result.choices > 0 && result.hand).then_some(result)
    }

    fn visit(&mut self, e: &ironsmith::Effect, depth: u8) {
        use ironsmith_core::effect_capabilities::EffectKind as K;
        if depth >= 32 {
            return;
        }
        match e.0.effect_kind() {
            K::ChooseObjectsEffect => self.choices = self.choices.saturating_add(1),
            K::RevealTaggedEffect => self.reveal = true,
            K::MoveToZoneEffect => {
                if let Some(m) = e.downcast_ref::<ironsmith::effects::MoveToZoneEffect>() {
                    self.hand |= m.zone == Zone::Hand;
                    self.grave |= m.zone == Zone::Graveyard;
                }
            }
            _ => (),
        }
        e.visit_child_effects(&mut |c| self.visit(c, depth + 1));
    }

    pub(super) fn willing(
        self,
        g: &GameState,
        p: PlayerId,
        instant: bool,
        cast_early: bool,
        memory: &mut Memory,
    ) -> bool {
        // DigAi and DigMultipleAi both sample the preferred defender
        // before checking library size, including on a private dig.
        let _ = multiplayer::preferred(g, p, false, memory);
        let who = &g.players[p.index()];
        let library = who.library.len();
        if library == 0 || self.grave && library <= self.depth.saturating_add(2) {
            return false;
        }
        // Forge's private look-and-keep spells use Dig's implicit hand
        // destination. A revealed selection can specify it explicitly.
        // DigMultipleAi still uses an implicit destination when the
        // revealed cards are split into separate choices by card type.
        if (self.choices > 1 || !self.reveal)
            && !cast_early
            && !matches!(g.turn.phase, Phase::NextMain | Phase::Ending)
        {
            return false;
        }
        if !instant {
            return true;
        }
        let next = g
            .turn_store
            .extra_turns
            .last()
            .copied()
            .or_else(|| g.next_player_in_game_after(g.turn.active_player));
        let before_draw = g.turn.phase == Phase::Beginning && g.turn.step != Some(Step::Draw);
        next == Some(p) && g.turn.step == Some(Step::End) || who.hand.len() <= 1 && !before_draw
    }
}

pub(super) fn dig_choice(
    g: &GameState,
    c: &SelectObjectsContext,
    m: &mut Memory,
) -> Option<ObjectId> {
    if c.cost_payment.is_some()
        || c.max != Some(1)
        || !c.alternatives.is_empty()
        || c.private_search
    {
        return None;
    }
    if let Some(choice) = dig_for_creature(g, c) {
        return choice;
    }
    Plan::current(g, c.source?, m).dig?;
    let mut ids = vec![];
    for item in c.candidates.iter().filter(|item| item.legal) {
        let o = g.object(item.id)?;
        if o.zone != Zone::Library
            || o.owner != c.player
            || g.is_face_down(item.id)
            || item.name != o.name.as_str()
        {
            return None;
        }
        ids.push(item.id);
    }
    evaluate::best(g, &ids, m)
}

fn effects<'a>(e: &'a ironsmith::Effect, out: &mut Vec<&'a ironsmith::Effect>, depth: u8) {
    let e = cards::instruction(e);
    if depth < 32
        && let Some(seq) = e.downcast_ref::<ironsmith::effects::SequenceEffect>()
    {
        for child in &seq.effects {
            effects(child, out, depth + 1);
        }
    } else {
        out.push(e);
    }
}

// DigAi.chooseSingleCard with DigForCreature: a dig that exiles the chosen
// card face down and lets its controller cast it only as a creature (Vivien,
// Champion of the Wilds). Take the best creature, otherwise the worst card,
// which stays unplayable in exile.
fn dig_for_creature(g: &GameState, c: &SelectObjectsContext) -> Option<Option<ObjectId>> {
    let source = c.source?;
    let entry = g
        .stack
        .iter()
        .rev()
        .find(|s| s.ability_id == Some(source) || s.object_id == source)?;
    let program = entry.ability_effects.as_ref()?;
    let mut all = vec![];
    for e in program.segments.iter().flat_map(|s| &s.default_effects) {
        effects(e, &mut all, 0);
    }
    let exiled = all.iter().any(|e| {
        e.downcast_ref::<ironsmith::effects::ExileEffect>()
            .is_some_and(|x| x.face_down)
    });
    let creatures_only = all.iter().any(|e| {
        e.downcast_ref::<ironsmith::effects::GrantPlayTaggedEffect>()
            .and_then(|x| x.filter.as_ref())
            .is_some_and(|f| f.card_types == [CardType::Creature])
    });
    if !exiled || !creatures_only {
        return None;
    }
    let ids: Vec<_> = c
        .candidates
        .iter()
        .filter(|item| item.legal)
        .map(|item| item.id)
        .collect();
    let best = ids
        .iter()
        .copied()
        .filter(|&id| g.calculated_card_types(id).contains(&CardType::Creature))
        .min_by_key(|&id| std::cmp::Reverse(evaluate::body(g, id).value));
    Some(best.or_else(|| tribute::worst(g, &ids)))
}
