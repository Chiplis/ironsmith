// SPDX-License-Identifier: GPL-3.0-or-later
// Prompt handling for the Forge controller. See NOTICE.md.
use super::*;
use ironsmith::{
    Color, object::CounterType as Counter, targeting::validate_flat_target_assignment,
};
use std::cmp::Reverse;

// Seek an advantageous assignment first. Only change preferences in copies of
// the menu, then check the original constraints including cross-role groups.
pub(crate) fn targets(
    g: &GameState,
    c: &TargetsContext,
    memory: &mut Memory,
) -> Option<Vec<Target>> {
    let plan = Plan::current(g, c.source, memory);
    if let Some(answer) = plan.announcement.targets.clone()
        && validate_flat_target_assignment(&c.requirements, &answer)
    {
        return Some(answer);
    }
    if let Some(answer) = copy::targets(g, c)
        && validate_flat_target_assignment(&c.requirements, &answer)
    {
        return Some(answer);
    }
    // MustBlockAi, ClashAi and BranchAi TgtAttacker trigger targets.
    if let Some(answer) = small::targets(g, c) {
        return Some(answer);
    }
    if let Some(answer) = spell::destroy::trigger_targets(g, c, memory)
        && validate_flat_target_assignment(&c.requirements, &answer)
    {
        return Some(answer);
    }
    if let Some(answer) = blight::trigger_targets(g, c, memory)
        && validate_flat_target_assignment(&c.requirements, &answer)
    {
        return Some(answer);
    }
    if let Some(answer) = spell::pump_logic::sac_one_each(g, c, memory)
        && validate_flat_target_assignment(&c.requirements, &answer)
    {
        return Some(answer);
    }
    if plan.strategy == special::Sequence::ReplaySpell
        && let Some(answer) = play::targets(g, c, memory)
        && validate_flat_target_assignment(&c.requirements, &answer)
    {
        return Some(answer);
    }
    if let Some(key) = plan.lost_keyword
        && let Some(answer) = debuff::trigger(g, c, key, memory)
    {
        return Some(answer);
    }
    if let Some(answer) = spell::protect::trigger(g, c, memory) {
        return Some(answer);
    }
    if let Some(answer) = spell::prevent::trigger(g, c, memory) {
        return Some(answer);
    }
    if let [req] = c.requirements.as_slice() {
        if plan.skip_phase
            && req
                .legal_targets
                .iter()
                .all(|t| matches!(t, Target::Player(_)))
            && let Some(target) =
                attribute::skip_target(g, c.player, &req.legal_targets, req.min_targets > 0, memory)
            && validate_flat_target_assignment(&c.requirements, &[target])
        {
            return Some(vec![target]);
        }
        let selected = if plan.suspect.is_some() {
            attribute::suspect(g, c.player, &req.legal_targets)
        } else if plan.haunt {
            merge::haunt(g, c.player, &req.legal_targets)
        } else if plan.kind
            == Some(ironsmith_core::effect_capabilities::EffectKind::EarthbendEffect)
        {
            earth::target(g, c.player, &req.legal_targets)
        } else if plan.strategy == special::Sequence::ConditionalDrain {
            backlash::damage(g, c.player, &req.legal_targets)
        } else if g.object(c.source).is_some_and(backlash::reflected) {
            backlash::aura(g, c.player, &req.legal_targets)
        } else {
            None
        };
        if let Some(id) = selected
            && validate_flat_target_assignment(&c.requirements, &[Target::Object(id)])
        {
            return Some(vec![Target::Object(id)]);
        }
    }
    if let [req] = c.requirements.as_slice()
        && req.min_targets == 0
        && req.max_targets == Some(1)
        && exile::savior(g, c.source)
    {
        let answer: Vec<_> = exile::rescue(g, c.player, &req.legal_targets, memory.profile)
            .map(Target::Object)
            .into_iter()
            .collect();
        if validate_flat_target_assignment(&c.requirements, &answer) {
            if let [Target::Object(id)] = answer.as_slice() {
                tribute::remember(g, c.player, c.source, *id, memory);
            }
            return Some(answer);
        }
    }
    if plan.strategy == special::Sequence::Blink
        && let [req] = c.requirements.as_slice()
        && let Some(id) = blink::target(g, c.player, c.source, &req.legal_targets, memory)
        && validate_flat_target_assignment(&c.requirements, &[Target::Object(id)])
    {
        return Some(vec![Target::Object(id)]);
    }
    if plan.strategy == special::Sequence::Donate
        && let [who, what] = c.requirements.as_slice()
        && let Some(answer) = donate::targets(g, c.player, &who.legal_targets, &what.legal_targets)
        && validate_flat_target_assignment(&c.requirements, &answer)
    {
        return Some(answer);
    }
    if let [req] = c.requirements.as_slice()
        && let Some(answer) = chain::target(g, c.player, plan.strategy, &req.legal_targets, memory)
        && validate_flat_target_assignment(&c.requirements, &[answer])
    {
        return Some(vec![answer]);
    }
    if let [req] = c.requirements.as_slice()
        && let Some(Some(id)) =
            exile::choice(g, c.player, c.source, &plan, Some(&req.legal_targets))
        && validate_flat_target_assignment(&c.requirements, &[Target::Object(id)])
    {
        return Some(vec![Target::Object(id)]);
    }
    let mut menu = c.clone();
    // Triggers can prompt for targets without a prior casting decision.
    if let [req] = menu.requirements.as_mut_slice()
        && req.max_targets == Some(1)
        && let Some(urgent) =
            combat::urgent_removal(g, c.player, plan.at(0), &req.legal_targets, memory.profile)
    {
        req.legal_targets.retain(|t| match t {
            Target::Object(id) => {
                urgent.contains(id)
                    || !g
                        .current_controller(*id)
                        .is_some_and(|who| g.are_opponents(c.player, who))
            }
            _ => true,
        });
    }
    for (i, r) in menu.requirements.iter_mut().enumerate() {
        let role = plan.at(i);
        let score = |t: Target| {
            if matches!(role, Role::Burn(_))
                && matches!(t, Target::Player(p) if Some(p) == plan.prefer_player && g.are_opponents(c.player,p))
            {
                50_000
            } else {
                plan.target(g, c.player, t, i)
            }
        };
        r.legal_targets.sort_by_cached_key(|&t| Reverse(score(t)));
        if role != Role::Other && r.min_targets == 0 {
            let useful = r
                .legal_targets
                .iter()
                .take_while(|&&t| score(t) > 0)
                .count();
            r.min_targets = useful.min(r.max_targets.unwrap_or(usize::MAX));
        }
    }
    let valid = |v: &Vec<Target>| validate_flat_target_assignment(&c.requirements, v);
    if let Some(answer) = fallback::targets(&menu).filter(valid) {
        return Some(answer);
    }
    for (r, original) in menu.requirements.iter_mut().zip(&c.requirements) {
        r.min_targets = original.min_targets;
    }
    fallback::targets(&menu).filter(valid)
}

