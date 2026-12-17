// SPDX-License-Identifier: GPL-3.0-or-later
//! ProtectAi and ProtectAllAi, with PlayerControllerAi.chooseProtectionType
//! and AiAttackController.toProtectAttacker. The compiler represents "the
//! color of your choice" as a resolution-time menu of protection grants;
//! Gains$ ChosenColor follows a separate color choice. See NOTICE.md.
use super::*;
use ironsmith::{
    Color,
    ability::{ActivatedAbility, ActivationTiming, ProtectionFrom},
    continuous::EffectTarget,
    decisions::context::{SelectOptionsContext, TargetsContext},
    effects::{
        ChooseColorEffect, ChooseModeEffect, GrantAbilitiesTargetEffect,
        continuous::ApplyContinuousEffect,
    },
    triggers::BecomesTargetedTrigger,
};

/// One entry of ProtectEffect.getProtectionList.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::forge) enum Gain {
    Color(Color),
    // Choices$ Artifact. AiAttackController.toProtectAttacker tests the
    // spelling "artifacts", which no card script uses.
    Artifact,
    // Choices$ colorless. Neither ProtectAi helper ever selects it.
    Colorless,
}

impl Gain {
    #[cfg(test)]
    pub(in crate::forge) fn label(self) -> &'static str {
        match self {
            Gain::Color(Color::White) => "white",
            Gain::Color(Color::Blue) => "blue",
            Gain::Color(Color::Black) => "black",
            Gain::Color(Color::Red) => "red",
            Gain::Color(Color::Green) => "green",
            Gain::Artifact => "Artifact",
            Gain::Colorless => "colorless",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grant {
    // ValidTgts$: ProtectAi.protectTgtAI.
    Target,
    // Defined$ Self: getProtectCreatures must contain the source.
    Source,
    // ProtectionAll with Gains$ Choice: ProtectAllAi.checkApiLogic.
    All,
    // ChooseColor followed by ProtectionAll with Gains$ ChosenColor.
    ChosenColor,
}

#[derive(Clone, Debug)]
pub(in crate::forge) struct Shape {
    pub(in crate::forge) gains: Vec<Gain>,
    grant: Grant,
}

fn gain(from: &ProtectionFrom) -> Option<Gain> {
    match from {
        ProtectionFrom::Color(set) => {
            let mut colors = Color::ALL.into_iter().filter(|&c| set.contains(c));
            let color = colors.next()?;
            colors.next().is_none().then_some(Gain::Color(color))
        }
        ProtectionFrom::CardType(CardType::Artifact) => Some(Gain::Artifact),
        ProtectionFrom::Colorless => Some(Gain::Colorless),
        _ => None,
    }
}

// Every mode grants protection from one quality to the same objects.
fn menu(choice: &ChooseModeEffect) -> Option<Shape> {
    if choice.modes.len() < 2 {
        return None;
    }
    let mut gains = vec![];
    let mut spec: Option<&ChooseSpec> = None;
    for mode in &choice.modes {
        let [effect] = mode.effects.as_slice() else {
            return None;
        };
        let grant = cards::instruction(effect).downcast_ref::<GrantAbilitiesTargetEffect>()?;
        let [ability] = grant.abilities.as_slice() else {
            return None;
        };
        if grant.duration != ironsmith::Until::EndOfTurn
            || spec.is_some_and(|s| s.is_target() != grant.target.is_target())
        {
            return None;
        }
        spec = Some(&grant.target);
        gains.push(gain(ability.protection_from()?)?);
    }
    let spec = spec?;
    let grant = if spec.is_target() {
        Grant::Target
    } else {
        match spec.base() {
            ChooseSpec::Source => Grant::Source,
            ChooseSpec::Object(_) | ChooseSpec::All(_) => Grant::All,
            _ => return None,
        }
    };
    Some(Shape { gains, grant })
}

pub(in crate::forge) fn read(program: &ResolutionProgram) -> Option<Shape> {
    let mut chose_color = false;
    for e in program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .map(cards::instruction)
    {
        if e.downcast_ref::<ChooseColorEffect>().is_some() {
            chose_color = true;
        } else if let Some(choice) = e.downcast_ref::<ChooseModeEffect>() {
            return menu(choice);
        } else if let Some(x) = e.downcast_ref::<ApplyContinuousEffect>()
            && let EffectTarget::Filter(_) = &x.target
            && x.target_spec.is_none()
            && let Some(ironsmith::Modification::AddAbility(grant)) = &x.modification
            && matches!(grant.protection_from(), Some(ProtectionFrom::ChosenColor))
        {
            return chose_color.then(|| Shape {
                gains: vec![],
                grant: Grant::ChosenColor,
            });
        }
    }
    None
}

// Forge's PhaseType order within a turn.
fn rank(g: &GameState) -> u8 {
    match (g.turn.phase, g.turn.step) {
        (Phase::Beginning, _) => 1,
        (Phase::FirstMain, _) => 3,
        (Phase::Combat, Some(Step::DeclareAttackers)) => 5,
        (Phase::Combat, Some(Step::DeclareBlockers)) => 6,
        (Phase::Combat, Some(Step::CombatDamage)) => 8,
        (Phase::Combat, Some(Step::EndCombat)) => 9,
        (Phase::Combat, _) => 4,
        (Phase::NextMain, _) => 10,
        (Phase::Ending, _) => 11,
    }
}
const DECLARE_BLOCKERS: u8 = 6;

fn creature(g: &GameState, id: ObjectId) -> bool {
    g.calculated_card_types(id).contains(&CardType::Creature)
}

fn colors(g: &GameState, id: ObjectId) -> ironsmith::ColorSet {
    g.current_colors(id)
        .or_else(|| g.object(id).map(|o| o.colors()))
        .unwrap_or_default()
}

/// ProtectAi.toProtectFrom: artifacts first, then black, blue, green,
/// red and white.
pub(in crate::forge) fn to_protect_from(
    g: &GameState,
    threat: ObjectId,
    gains: &[Gain],
) -> Option<Gain> {
    let types = g.calculated_card_types(threat);
    if types.contains(&CardType::Artifact) && gains.contains(&Gain::Artifact) {
        return Some(Gain::Artifact);
    }
    let set = colors(g, threat);
    [
        Color::Black,
        Color::Blue,
        Color::Green,
        Color::Red,
        Color::White,
    ]
    .into_iter()
    .map(Gain::Color)
    .find(|&gain| matches!(gain, Gain::Color(c) if set.contains(c)) && gains.contains(&gain))
}

// Card.hasKeyword("Protection from <color>").
fn protected_from(g: &GameState, id: ObjectId, gain: Gain) -> bool {
    let Gain::Color(color) = gain else {
        return false;
    };
    g.current_abilities(id).is_some_and(|all| {
        all.iter().any(|a| match &a.kind {
            AbilityKind::Static(s) => {
                matches!(s.protection_from(), Some(ProtectionFrom::Color(set)) if set.contains(color))
            }
            _ => false,
        })
    })
}

fn protected_from_all(g: &GameState, id: ObjectId, gains: &[Gain]) -> bool {
    !gains.is_empty() && gains.iter().all(|&gain| protected_from(g, id, gain))
}

fn protected_from_any(g: &GameState, id: ObjectId, gains: &[Gain]) -> bool {
    gains.iter().any(|&gain| protected_from(g, id, gain))
}

// ComputerUtil.predictThreatenedObjects(ai, sa, true) for a Protection
// saviour: only the top of the stack, and only a protectable source.
// Untargeted damage is not attributed to individual objects here.
fn threatened(g: &GameState, id: ObjectId, gains: &[Gain]) -> bool {
    let Some(entry) = g.stack.last() else {
        return false;
    };
    let Some(plan) = threat::on_stack(g, entry) else {
        return false;
    };
    let Some(index) = entry.targets.iter().position(|&t| t == Target::Object(id)) else {
        return false;
    };
    if to_protect_from(g, entry.object_id, gains).is_none() {
        return false;
    }
    let b = body(g, id);
    match plan.at(index) {
        Role::Burn(n) => !b.protected && !b.shield && n > 0 && n >= b.life,
        Role::Destroy => !b.protected && !b.shield,
        Role::Exile | Role::Steal => true,
        Role::Shrink => plan.boost.is_some_and(|(_, t)| {
            t < 0
                && (g.calculated_toughness(id).is_some_and(|n| n <= -t)
                    || (!b.protected && !b.shield && -t >= b.life))
        }),
        _ => false,
    }
}

// CardLists.sortByEvaluateCreature keeps the order of equal values.
fn strongest(g: &GameState, list: &[ObjectId]) -> Option<ObjectId> {
    list.iter()
        .copied()
        .min_by_key(|&id| std::cmp::Reverse(body(g, id).value))
}

fn weakest(g: &GameState, list: &[ObjectId]) -> Option<ObjectId> {
    list.iter().copied().min_by_key(|&id| body(g, id).value)
}

fn blocked_by(g: &GameState, id: ObjectId) -> Vec<ObjectId> {
    g.combat
        .as_ref()
        .and_then(|c| c.blockers.get(&id))
        .cloned()
        .unwrap_or_default()
}

fn blocking(g: &GameState, id: ObjectId) -> Vec<ObjectId> {
    g.combat
        .iter()
        .flat_map(|c| &c.blockers)
        .filter(|(_, list)| list.contains(&id))
        .map(|(&a, _)| a)
        .collect()
}

fn attacking(g: &GameState, id: ObjectId) -> bool {
    g.combat
        .as_ref()
        .is_some_and(|c| c.attackers.iter().any(|a| a.creature == id))
}

fn opponents(g: &GameState, p: PlayerId) -> impl Iterator<Item = PlayerId> + '_ {
    g.players
        .iter()
        .enumerate()
        .map(|(i, _)| PlayerId::from_index(i as u8))
        .filter(move |&q| g.are_opponents(p, q) && !g.players[q.index()].has_lost)
}

fn battlefield_creatures(g: &GameState, who: PlayerId) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| {
            !g.is_phased_out(id) && g.current_controller(id) == Some(who) && creature(g, id)
        })
        .collect()
}

