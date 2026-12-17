// SPDX-License-Identifier: GPL-3.0-or-later
//! AnimateAi: phase restrictions, the animated copy and target choice for
//! an ability that turns a permanent into a creature. See NOTICE.md.
use super::*;
use ironsmith::{
    Effect, Modification, Until, Value,
    ability::{ActivatedAbility, ActivationTiming},
    combat_state::AttackTarget,
    effects::{EffectContext, ResolvedTarget, continuous::ApplyContinuousEffect},
    object::CounterType,
    resolution::ResolutionProgram,
};

pub(super) struct Animation<'a> {
    apply: &'a ApplyContinuousEffect,
}

impl<'a> Animation<'a> {
    /// A single continuous effect that adds the creature type
    /// (Forge's Animate with Types$ Creature).
    pub(super) fn inspect(program: &'a ResolutionProgram) -> Option<Self> {
        let [segment] = program.segments.as_slice() else {
            return None;
        };
        let [one] = segment.default_effects.as_slice() else {
            return None;
        };
        let apply = cards::instruction(one).downcast_ref::<ApplyContinuousEffect>()?;
        let animation = Self { apply };
        let creature = animation
            .modifications()
            .any(|m| matches!(m, Modification::AddCardTypes(t) if t.contains(&CardType::Creature)));
        creature.then_some(animation)
    }

    fn modifications(&self) -> impl Iterator<Item = &'a Modification> {
        self.apply
            .modification
            .iter()
            .chain(&self.apply.additional_modifications)
    }

    fn targeted(&self) -> bool {
        self.apply
            .target_spec
            .as_ref()
            .is_some_and(|t| t.is_target())
    }

    fn permanent(&self) -> bool {
        self.apply.until == Until::Forever
    }

    fn until_next_turn(&self) -> bool {
        self.apply.until == Until::YourNextTurn
    }

    fn stats(&self) -> Option<(&'a Value, &'a Value)> {
        self.modifications().find_map(|m| match m {
            Modification::SetPowerToughness {
                power, toughness, ..
            } => Some((power, toughness)),
            _ => None,
        })
    }

    // AILogic$ PTByCMC: power and toughness equal to the target's mana value.
    fn by_mana_value(&self) -> bool {
        self.stats()
            .is_some_and(|(power, _)| matches!(power.unhinted(), Value::ManaValueOf(_)))
    }

    // AILogic$ ValuableAttackerOrBlocker: a noncreature artifact we control
    // becomes an artifact creature.
    fn artifact_helper(&self) -> bool {
        let Some(spec) = self.apply.target_spec.as_ref().filter(|t| t.is_target()) else {
            return false;
        };
        let spec = match spec.base() {
            ironsmith::ChooseSpec::Target(inner) => inner.base(),
            other => other,
        };
        let ironsmith::ChooseSpec::Object(filter) = spec else {
            return false;
        };
        filter.card_types == [CardType::Artifact]
            && filter.excluded_card_types.contains(&CardType::Creature)
            && filter.controller == Some(ironsmith::PlayerFilter::You)
            && self.modifications().any(
                |m| matches!(m, Modification::AddCardTypes(t) if t.contains(&CardType::Artifact)),
            )
    }

    fn keywords(&self) -> impl Iterator<Item = Key> + 'a {
        self.apply
            .modification
            .iter()
            .chain(&self.apply.additional_modifications)
            .filter_map(|m| match m {
                Modification::AddAbility(grant) => Some(grant.id()),
                _ => None,
            })
    }

    /// LKI copy of `object` after the animation resolves.
    fn copy(
        &self,
        g: &GameState,
        p: PlayerId,
        source: ObjectId,
        object: ObjectId,
    ) -> Option<GameState> {
        let apply = self.fixed(g, object);
        self.resolve(g, p, source, object, &Effect::new(apply))
    }

    // AnimateAi.becomeAnimated computes the values before the copy is
    // animated. PTByCMC reads the mana value of the animated card.
    fn fixed(&self, g: &GameState, object: ObjectId) -> ApplyContinuousEffect {
        let mut apply = self.apply.clone();
        let mana_value = g.object(object).map_or(0, mana_value);
        for m in apply
            .modification
            .iter_mut()
            .chain(&mut apply.additional_modifications)
        {
            if let Modification::SetPowerToughness {
                power, toughness, ..
            } = m
            {
                for v in [power, toughness] {
                    if matches!(v.unhinted(), Value::ManaValueOf(_)) {
                        *v = Value::Fixed(mana_value);
                    }
                }
            }
        }
        apply
    }

    /// Forge's evasion keywords are CantBlockBy static abilities, which
    /// apply only to cards in play. AiAttackController therefore treats
    /// the LKI copy as blockable by anything. Its other keywords remain.
    fn blockable_copy(
        &self,
        g: &GameState,
        p: PlayerId,
        source: ObjectId,
        object: ObjectId,
    ) -> Option<GameState> {
        let mut apply = self.fixed(g, object);
        if apply.modification.as_ref().is_some_and(evasion) {
            return None;
        }
        apply.additional_modifications.retain(|m| !evasion(m));
        self.resolve(g, p, source, object, &Effect::new(apply))
    }

    fn resolve(
        &self,
        g: &GameState,
        p: PlayerId,
        source: ObjectId,
        object: ObjectId,
        effect: &Effect,
    ) -> Option<GameState> {
        let mut trial = simulation::observation(g, p);
        let mut chooser = ironsmith::decision::SelectFirstDecisionMaker;
        let mut ctx = EffectContext::new(source, p, &mut chooser);
        if self.targeted() {
            ctx = ctx.with_targets(vec![ResolvedTarget::Object(object)]);
        }
        ironsmith::effects::execute_effect(&mut trial, effect, &mut ctx).ok()?;
        trial
            .calculated_card_types(object)
            .contains(&CardType::Creature)
            .then_some(trial)
    }
}