fn bottom(g: &GameState, c: &SelectObjectsContext, memory: &Memory) -> Option<Vec<ObjectId>> {
    if c.source.is_some()
        || c.min == 0
        || c.max != Some(c.min)
        || c.description
            != format!(
                "Choose {} card(s) to put on the bottom of your library",
                c.min
            )
    {
        return None;
    }
    let mut hand = g.players[c.player.index()].hand.to_vec();
    let desired = hand.len().saturating_sub(c.min) / 2;
    let scry = library::Scry::new(g, c.player, memory);
    let mut lands_returned = 0;
    let mut ids = vec![];
    for _ in 0..c.min {
        let n = hand
            .iter()
            .filter(|&&id| g.object(id).is_some_and(|o| o.is_land()))
            .count();
        // PlayerControllerAi.tuckCardsViaMulligan discounts returned lands
        // again when comparing the remaining hand to its desired land count.
        let flood = n.saturating_sub(lands_returned) > desired;
        let index = hand
            .iter()
            .enumerate()
            .filter(|(_, id)| c.candidates.iter().any(|v| v.legal && v.id == **id))
            .min_by_key(|(_, id)| {
                let Some(o) = g.object(**id) else {
                    return (10, 0, 0);
                };
                if o.is_land() {
                    let copies = hand
                        .iter()
                        .filter(|&&i| g.object(i).is_some_and(|l| l.name == o.name))
                        .count() as i32;
                    let produces = outputs(&cards::features(o)).contains(&true);
                    let basic = o.supertypes.contains(&ironsmith::Supertype::Basic);
                    return (
                        if flood { i32::from(produces) } else { 9 },
                        4 * i32::from(o.is_creature()) - i32::from(basic),
                        -copies,
                    );
                }
                if scry.bottom(g, c.player, **id) {
                    return (2, -mana_value(o), 0);
                }
                if o.card_types
                    .iter()
                    .any(|k| matches!(k, CardType::Artifact | CardType::Enchantment))
                {
                    (3, mana_value(o), 0)
                } else if o.is_creature() {
                    (4, body(g, **id).value, 0)
                } else {
                    (5, mana_value(o), 0)
                }
            })?
            .0;
        let id = hand.remove(index);
        lands_returned += usize::from(g.object(id).is_some_and(|o| o.is_land()));
        ids.push(id);
    }
    (c.aggregate_constraint.is_none()
        && c.selection_satisfies_alternatives(&ids)
        && c.selection_satisfies_relation_filter(g, &ids))
    .then_some(ids)
}