// CardFactoryUtil.getMostProminentColors, then the first color in WUBRG
// order. An empty or colorless list yields white.
fn most_prominent(g: &GameState, list: &[ObjectId]) -> Color {
    let mut best = (Color::White, 0);
    for color in Color::ALL {
        let n = list
            .iter()
            .filter(|&&id| colors(g, id).contains(color))
            .count();
        if n > best.1 {
            best = (color, n);
        }
    }
    best.0
}

// CombatUtil.canAttack for the attacker alone.
fn can_attack(g: &GameState, id: ObjectId) -> bool {
    creature(g, id)
        && !g.is_tapped(id)
        && g.can_attack(id)
        && g.object(id).is_some_and(|o| {
            !o.has_static_ability_id(Key::Defender)
                && !o.has_static_ability_id(Key::CantAttack)
                && (!g.is_summoning_sick(id) || o.has_static_ability_id(Key::Haste))
        })
}

/// AiAttackController.toProtectAttacker for a single prospective attacker.
pub(in crate::forge) fn to_protect_attacker(
    g: &GameState,
    p: PlayerId,
    attacker: ObjectId,
    gains: &[Gain],
) -> Option<Color> {
    let defender = opponents(g, p).next()?;
    let opposing = battlefield_creatures(g, defender);
    let blockers: Vec<_> = if can_attack(g, attacker) {
        opposing
            .iter()
            .copied()
            .filter(|&b| !g.is_tapped(b) && combat::legal_block(g, attacker, b))
            .collect()
    } else {
        vec![]
    };
    if blockers.is_empty() {
        return None;
    }
    let color = most_prominent(g, &blockers);
    if !gains.contains(&Gain::Color(color)) {
        return None;
    }
    opposing
        .iter()
        .all(|&b| colors(g, b).contains(color))
        .then_some(color)
}