fn evasion(m: &Modification) -> bool {
    matches!(m, Modification::AddAbility(grant) if matches!(
        grant.id(),
        Key::Flying | Key::Fear | Key::Horsemanship | Key::Intimidate | Key::Landwalk | Key::Protection | Key::Skulk
    ))
}

fn has(g: &GameState, id: ObjectId, key: Key) -> bool {
    g.current_abilities(id).is_some_and(|all| {
        all.iter()
            .any(|a| matches!(&a.kind, AbilityKind::Static(s) if s.id() == key))
    })
}

fn stat_total(g: &GameState, id: ObjectId) -> i32 {
    g.calculated_power(id).unwrap_or(0) + g.calculated_toughness(id).unwrap_or(0)
}

fn attacking(g: &GameState, id: ObjectId) -> bool {
    g.combat
        .as_ref()
        .is_some_and(|c| c.attackers.iter().any(|a| a.creature == id))
}

/// ComputerUtilCard.doesSpecifiedCreatureAttackAI with only the given
/// attacker. CombatUtil.canAttack refuses after declare attackers.
pub(super) fn attacks(trial: &GameState, p: PlayerId, id: ObjectId, memory: &mut Memory) -> bool {
    if trial.turn.phase != Phase::Beginning
        && trial.turn.phase != Phase::FirstMain
        && !(trial.turn.phase == Phase::Combat
            && matches!(
                trial.turn.step,
                None | Some(Step::BeginCombat | Step::DeclareAttackers)
            ))
    {
        return false;
    }
    if !trial
        .object(id)
        .is_some_and(|o| ironsmith::rules::combat::can_attack(o, trial))
    {
        return false;
    }
    let Some(foe) = multiplayer::preferred(trial, p, true, memory) else {
        return false;
    };
    let menu = AttackersContext::new(
        p,
        vec![AttackerOptionContext {
            creature: id,
            creature_name: String::new(),
            must_attack: false,
            valid_targets: vec![AttackTarget::Player(foe)],
        }],
    );
    !combat::declare(trial, &menu, foe, None, memory).is_empty()
}

/// ComputerUtilCard.doesSpecifiedCreatureBlock against the declared
/// attackers. Our other untapped creatures are also available.
pub(super) fn blocks(trial: &GameState, p: PlayerId, id: ObjectId, memory: &mut Memory) -> bool {
    let options = trial
        .combat
        .iter()
        .flat_map(|c| &c.attackers)
        .map(|a| {
            let attacker = a.creature;
            let valid_blockers = trial
                .battlefield
                .iter()
                .copied()
                .filter(|&b| {
                    trial.current_controller(b) == Some(p)
                        && !trial.is_tapped(b)
                        && trial.can_block(b)
                        && trial.calculated_card_types(b).contains(&CardType::Creature)
                        && combat::legal_block(trial, attacker, b)
                })
                .map(|b| (b, String::new()))
                .collect();
            BlockerOptionContext {
                attacker,
                attacker_name: String::new(),
                valid_blockers,
                min_blockers: trial
                    .object(attacker)
                    .map_or(1, |o| {
                        ironsmith::rules::combat::minimum_blockers_with_game(o, trial)
                    })
                    .max(1),
            }
        })
        .collect();
    combat::blockers(trial, &BlockersContext::new(p, options), memory)
        .iter()
        .any(|b| b.blocker == id)
}