pub(crate) fn objects(
    g: &GameState,
    c: &SelectObjectsContext,
    memory: &mut Memory,
) -> Option<Vec<ObjectId>> {
    // AiCostDecision for typed costs and chooseCardsForSplice.
    if let Some(ids) = cost_choice::objects(g, c) {
        return Some(ids);
    }
    // BlightAi.chooseSingleCard for the blighting player's creature.
    if let Some(ids) = blight::objects(g, c) {
        return Some(ids);
    }
    // AiController.getCardsToDiscard with DiscardUncastableAndExcess.
    if let Some(ids) = discard::any_number(g, c, memory) {
        return Some(ids);
    }
    // ComputerUtil.getCardsToDiscardFromOpponent (Duress, Thoughtseize).
    if let Some(ids) = discard::from_opponent(g, c) {
        return Some(ids);
    }
    // ChooseCardAi.chooseSingleCard for a recognized AILogic.
    if let Some(ids) = choose_card::choose(g, c, memory) {
        return Some(ids);
    }
    // LearnAi.chooseCardToLearn: the best Lesson.
    if let Some(ids) = small::lesson(g, c, memory) {
        return Some(ids);
    }
    if c.description == "Choose a creature you control to encode"
        && let Some(source) = c.source
        && Plan::current(g, source, memory).cipher
        && let Some(id) = merge::encode(
            g,
            c.player,
            c.candidates.iter().filter(|x| x.legal).map(|x| x.id),
        )
    {
        return Some(vec![id]);
    }
    if let Some(id) = tribute::legend(g, c, memory) {
        return Some(vec![id]);
    }
    if let Some(ids) = tokens::manifest_choice(g, c, memory) {
        return Some(ids);
    }
    if let Some(ids) = spell::source::choose(g, c, memory) {
        return Some(ids);
    }
    if let Some(ids) = spell::prevent::objects(g, c) {
        return Some(ids);
    }
    if let Some(ids) = play::objects(g, c, memory) {
        return Some(ids);
    }
    if let Some(ids) = payment::evidence(g, c).or_else(|| payment::exile(g, c, memory)) {
        return Some(ids);
    }
    if let Some(payment) = enlist::pay(g, c, memory) {
        return Some(payment);
    }
    if c.min == 0
        && c.cost_payment.is_none()
        && let Some(source) = c.source
        && let Some(kind) = Plan::current(g, source, memory).piles
        && let Some(answer) = piles::separate(g, c, kind)
    {
        return Some(answer);
    }
    if let Some(id) = voting::object(g, c) {
        return Some(vec![id]);
    }
    if let Some(id) = simulation::announcement::planned_card(g, c, memory) {
        return Some(vec![id]);
    }
    if let Some(ids) = equipment::swap_choice(g, c, memory) {
        return Some(ids);
    }
    if c.max == Some(1)
        && c.min <= 1
        && c.aggregate_constraint.is_none()
        && let Some(source) = c.source
        && let plan = Plan::current(g, source, memory)
        && let Some(id) = plan.discard
        && g.players[c.player.index()].hand.contains(&id)
        && c.candidates
            .iter()
            .any(|candidate| candidate.legal && candidate.id == id)
        && c.selection_satisfies_relation_filter(g, &[id])
    {
        return Some(vec![id]);
    }
    if c.max == Some(1)
        && c.min <= 1
        && c.aggregate_constraint.is_none()
        && c.private_search
        && let Some(source) = c.source
        && (Plan::current(g, source, memory).strategy == special::Sequence::Survival
            || survival::source(g, source))
        && let Some(id) = survival::select(g, c, memory)
    {
        return Some(vec![id]);
    }
    if c.max == Some(1)
        && c.min <= 1
        && c.source.is_some_and(|source| {
            Plan::current(g, source, memory).strategy == special::Sequence::Cage
        })
    {
        let mut menu = c.clone();
        menu.candidates.retain(|item| {
            item.legal
                && g.object(item.id)
                    .is_some_and(|o| o.name.as_str() == item.name)
                && exile::cage(g, c.player, item.id)
        });
        if !menu.candidates.is_empty() {
            menu.min = 1;
            menu.allow_partial_completion = false;
        }
        if let Some(choice) = fallback::objects(g, &menu) {
            return Some(choice);
        }
    }
    if c.max == Some(3)
        && c.min <= 3
        && let Some(source) = c.source
        && Plan::current(g, source, memory).strategy == special::Sequence::Intuition
        && let Some(ids) = intuition::select(g, c, source, memory)
    {
        let mut selected = c.clone();
        selected.candidates.retain(|v| ids.contains(&v.id));
        selected.min = ids.len();
        selected.allow_partial_completion = false;
        if fallback::objects(g, &selected).is_some() {
            return Some(ids);
        }
    }
    if c.max == Some(1)
        && c.min <= 1
        && c.aggregate_constraint.is_none()
        && c.source.is_some_and(|id| {
            special::activation_matches(g, id, memory, special::Sequence::GateWin)
        })
        && let Some(id) = special::gate_choice(g, c, memory)
    {
        return Some(vec![id]);
    }
    if let Some(bounds) = &c.aggregate_constraint
        && bounds.metric == ironsmith::effect::ChoiceAggregateMetric::Power
        && let Some(source) = c.source.and_then(|id| g.object(id))
        && let Some(required) = special::sacrifice_threshold(source)
        && bounds.minimum.as_ref().and_then(|v| v.constant_integer()) == Some(required)
        && let Some(ids) = special::sacrifice_group(
            g,
            c.player,
            source,
            c.candidates.iter().filter(|v| v.legal).map(|v| v.id),
            required,
        )
        && ids.len() >= c.min
        && c.max.is_none_or(|cap| ids.len() <= cap)
    {
        // Keep aggregate and relation constraints authoritative.
        let mut selected = c.clone();
        selected.candidates.retain(|v| ids.contains(&v.id));
        selected.min = ids.len();
        selected.max = Some(ids.len());
        selected.allow_partial_completion = false;
        if fallback::objects(g, &selected).is_some() {
            return Some(ids);
        }
    }
    if let Some(ids) = spell::change_zone::choose(g, c, memory) {
        return Some(ids);
    }
    if let Some(ids) = tribute::choose(g, c, memory)
        .or_else(|| tribute::discards(g, c))
        .or_else(|| discard::choose(g, c))
    {
        return Some(ids);
    }
    if let Some(id) = library::dig_choice(g, c, memory) {
        return Some(vec![id]);
    }
    if let Some(ids) = bottom(g, c, memory) {
        return Some(ids);
    }
    let mut menu = c.clone();
    let p = c.player;
    let role = c
        .source
        .map(|id| Plan::current(g, id, memory).primary)
        .unwrap_or_default();
    let cost = c.cost_payment.is_some()
        || c.source
            .is_some_and(|id| Plan::current(g, id, memory).strategy == special::Sequence::Demon)
        || matches!(role, Role::Discard | Role::Disrupt)
        || c.description.contains(" to discard")
        || c.description.contains(" to sacrifice");
    let lands = Lands::new(g, p);
    menu.candidates.sort_by_cached_key(|item| {
        let Some(o) = g.object(item.id) else { return 0 };
        if !item.legal
            || g.is_face_down(item.id)
            || (matches!(o.zone, Zone::Library | Zone::Hand)
                && (item.name != o.name.as_str() || o.owner != p))
        {
            return 0;
        }
        let v = if o.is_land() && o.zone == Zone::Library {
            lands.score(o)
        } else {
            value(g, p, item.id)
        };
        if cost && g.controller_of(o) == p {
            v
        } else {
            -v
        }
    });
    if let Some(n) = bids::discard_count(g, c) {
        menu.min = n;
        menu.allow_partial_completion = false;
        return fallback::objects(g, &menu);
    }
    if !cost
        && (c.private_search
            || c.allow_partial_completion
            || matches!(role, Role::Tutor | Role::Return | Role::Dig))
    {
        let count = menu.candidates.iter().filter(|i| i.legal).count();
        menu.min = c.max.unwrap_or(count).min(count).max(c.min);
        menu.allow_partial_completion = false;
        if let Some(v) = fallback::objects(g, &menu) {
            return Some(v);
        }
        menu.min = c.min;
        menu.allow_partial_completion = c.allow_partial_completion;
    }
    fallback::objects(g, &menu)
}