// ComputerUtilCombat.damageIfUnblocked(withoutAbilities) without a combat.
fn unblocked_damage(g: &GameState, attacker: ObjectId, p: PlayerId) -> i32 {
    let has = |key| {
        g.object(attacker)
            .is_some_and(|o| o.has_static_ability_id(key))
    };
    if !g.can_lose_life(p) || has(Key::Infect) {
        return 0;
    }
    let damage = evaluate::combat_power(g, attacker)
        + combat_predict::Pair::new(g, attacker, None).attacker_power_bonus(true);
    damage.max(0) * (1 + i32::from(has(Key::DoubleStrike)))
}

/// ProtectAi.getProtectCreatures. Card.canBeTargetedBy checks phasing
/// and CantTarget statics (shroud, hexproof, protection) but not ValidTgts,
/// which protectTgtAI applies afterwards: the main 1 attack consumes one
/// random float per qualifying creature, including ones ValidTgts drops.
fn protect_creatures(
    g: &GameState,
    p: PlayerId,
    source: ObjectId,
    gains: &[Gain],
    memory: &mut Memory,
) -> Vec<ObjectId> {
    let main1 = g.turn.active_player == p && g.turn.phase == Phase::FirstMain;
    let mut list = vec![];
    for c in battlefield_creatures(g, p) {
        if !ironsmith::targeting::can_target_object(g, c, source, p).is_legal()
            || protected_from_all(g, c, gains)
        {
            continue;
        }
        if threatened(g, c, gains) {
            list.push(c);
            continue;
        }
        if g.combat.is_some() {
            let attackers = blocking(g, c);
            if !attackers.is_empty() && combat_predict::blocker_would_be_destroyed(g, c) {
                if to_protect_from(g, attackers[0], gains).is_some() {
                    list.push(c);
                }
                continue;
            }
            let blockers = blocked_by(g, c);
            if attacking(g, c)
                && !blockers.is_empty()
                && combat_predict::attacker_would_be_destroyed(g, c)
            {
                if strongest(g, &blockers)
                    .and_then(|b| to_protect_from(g, b, gains))
                    .is_some()
                {
                    list.push(c);
                }
                continue;
            }
        }
        if main1 && to_protect_attacker(g, p, c, gains).is_some() {
            let Some(opponent) = opponents(g, p).min_by_key(|q| g.players[q.index()].life) else {
                continue;
            };
            let dmg = unblocked_damage(g, c, opponent);
            let ratio = dmg as f32 / g.players[opponent.index()].life as f32;
            if memory.fraction() < ratio {
                list.push(c);
            }
        }
    }
    list
}