/// AnimateAi.checkPhaseRestrictions without a stack response.
fn phase_allows(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    a: &Animation,
    sorcery: bool,
    logic: bool,
) -> bool {
    let ours = g.turn.active_player == p;
    let permanent = a.permanent();
    let begin_combat = g.turn.phase == Phase::Combat && g.turn.step == Some(Step::BeginCombat);
    if ours && !begin_combat && !sorcery && !permanent {
        return false;
    }
    if !ours
        && !permanent
        && (g.turn.step != Some(Step::DeclareAttackers)
            || g.combat.as_ref().is_some_and(|c| {
                !c.attackers
                    .iter()
                    .any(|x| x.target == AttackTarget::Player(p))
            }))
    {
        return false;
    }
    if g.turn.phase == Phase::NextMain && !permanent && !a.until_next_turn() {
        return false;
    }
    let next = g
        .turn_store
        .extra_turns
        .last()
        .copied()
        .or_else(|| g.next_player_in_game_after(g.turn.active_player));
    let potential_blocker = a.until_next_turn() && next != Some(p) && g.battlefield.contains(&id);
    let foe = weakest(g, p);
    let threatened = g.battlefield.iter().any(|&b| {
        g.current_controller(b) == Some(foe.id)
            && g.calculated_card_types(b).contains(&CardType::Creature)
    });
    !(ours
        && g.players[p.index()].life < 6
        && foe.life > 6
        && threatened
        && !logic
        && !permanent
        && !potential_blocker)
}

/// AnimateAi.checkApiLogic for Defined$ Self.
fn defined_self(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    a: &Animation,
    sorcery: bool,
    memory: &mut Memory,
) -> bool {
    let ours = g.turn.active_player == p;
    let creature = g.calculated_card_types(id).contains(&CardType::Creature);
    let tapped = g.is_tapped(id);
    let haste = a.keywords().any(|k| k == Key::Haste);
    let sick = g.is_summoning_sick(id) && !has(g, id, Key::Haste);
    let equipping = g.object(id).is_some_and(|o| {
        o.attached_to.is_some() && o.subtypes.contains(&ironsmith::Subtype::Equipment)
    });
    let mut flag = !creature && !tapped && (!sick || haste || !ours) && !equipping;
    // Creatures that could be improved, like Figure of Destiny.
    if !flag && creature && (a.permanent() || (!tapped && !sick)) {
        let fixed = |v: Option<&Value>| v.and_then(|v| v.constant_integer()).unwrap_or(-5) as i32;
        let (power, toughness) = a.stats().unzip();
        if a.keywords().any(|k| !has(g, id, k)) {
            flag = true;
        }
        if fixed(power) + fixed(toughness) > stat_total(g, id) && (!tapped || attacking(g, id)) {
            flag = true;
        }
    }
    if !sorcery && !a.permanent() {
        let Some(trial) = a.copy(g, p, id, id) else {
            return false;
        };
        if ours
            && !a
                .blockable_copy(g, p, id, id)
                .is_some_and(|bare| attacks(&bare, p, id, memory))
        {
            return false;
        }
        if !ours && !blocks(&trial, p, id, memory) {
            return false;
        }
        if stat_total(&trial, id) > stat_total(g, id)
            && !memory.animated.contains(&id)
            && (!tapped || attacking(g, id))
        {
            flag = true;
        }
    }
    if flag {
        memory.animated.push(id);
    }
    flag
}

/// ComputerUtilMana.canPayManaCost without the sources held for main 2.
/// Forge forgets the held sources in main 2 and cleanup.
fn payable(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    act: &ActivatedAbility,
    memory: &Memory,
) -> bool {
    use ironsmith::{
        costs::PaymentReason,
        mana_payment::{ManaPaymentRequest, plan_first_mana_payment},
    };
    let Some(mana) = act.mana_cost.costs().iter().find_map(|c| c.mana_cost_ref()) else {
        return true;
    };
    let reason = PaymentReason::ActivateAbility;
    let mut req = ManaPaymentRequest::new(p, id, reason, mana.clone())
        .with_spend_policy(g.mana_spend_policy_for_reason(p, Some(id), reason));
    if barrens::before_main2(g) {
        req.preferences
            .excluded_sources
            .extend_from_slice(&memory.held);
    }
    plan_first_mana_payment(g, &req).is_ok()
}