pub(crate) fn options(
    g: &GameState,
    c: &SelectOptionsContext,
    memory: &mut Memory,
) -> Option<Vec<usize>> {
    // AiController.chooseSingleReplacementEffect and aiShouldRun.
    if let Some(index) = replacement::option(g, c) {
        return Some(vec![index]);
    }
    if let Some(index) = color_choice::excess_option(g, c) {
        return Some(vec![index]);
    }
    if let Some(index) = color_choice::keyword_option(g, c, memory) {
        return Some(vec![index]);
    }
    // VentureAi rooms and dungeons, and ClashAi.chooseSinglePlayer.
    if let Some(index) = small::option(g, c, memory).or_else(|| who::clash(g, c, memory)) {
        return Some(vec![index]);
    }
    if c.max == 1
        && c.options.len() == 2
        && let Some(source) = c.source
        && let Some(loss) = Plan::current(g, source, memory).repeat_penalty
        && let Some(index) = process::payment(g, c.player, loss, memory)
        && c.options.iter().any(|o| o.legal && o.index == index)
    {
        return Some(vec![index]);
    }
    if !c.reselect_targets.is_empty() {
        return who::defender(g, c).map(|index| vec![index]);
    }
    if let Some(index) = spell::protect::option(g, c, memory) {
        return Some(vec![index]);
    }
    if let Some(index) = endure::option(g, c, memory)
        .or_else(|| name_exceptions::fabricate_option(g, c, memory))
    {
        return Some(vec![index]);
    }
    if let Some(answer) = play::reveal_miracle(g, c, memory) {
        return Some(answer);
    }
    if let Some(source) = c.source
        && let Some(index) = mana_order::hybrid(g, c, &mana_order::targets(memory, source))
    {
        return Some(vec![index]);
    }
    if let Some(index) = tokens::defender(g, c) {
        return Some(vec![index]);
    }
    if let Some(index) = merge::top(g, c).or_else(|| merge::copy(g, c, memory)) {
        return Some(vec![index]);
    }
    // BondAi chooses the first highest-valued creature. Options
    // keep their original IDs even when labels are identical.
    if !c.soulbond_partners.is_empty() {
        return Some(
            c.options
                .iter()
                .filter(|o| o.legal)
                .filter_map(|o| {
                    let &id = c.soulbond_partners.get(o.index)?;
                    Some((o.index, body(g, id).value))
                })
                .min_by_key(|(_, v)| std::cmp::Reverse(*v))
                .map(|(index, _)| index)
                .into_iter()
                .collect(),
        );
    }
    if let Some(index) = voting::option(g, c, memory) {
        return Some(vec![index]);
    }
    if let Some(index) = bids::secret(g, c, memory).or_else(|| special::riot(g, c)) {
        return Some(vec![index]);
    }
    if let Some(i) = counter_choice::option(g, c).or_else(|| chance::option(c, memory)) {
        return Some(vec![i]);
    }
    // The cost and the keyword instruction both use the same payable menu.
    if c.max == 1
        && c.options
            .iter()
            .any(|o| o.description == "Exile three cards from your graveyard")
        && let Some(food) = c
            .options
            .iter()
            .find(|o| o.legal && o.description == "Sacrifice a Food")
    {
        return Some(vec![food.index]);
    }
    if let Some(answer) = optional::select(g, c) {
        return Some(answer);
    }
    let mut menu = c.clone();
    let mut plan = c
        .source
        .map(|id| Plan::current(g, id, memory))
        .unwrap_or_default();
    if let Some(index) = generic::enters(g, c)
        .or_else(|| plan.generic.and_then(|policy| policy.select(g, c, memory)))
    {
        return Some(vec![index]);
    }
    if let Some(index) = tribe::option(g, c, memory, &plan).or_else(|| kinds::option(g, c, memory))
    {
        return Some(vec![index]);
    }
    if let Some(kind) = plan.piles
        && let Some(index) = piles::option(g, c, kind)
    {
        return Some(vec![index]);
    }
    if let Some(index) = binary::option(g, c, memory, &plan) {
        return Some(vec![index]);
    }
    if plan.strategy == special::Sequence::MultipleChoice && c.max == 1 {
        // ChoosePlayerEffect exposes the legal players as named options.
        let choice = opponents(g, c.player)
            .filter_map(|op| {
                let option = c.options.iter().find(|v| {
                    v.legal
                        && if c.player_choices.is_empty() {
                            v.description == op.name.as_str()
                        } else {
                            c.player_choices.get(v.index) == Some(&op.id)
                        }
                })?;
                special::weakest_body(g, op.id).map(|v| (v, option.index))
            })
            .max_by_key(|(value, _)| *value);
        if let Some((_, index)) = choice {
            return Some(vec![index]);
        }
    }
    if let Some(chooser) = plan.fighter_chooser
        && let Some(option) = c
            .options
            .iter()
            .find(|v| v.legal && c.player_choices.get(v.index) == Some(&chooser))
    {
        return Some(vec![option.index]);
    }
    if let Some(index) = who::option(g, c) {
        return Some(vec![index]);
    }
    let modal = !plan.modes.is_empty() && c.options.len() == plan.modes.len();
    if !modal && !c.options.iter().any(|o| o.object_id.is_some()) {
        return None;
    }
    menu.options.sort_by_cached_key(|o| {
        if modal {
            return if plan.chosen.contains(&o.index) {
                -100000
            } else {
                0
            };
        }
        -o.object_id.map_or(0, |id| value(g, c.player, id))
    });
    let answer = modal
        .then(|| plan.announcement.modes(c))
        .flatten()
        .or_else(|| fallback::options(&menu))?;
    if modal && let Some(id) = c.source {
        plan.chosen = answer.clone();
        memory.intent = Some((g.object(id).map_or(id, |o| o.stable_id.object_id()), plan));
    }
    Some(answer)
}