// Card.getSVar("Targeting") == "Dies".
fn dies_when_targeted(g: &GameState, id: ObjectId) -> bool {
    g.current_abilities(id).is_some_and(|all| {
        all.iter().any(|a| {
            let AbilityKind::Triggered(t) = &a.kind else {
                return false;
            };
            t.trigger.downcast_ref::<BecomesTargetedTrigger>().is_some()
                && t.effects.segments.iter().any(|s| {
                    s.default_effects
                        .iter()
                        .any(|e| cards::instruction(e).0.effect_kind() == K::SacrificeTargetEffect)
                })
        })
    })
}

fn taps(act: &ActivatedAbility) -> bool {
    act.mana_cost.costs().iter().any(|c| c.requires_tap())
}

fn sacrifices_itself(act: &ActivatedAbility) -> bool {
    act.mana_cost.costs().iter().any(|c| c.is_sacrifice_self())
}

/// ProtectAi.protectTgtAI for one target requirement.
#[allow(clippy::too_many_arguments)]
fn choose_targets(
    g: &GameState,
    p: PlayerId,
    source: ObjectId,
    gains: &[Gain],
    legal: &[Target],
    (min, max): (usize, usize),
    activation: Option<&ActivatedAbility>,
    mandatory: bool,
    memory: &mut Memory,
) -> Option<Vec<Target>> {
    if !mandatory && rank(g) > DECLARE_BLOCKERS && g.stack.is_empty() {
        return None;
    }
    let mut list = protect_creatures(g, p, source, gains, memory);
    // CardLists.getValidCards(list, tgt.getValidTgts(), ...).
    list.retain(|&c| legal.contains(&Target::Object(c)));
    // If the cost is tapping, don't activate before declare attack/block.
    if g.stack.is_empty()
        && activation.is_some_and(taps)
        && g.turn.active_player == p
        && rank(g) < DECLARE_BLOCKERS
    {
        list.retain(|&c| c != source);
    }
    list.retain(|&c| !dies_when_targeted(g, c));
    if activation.is_some_and(sacrifices_itself) {
        list.retain(|&c| c != source);
    }
    let mut picks = vec![];
    while picks.len() < max {
        let Some(best) = strongest(g, &list) else {
            if picks.len() < min || picks.is_empty() {
                return if mandatory {
                    mandatory_targets(g, p, gains, legal, (min, max), memory)
                } else {
                    None
                };
            }
            break;
        };
        picks.push(Target::Object(best));
        list.retain(|&c| c != best);
    }
    Some(picks)
}