/// AnimateAi.animateTgtAI for an animation into a creature.
fn target(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    act: &ActivatedAbility,
    a: &Animation,
    plan: &mut Plan,
    memory: &mut Memory,
) -> bool {
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        &act.effects,
        p,
        Some(id),
        None,
    );
    let [req] = reqs.as_slice() else {
        return false;
    };
    if req.max_targets == Some(0) {
        return true;
    }
    let always = act.is_loyalty_ability
        && req.min_targets == 0
        && costs::components(act.mana_cost.costs())
            .iter()
            .any(|x| matches!(x, costs::Part::PutCounter(CounterType::Loyalty)));
    let mut list: Vec<ObjectId> = req
        .legal_targets
        .iter()
        .filter_map(|t| match t {
            Target::Object(o) if g.battlefield.contains(o) => Some(*o),
            _ => None,
        })
        .collect();
    if list.is_empty() && !always {
        return false;
    }
    // Card.hashCode is the card id, so the HashMap of candidates
    // iterates in creation order for these small boards.
    list.sort();
    let ours = g.turn.active_player == p;
    let mut data = vec![];
    for c in list {
        // Without a curse, never animate an opponent's permanent.
        if g.current_controller(c) != Some(p) || g.is_tapped(c) {
            continue;
        }
        let Some(trial) = a.copy(g, p, id, c) else {
            continue;
        };
        let value = body(&trial, c).value;
        if trial.calculated_toughness(c).unwrap_or(0) <= 0 {
            continue;
        }
        if g.calculated_card_types(c).contains(&CardType::Creature) && body(g, c).value >= value {
            continue;
        }
        if ours
            && !a.permanent()
            && a.apply.until != Until::ThisLeavesTheBattlefield
            && !a
                .blockable_copy(g, p, id, c)
                .is_some_and(|bare| attacks(&bare, p, c, memory))
        {
            continue;
        }
        data.push((c, value));
    }
    if data.is_empty() && !always {
        return false;
    }
    // Every entry after the last new maximum stays in the list.
    let mut best = vec![];
    let mut max = 0;
    for (c, v) in data {
        if v > max {
            max = v;
            best.clear();
        }
        best.push(c);
    }
    let worst = tribute::worst(g, &best);
    if let Some(w) = worst {
        // holdAnimatedTillMain2, then release the land and refuse when the
        // ability cannot be paid without it (Clan Guildmage).
        if g.object(w).is_some_and(|o| o.is_land()) {
            if !memory.held.contains(&w) {
                memory.held.push(w);
            }
            if !payable(g, p, id, act, memory) {
                memory.held.retain(|&h| h != w);
                return false;
            }
        }
        memory.animated.push(w);
    }
    plan.announcement.targets = Some(worst.map(Target::Object).into_iter().collect());
    true
}

/// AnimateAi.canPlayAI for an activated animation into a creature.
pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    act: &ActivatedAbility,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    let a = Animation::inspect(&act.effects)?;
    // Crew goes through ComputerUtilCost.checkTapTypeCost's crew branch,
    // which is not ported; crewing keeps its previous path.
    let crew = act.mana_cost.costs().iter().any(|c| {
        c.effect_ref().is_some_and(|e| {
            cards::instruction(e)
                .downcast_ref::<ironsmith::effects::CrewCostEffect>()
                .is_some()
        })
    });
    if crew {
        return None;
    }
    // Targeted animations go to animateTgtAI and Defined$ Self to the
    // defined branch. Mass animations (a filter, all permanents) and other
    // selections stay with AnimateAllAi and the later handlers.
    let defined = match a.apply.target_spec.as_ref().map(|t| t.base()) {
        _ if a.targeted() => false,
        Some(ironsmith::ChooseSpec::Source) => true,
        None if matches!(a.apply.target, ironsmith::continuous::EffectTarget::Source) => true,
        _ => return None,
    };
    let sorcery = act.is_loyalty_ability || act.timing == ActivationTiming::SorcerySpeed;
    let logic = a.by_mana_value() || a.artifact_helper();
    if !phase_allows(g, p, id, &a, sorcery, logic) {
        return Some(0);
    }
    let willing = if defined {
        defined_self(g, p, id, &a, sorcery, memory)
    } else {
        target(g, p, id, act, &a, plan, memory)
    };
    Some(if willing { 520 } else { 0 })
}