// ExploreAi counts mana-producing cards in hand and on the battlefield,
// including tapped sources. The keyword already moved revealed lands to hand.
fn explore(g: &GameState, p: PlayerId, source: ObjectId, memory: &Memory) -> bool {
    let who = &g.players[p.index()];
    let Some(&id) = who.library.last() else {
        return false;
    };
    if memory.revealed_top != Some((source, id, g.library_top_revision(p)))
        && !g.is_publicly_revealed_hidden_card(id)
        && g.known_library_positions(p, p).get(&id) != Some(&(0, 0))
    {
        return false;
    }
    let Some(card) = g.object(id) else {
        return false;
    };
    if card.is_land() {
        return false;
    }
    let mut available = 0;
    let mut lands = 0;
    let mut held = false;
    for &src in who.hand.iter().chain(g.battlefield.iter()) {
        let Some(o) = g.object(src) else { continue };
        if g.controller_of(o) != p || g.is_face_down(src) {
            continue;
        }
        if o.abilities.iter().any(|a| a.is_mana_ability())
            || (o.is_land() && outputs(&cards::features(o)).contains(&true))
        {
            available += 1;
            if o.is_land() {
                if o.zone == Zone::Hand {
                    held = true
                } else {
                    lands += 1
                }
            }
        }
    }
    let settings = memory.profile.settings();
    (!held && lands <= settings.explore_lands)
        || mana_value(card) - settings.explore_diff >= available
}