/// ProtectAi.protectMandatoryTarget.
fn mandatory_targets(
    g: &GameState,
    p: PlayerId,
    gains: &[Gain],
    legal: &[Target],
    (min, max): (usize, usize),
    memory: &mut Memory,
) -> Option<Vec<Target>> {
    if legal.len() < min {
        return None;
    }
    let ours: Vec<_> = legal
        .iter()
        .filter_map(|&t| match t {
            Target::Object(id) if g.current_controller(id) == Some(p) => Some(id),
            _ => None,
        })
        .collect();
    let mut pref: Vec<_> = ours
        .iter()
        .copied()
        .filter(|&c| !protected_from_all(g, c, gains) && !protected_from_any(g, c, gains))
        .collect();
    let mut picks: Vec<ObjectId> = vec![];
    for pool in [&mut pref, &mut ours.clone()] {
        pool.retain(|c| !picks.contains(c));
        while picks.len() < max && !pool.is_empty() {
            let c = evaluate::best(g, pool, memory)?;
            pool.retain(|&x| x != c);
            picks.push(c);
        }
    }
    let mut forced = ours;
    while picks.len() < min {
        forced.retain(|c| !picks.contains(c));
        let c = if forced.iter().all(|&c| creature(g, c)) {
            weakest(g, &forced)
        } else {
            forced
                .iter()
                .copied()
                .min_by_key(|&c| g.object(c).map_or(0, mana_value))
        };
        picks.push(c?);
    }
    Some(picks.into_iter().map(Target::Object).collect())
}

fn sorcery_speed(g: &GameState, id: ObjectId, activation: Option<&ActivatedAbility>) -> bool {
    match activation {
        Some(act) => act.timing == ActivationTiming::SorcerySpeed,
        None => g.object(id).is_some_and(|o| {
            !o.card_types.contains(&CardType::Instant) && !o.has_static_ability_id(Key::Flash)
        }),
    }
}

/// SpellAbilityAi.canPlay for ProtectAi, ProtectAllAi and the ChooseColor
/// header of a chosen-color mass grant. None leaves other programs alone.
#[allow(clippy::too_many_arguments)]
pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    activation: Option<&ActivatedAbility>,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    let shape = read(program)?;
    match shape.grant {
        // ProtectAllAi.checkApiLogic never plays the effect.
        Grant::All => return Some(0),
        // ChooseColorAi plays any recognized AILogic. The default
        // chkDrawback accepts the untargeted ProtectionAll that follows.
        Grant::ChosenColor => return Some(450),
        Grant::Target | Grant::Source => {}
    }
    // Sorceries can only give protection to create an unblockable attacker.
    if sorcery_speed(g, id, activation)
        && !(g.turn.active_player == p && g.turn.phase == Phase::FirstMain)
    {
        return Some(0);
    }
    let value = if g.stack.is_empty() { 1000 } else { 1100 };
    if shape.grant == Grant::Source {
        let saved = protect_creatures(g, p, id, &shape.gains, memory).contains(&id);
        return Some(if saved { value } else { 0 });
    }
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        program,
        p,
        Some(id),
        None,
    );
    let [req] = reqs.as_slice() else {
        return Some(0);
    };
    let Some(picks) = choose_targets(
        g,
        p,
        id,
        &shape.gains,
        &req.legal_targets,
        (req.min_targets, req.max_targets.unwrap_or(usize::MAX)),
        activation,
        false,
        memory,
    ) else {
        return Some(0);
    };
    plan.announcement.targets = Some(picks);
    Some(value)
}

fn shape_of(g: &GameState, source: ObjectId, triggered: bool) -> Option<Shape> {
    let o = g.object(source)?;
    if !triggered && let Some(shape) = o.spell_effect.as_deref().and_then(read) {
        return Some(shape);
    }
    g.current_abilities(source)?
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Triggered(t) => read(&t.effects),
            AbilityKind::Activated(act) if !triggered => read(&act.effects),
            _ => None,
        })
}

/// ProtectAi.doTriggerNoCost for a targeted grant: a minimum of one
/// target is mandatory. Spells and activations announce their targets.
pub(in crate::forge) fn trigger(
    g: &GameState,
    c: &TargetsContext,
    memory: &mut Memory,
) -> Option<Vec<Target>> {
    let shape = shape_of(g, c.source, true)?;
    let [req] = c.requirements.as_slice() else {
        return None;
    };
    if shape.grant != Grant::Target {
        return None;
    }
    choose_targets(
        g,
        c.player,
        c.source,
        &shape.gains,
        &req.legal_targets,
        (req.min_targets, req.max_targets.unwrap_or(usize::MAX)),
        None,
        req.min_targets > 0,
        memory,
    )
    .filter(|picks| ironsmith::targeting::validate_flat_target_assignment(&c.requirements, picks))
}

/// PlayerControllerAi.chooseProtectionType. The resolving spell has left
/// the stack, so any remaining object is the one Forge finds below it.
/// The result can be a color outside `gains`, like Forge's fallback.
pub(in crate::forge) fn choose(
    g: &GameState,
    p: PlayerId,
    source: ObjectId,
    target: Option<ObjectId>,
    gains: &[Gain],
) -> Gain {
    if let Some(entry) = g.stack.iter().rev().find(|s| s.object_id != source)
        && let Some(gain) = to_protect_from(g, entry.object_id, gains)
    {
        return gain;
    }
    if g.combat.is_some()
        && let Some(saved) = target
    {
        let mut threats = blocked_by(g, saved);
        let attackers = blocking(g, saved);
        if !attackers.is_empty() {
            threats = attackers;
        }
        if let Some(gain) = strongest(g, &threats).and_then(|t| to_protect_from(g, t, gains)) {
            return gain;
        }
    }
    if g.turn.active_player == p
        && g.turn.phase == Phase::FirstMain
        && let Some(saved) = target
        && let Some(color) = to_protect_attacker(g, p, saved, gains)
    {
        return Gain::Color(color);
    }
    let mut list: Vec<_> = opponents(g, p)
        .flat_map(|q| battlefield_creatures(g, q))
        .collect();
    if list.is_empty() {
        list = g
            .objects_in_deterministic_order()
            .into_iter()
            .filter(|o| opponents(g, p).any(|q| g.controller_of(o) == q))
            .map(|o| o.id)
            .collect();
    }
    if list.is_empty() {
        return gains.first().copied().unwrap_or(Gain::Color(Color::White));
    }
    Gain::Color(most_prominent(g, &list))
}

/// The resolution-time menu of a protection grant.
pub(in crate::forge) fn option(
    g: &GameState,
    c: &SelectOptionsContext,
    memory: &Memory,
) -> Option<usize> {
    let source = c.source?;
    let shape = shape_of(g, source, false)?;
    if c.max != 1 || c.options.len() != shape.gains.len() || shape.grant == Grant::All {
        return None;
    }
    // sa.getTargetCard(): null for a Defined$ Self grant. A trigger has
    // no announcement, so read the targets the controller last chose for
    // this source.
    let target = match Plan::current(g, source, memory)
        .announcement
        .targets
        .as_deref()
    {
        _ if shape.grant != Grant::Target => None,
        Some([Target::Object(id), ..]) => Some(*id),
        _ => mana_order::targets(memory, source).first().copied(),
    };
    let gain = choose(g, c.player, source, target, &shape.gains);
    let index = shape.gains.iter().position(|&x| x == gain)?;
    c.options
        .iter()
        .any(|o| o.legal && o.index == index)
        .then_some(index)
}