pub(crate) fn boolean(g: &GameState, c: &BooleanContext, memory: &mut Memory) -> bool {
    if !c.can_accept {
        return false;
    }
    // The engine offers encoding only when a recipient exists.
    if c.description
        .ends_with(" encoded on a creature you control?")
        && let Some(source) = c.source
        && Plan::current(g, source, memory).cipher
    {
        return true;
    }
    if let Some(affected) = c.friend_candidate {
        return !g.are_opponents(c.player, affected);
    }
    if let Some(decision) = chance::confirm(g, c).or_else(|| bids::confirm(g, c, memory)) {
        return decision;
    }
    if c.private_acceptance {
        return false;
    }
    if c.description == "Exert this creature as it attacks"
        && let Some(id) = c.source
    {
        return exert::choose(g, c.player, id, memory.exert_aggressive);
    }
    if let Some([main, other]) = &c.revealed_piles {
        return piles::pick(g, main, other, false, false) == 1;
    }
    let Some(id) = c.source else { return false };
    // LearnAi's rummage and MustBlockAi's optional Provoke trigger.
    if let Some(answer) = small::confirm(g, c) {
        return answer;
    }
    if let Some(answer) = spell::prevent::confirm(g, c) {
        return answer;
    }
    if let Some(answer) = choose_card::confirm(g, c, memory) {
        return answer;
    }
    if let Some(answer) = play::confirm(g, c, memory) {
        return answer;
    }
    // PlayerControllerAi.chooseBinary UntapOrLeaveTapped, then UntapAi for
    // an optional trigger.
    if let Some(answer) = spell::untap::untap_step(g, c)
        .or_else(|| spell::untap::confirm(g, c.player, id, memory))
    {
        return answer;
    }
    if let Some(answer) = counters_all::confirm(g, c.player, id)
        .or_else(|| charge::confirm(g, c.player, id, memory))
        .or_else(|| spell::change_zone_all::confirm(g, c.player, id))
    {
        return answer;
    }
    if let Some(answer) = pending::confirm(g, c.player, id, memory)
        .or_else(|| barrens::confirm(g, id))
        .or_else(|| discard::confirm(g, c))
        .or_else(|| counter_choice::graft(g, c.player, id))
        .or_else(|| tribute::confirm(g, c))
        .or_else(|| tokens::confirm(g, c.player, id))
        .or_else(|| copy::confirm(g, c.player, id))
    {
        return answer;
    }
    if let Some(source) = g.object(id)
        && let Some(required) = special::sacrifice_threshold(source)
    {
        return special::sacrifice_group(
            g,
            c.player,
            source,
            g.battlefield.iter().copied(),
            required,
        )
        .is_some();
    }
    let plan = Plan::current(g, id, memory);
    let p = c.player;
    if let Some(answer) = plan
        .generic
        .and_then(|policy| policy.accept(g, p, id, memory))
    {
        return answer;
    }
    if let Some(loss) = plan.repeat_penalty {
        return process::payment(g, p, loss, memory).is_some();
    }
    if plan.self_transform {
        return state::confirm(g, p, id);
    }
    if let Some(change) = plan.reselect {
        return change.willing(g, p, id, false);
    }
    if let Some(dig) = plan.consult
        && let Some(answer) = dig.confirm(g, p, memory)
    {
        return answer;
    }
    if let Some(activate) = plan.suspect {
        return activate;
    }
    if plan.skip_phase {
        return true;
    }
    if plan.reorder_top && plan.shuffle {
        return library::shuffle(g, p, id, memory);
    }
    if plan.strategy == special::Sequence::MultipleChoice {
        return opponents(g, p).any(|op| special::weakest_body(g, op.id).is_some());
    }
    match plan.strategy {
        special::Sequence::Demon => return combat::sacrifice_to_tap(g, p, id),
        special::Sequence::Blink => {
            let Some(spec) = plan.exile_target.as_ref() else {
                return false;
            };
            let mut targets = ironsmith::game_loop::compute_legal_targets(g, spec, p, Some(id));
            if let Some(entry) = g
                .stack
                .iter()
                .rev()
                .find(|s| s.object_id == id || s.ability_id == Some(id))
                && !entry.targets.is_empty()
            {
                targets.retain(|t| entry.targets.contains(t));
            }
            return blink::target(g, p, id, &targets, &mut memory.clone()).is_some();
        }
        special::Sequence::Cage => {
            let who = &g.players[p.index()];
            return who
                .hand
                .iter()
                .chain(who.graveyard.iter())
                .any(|&id| exile::cage(g, p, id));
        }
        special::Sequence::ChainOfAcid => return chain::safe_exchange(g, p),
        // CopySpellAbilityAi.confirmAction always accepts this copy.
        special::Sequence::ChainOfSmog => return true,
        _ => (),
    }
    if let Some(target) = exile::choice(g, p, id, &plan, None) {
        return target.is_some();
    }
    if plan.kind == Some(ironsmith_core::effect_capabilities::EffectKind::ExploreEffect) {
        return explore(g, p, id, memory);
    }
    match plan.primary {
        Role::Draw => g.players[p.index()].library.len() > 1,
        Role::Discard => opponents(g, p).any(|o| !o.hand.is_empty()),
        Role::Counter => g.stack.iter().any(|s| g.are_opponents(p, s.controller)),
        Role::Ritual | Role::Other => false,
        Role::Destroy | Role::Exile | Role::Steal | Role::Bounce | Role::Tap | Role::Shrink => {
            g.battlefield.iter().any(|&x| {
                g.object(x)
                    .is_some_and(|o| g.are_opponents(p, g.controller_of(o)) && !o.is_land())
            })
        }
        _ => true,
    }
}

/// Prove the total price (including fixed colors and multiple X symbols)
/// through IronSmith. A count of untapped lands misses mana rocks, floating
/// mana and lands which produce more than one mana.
pub(super) fn payable_x(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    limit: u32,
    memory: Option<&mut Memory>,
) -> Option<u32> {
    use ironsmith::{costs::PaymentReason, mana_payment::ManaPaymentRequest};
    let card = g.object(id)?;
    if card.zone == Zone::Battlefield {
        return None;
    }
    let cost = card.mana_cost.as_deref().filter(|cost| cost.has_x())?;
    let request = ManaPaymentRequest::new(p, id, PaymentReason::CastSpell, cost.clone())
        .with_spend_policy(g.mana_spend_policy_for_cast(p, Some(id)));
    Some(maximum_x(g, request, limit, memory))
}

pub(super) fn maximum_x(
    g: &GameState,
    request: ironsmith::mana_payment::ManaPaymentRequest,
    limit: u32,
    mut memory: Option<&mut Memory>,
) -> u32 {
    use ironsmith::mana_payment::plan_first_mana_payment;
    // determineLeftoverMana tests increasing X, stopping at the first
    // failed payment. isManaSourceReserved takes a roll for each source
    // it visits, even for profiles with 100% reservation chance.
    let mut top = 0;
    let mut sources = 0;
    for x in 1..=limit.min(99) {
        let plan = plan_first_mana_payment(g, &request.clone().with_x(x));
        if let Ok(payment) = &plan {
            sources = payment.mana_ability_steps.len()
        } else if x == 1 && memory.is_some() {
            // A failed first increment still visited the sources
            // covering the non-X portion of the cost.
            sources = plan_first_mana_payment(g, &request.clone().with_x(0))
                .map_or(0, |payment| payment.mana_ability_steps.len());
        }
        // On exhaustion the last affordable sources were revisited.
        if let Some(rng) = memory.as_deref_mut() {
            for _ in 0..sources {
                let _reserve = rng.percent_roll();
            }
        }
        if plan.is_err() {
            break;
        }
        top = x;
    }
    top
}

pub(crate) fn number(g: &GameState, c: &NumberContext, memory: &mut Memory) -> u32 {
    if c.min >= c.max {
        return c.min;
    }
    if let Some(answer) = ritual::counters(g, c, memory) {
        return answer;
    }
    if let Some(answer) = bids::choose(g, c, memory) {
        return answer.clamp(c.min, c.max);
    }
    if let Some(answer) = spell::one_card::number(g, c) {
        return answer.clamp(c.min, c.max);
    }
    if !c.is_x_value {
        return c.min;
    }
    if let Some(id) = c.source
        && let plan = Plan::current(g, id, memory)
        && let Some(x) = plan.announcement.x.or(plan.pay_x)
        && (c.min..=c.max).contains(&x)
    {
        return x;
    }
    let fixed = c
        .source
        .and_then(|id| g.object(id))
        .filter(|o| o.mana_cost.as_ref().is_some_and(|cost| cost.has_x()))
        .map_or(0, |o| mana_value(o) as u32);
    let cap = c
        .source
        .and_then(|id| payable_x(g, c.player, id, c.max, None))
        .unwrap_or_else(|| {
            c.max.min(
                (crate::interaction::mana_up(g, c.player.index()) as u32).saturating_sub(fixed),
            )
        });
    let role = c
        .source
        .map(|id| Plan::current(g, id, memory).primary)
        .unwrap_or_default();
    let mana = if role == Role::Draw {
        cap.min(g.players[c.player.index()].library.len().saturating_sub(1) as u32)
    } else {
        cap
    };
    mana.clamp(c.min, c.max)
}

pub(crate) fn colors(g: &GameState, c: &ColorsContext, memory: &Memory) -> Option<Vec<Color>> {
    if let Some(color) = nyx::color(g, c) {
        return Some(vec![color]);
    }
    if let Some(answer) = color_choice::colors(g, c, memory) {
        return Some(answer);
    }
    // PlayerControllerAi.chooseColor uses hand colors. For mana
    // abilities it also counts spells owned by the actor on the stack.
    // Forge chooses the most prominent color *before* checking options.
    if c.count == 1 || c.same_color {
        let mana = c.source.and_then(|id| g.object(id)).is_some_and(|o| {
            o.abilities.iter().any(|a| a.is_mana_ability())
                || o.spell_effect
                    .as_deref()
                    .is_some_and(|program| Plan::from_program(program).primary == Role::Ritual)
        });
        let stack = g.stack.iter().filter_map(|s| {
            if !mana || s.ability_id.is_some() || g.is_face_down(s.object_id) {
                return None;
            }
            g.object(s.object_id)
                .filter(|o| o.owner == c.player && o.zone == Zone::Stack)
        });
        let hand = g.players[c.player.index()]
            .hand
            .iter()
            .filter_map(|&id| g.object(id));
        let mut counts = [0usize; 5];
        for o in hand.chain(stack) {
            for (n, color) in counts.iter_mut().zip(Color::ALL) {
                *n += usize::from(o.colors().contains(color));
            }
        }
        let colors = c.available_colors.as_deref().unwrap_or(&Color::ALL);
        let prominent = Color::ALL
            .into_iter()
            .zip(counts)
            .min_by_key(|(_, n)| Reverse(*n))?
            .0;
        let chosen = if colors.contains(&prominent) {
            prominent
        } else {
            // ColorSet.iterator() follows the printed order of each
            // combination (e.g. RW, GU, RWB), independent of menu order.
            use Color::*;
            let mask = Color::ALL
                .iter()
                .enumerate()
                .fold(0, |m, (i, c)| m | (usize::from(colors.contains(c)) << i));
            match mask {
                0 => return None,
                2 | 6 | 10 | 11 | 14 | 30 => Blue,
                4 | 12 | 20 | 22 | 28 | 29 => Black,
                8 | 9 | 13 | 24 | 25 | 27 => Red,
                16 | 17 | 18 | 19 | 23 | 26 => Green,
                _ => White,
            }
        };
        let mut prompt = c.clone();
        prompt.available_colors = Some(vec![chosen]);
        return fallback::colors(&prompt);
    }
    let lands = Lands::new(g, c.player);
    let mut choice = c.clone();
    let mut palette = c
        .available_colors
        .clone()
        .unwrap_or_else(|| Color::ALL.to_vec());
    palette.sort_by_cached_key(|&color| {
        let i = Color::ALL.iter().position(|&k| k == color).unwrap_or(5);
        let need = g.players[c.player.index()]
            .hand
            .iter()
            .filter(|&&id| g.object(id).is_some_and(|o| o.colors().contains(color)))
            .count() as i32;
        Reverse(100 * need / (1 + lands.supply[i]))
    });
    choice.available_colors = Some(palette);
    fallback::colors(&choice)
}

pub(super) fn adverse(k: &Counter) -> bool {
    matches!(
        k,
        Counter::MinusOneMinusOne
            | Counter::MinusZeroMinusOne
            | Counter::MinusZeroMinusTwo
            | Counter::MinusTwoMinusOne
            | Counter::MinusTwoMinusTwo
            | Counter::MinusOneMinusZero
            | Counter::Age
            | Counter::Doom
            | Counter::Gold
            | Counter::Music
            | Counter::Pupa
            | Counter::Paralyzation
            | Counter::Sleep
            | Counter::Slumber
            | Counter::Incarnation
            | Counter::Finality
            | Counter::Stun
            | Counter::Poison
    ) || matches!(k,Counter::Named(n) if matches!(n.as_str(),"bribery"|"shell"|"sleight"|"wage"|"rust"))
}
pub(crate) fn counters(g: &GameState, c: &CountersContext) -> Option<Vec<(Counter, u32)>> {
    cost_choice::counters(g, c).or_else(|| counter_choice::remove(g, c))
}
pub(crate) fn distribute(
    g: &GameState,
    c: &DistributeContext,
    memory: &Memory,
) -> Option<Vec<(Target, u32)>> {
    distribute_with_trial(g, c, memory, None)
}

pub(super) fn distribute_with_trial(
    g: &GameState,
    c: &DistributeContext,
    memory: &Memory,
    trial: Option<&simulation::Trial>,
) -> Option<Vec<(Target, u32)>> {
    if let Some(split) = cost_choice::distribute(g, c) {
        return Some(split);
    }
    if c.min_per_target == 0
        && c.description
            .starts_with(&format!("Assign {} combat damage from ", c.total))
    {
        return combat_distribution(g, c);
    }
    let plan = c
        .source
        .map(|id| Plan::current(g, id, memory))
        .unwrap_or_default();
    // DamageDealAi records its division while choosing the targets.
    if !plan.division.is_empty()
        && plan.division.len() == c.targets.len()
        && plan
            .division
            .iter()
            .all(|&(t, n)| n >= c.min_per_target && c.targets.iter().any(|v| v.target == t))
        && plan.division.iter().map(|(_, n)| n).sum::<u32>() == c.total
    {
        return Some(plan.division.clone());
    }
    // PossibleTargetSelector assigns the entire remainder to the first card
    // in selection order. Revalidate that order against the actual prompt.
    if plan.distributed_counters
        && let Some(targets) = trial
            .and_then(|trial| trial.recording(g, c.player, c.source?))
            .and_then(|a| a.targets)
            .or(plan.announcement.targets)
        && let Ok(n @ 1..) = u32::try_from(targets.len())
        && targets.len() == c.targets.len()
        && targets.iter().enumerate().all(|(i, target)| {
            matches!(target, Target::Object(_))
                && !targets[..i].contains(target)
                && c.targets.iter().any(|t| t.target == *target)
        })
        && c.total / n >= c.min_per_target
    {
        return Some(
            targets
                .into_iter()
                .enumerate()
                .map(|(i, t)| (t, c.total / n + if i == 0 { c.total % n } else { 0 }))
                .collect(),
        );
    }
    let r = plan.primary;
    let mut menu = c.clone();
    menu.targets
        .sort_by_cached_key(|v| Reverse(r.target(g, c.player, v.target, 0)));
    let mut split = fallback::distribute(&menu)?;
    if matches!(r, Role::Burn(_)) && c.min_per_target > 0 && !split.is_empty() {
        let mut left = split[0].1 - c.min_per_target;
        split[0].1 = c.min_per_target;
        for (t, n) in &mut split {
            if let Target::Object(id) = *t {
                let need = (body(g, id).life.max(0) as u32).saturating_sub(*n);
                if need <= left {
                    *n += need;
                    left -= need
                }
            }
        }
        split[0].1 += left;
    }
    Some(split)
}

// Name a demonstrated threat. A deck list is not evidence that the opponent
// has a particular card in their hand or at the top of their library.
pub(crate) fn card_name(
    g: &GameState,
    c: &TextInputContext,
    memory: &mut Memory,
) -> Option<String> {
    if c.source
        .and_then(|id| g.object(id))
        .is_some_and(special::limits_named_abilities)
        && let Some(name) = special::activated_threat(g, c, memory)
    {
        return Some(name);
    }
    if c.source
        .is_some_and(|id| special::activation_matches(g, id, memory, special::Sequence::Scroll))
        && let Some((name, _)) = special::common_name(g, c.player)
        && c.allows_card_name(g, name)
    {
        return Some(name.to_owned());
    }
    if let Some(name) = color_choice::card_name(g, c, memory) {
        return Some(name);
    }
    g.battlefield
        .iter()
        .chain(opponents(g, c.player).flat_map(|foe| foe.graveyard.iter()))
        .copied()
        .filter(|&id| !g.is_face_down(id))
        .filter_map(|id| g.object(id).map(|o| (id, o)))
        .filter(|(_, o)| {
            g.are_opponents(c.player, o.owner)
                && !o.is_land()
                && c.allows_card_name(g, o.name.as_str())
        })
        .max_by_key(|(id, _)| value(g, c.player, *id))
        .map(|(_, o)| o.name.to_string())
}
