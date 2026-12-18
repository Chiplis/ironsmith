// SPDX-License-Identifier: GPL-3.0-or-later
//! TokenAi.checkPhaseRestrictions and TokenAi.checkApiLogic.
use super::*;
use ironsmith::{
    ability::{ActivatedAbility, ActivationTiming},
    effects::CreateTokenEffect,
    resolution::ResolutionProgram,
};
use ironsmith_core::effect_capabilities::EffectKind;

pub(super) fn preview(memory: &mut Memory) {
    // TokenInfo.getProtoType calls TokenDb.getToken and getImageKey.
    // Both consume the Java generator even when the preview is discarded.
    memory.bits(32);
    memory.bits(31);
}

// AmassAi checks existing Armies first, then previews the Army token
// with the battlefield's continuous effects and counter restrictions.
pub(super) fn amass(
    g: &GameState,
    p: PlayerId,
    program: &ResolutionProgram,
    memory: &mut Memory,
) -> Option<i32> {
    use ironsmith::{Subtype, object::CounterType};
    let effect = program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .find_map(|e| cards::instruction(e).downcast_ref::<ironsmith::effects::AmassEffect>())?;
    let kind = CounterType::PlusOnePlusOne;
    let mut armies = g
        .battlefield
        .iter()
        .copied()
        .filter(|&id| {
            !g.is_phased_out(id)
                && g.current_controller(id) == Some(p)
                && g.calculated_card_types(id).contains(&CardType::Creature)
                && g.calculated_subtypes(id).contains(&Subtype::Army)
        })
        .peekable();
    if armies.peek().is_some() {
        return Some(
            if armies.any(|id| g.can_have_counter_type_placed(id, kind)) {
                400
            } else {
                0
            },
        );
    }
    let n = effect.amount.constant_integer()?.clamp(0, 1_000_000) as u32;
    let mut token = None;
    for e in program.segments.iter().flat_map(|s| &s.default_effects) {
        let e = cards::instruction(e);
        if e.downcast_ref::<ironsmith::effects::AmassEffect>()
            .is_some()
        {
            e.visit_child_effects(&mut |e| {
                if let Some(t) = e.downcast_ref::<CreateTokenEffect>() {
                    token = Some(t.token.clone());
                }
            });
            break;
        }
    }
    preview(memory);
    let mut trial = simulation::observation(g, p);
    let id = trial.create_token_object_from_definition(&token?, p, Zone::Battlefield);
    if n > 0 && trial.can_have_counter_type_placed(id, kind) {
        trial.add_counters(id, kind, n);
    }
    Some(if trial.calculated_toughness(id).is_some_and(|n| n > 0) {
        400
    } else {
        0
    })
}

// CloakAi and ManifestAi evaluate the front face only if it is known.
pub(super) fn manifest(g: &GameState, p: PlayerId) -> bool {
    let pile = &g.players[p.index()].library;
    if pile.len() < 5 {
        return false;
    }
    let id = *pile.last().unwrap();
    // ComputerUtil.isETBprevented on the face-down copy comes first.
    if etb_prevented::face_down(g, id) {
        return false;
    }
    if !simulation::visible_top(g, p, p)
        && !g.is_publicly_revealed_hidden_card(id)
        && g.known_library_positions(p, p).get(&id) != Some(&(0, 0))
    {
        return true;
    }
    g.object(id).is_some_and(applies)
}

// ManifestAi.shouldApply for a card whose front face is known. Forge
// gives planeswalkers, battles and Sagas without read ahead an ETB
// counter replacement (CardState.getReplacementEffects), so
// hasETBReplacement rejects them.
fn applies(o: &Object) -> bool {
    let counters = o.card_types.contains(&CardType::Planeswalker)
        || o.card_types.contains(&CardType::Battle)
        || (o.subtypes.contains(&ironsmith::Subtype::Saga)
            && !o.has_static_ability_id(Key::ReadAhead));
    !counters
        && o.is_permanent() && !o.mana_cost.as_ref().is_some_and(|m|m.has_x())
        && !(o.is_creature() && o.toughness().is_some_and(|t|t<=0))
        && !permanent::entry_trigger(o)
        && !o.abilities.iter().any(|a|matches!(&a.kind,AbilityKind::Static(s) if
            s.compiled_model().is_some_and(|m|matches!(&m.payload,ironsmith_core::StaticAbilityPayload::AsEntersEffectProgram{..}))))
}

fn contains(program: &ResolutionProgram, kind: EffectKind) -> bool {
    fn visit(e: &ironsmith::Effect, kind: EffectKind, depth: u8) -> bool {
        let e = cards::instruction(e);
        if e.0.effect_kind() == kind {
            return true;
        }
        let mut found = false;
        if depth < 32 {
            e.visit_child_effects(&mut |child| found |= visit(child, kind, depth + 1));
        }
        found
    }
    program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .any(|e| visit(e, kind, 0))
}

fn programs(o: &Object) -> impl Iterator<Item = &ResolutionProgram> {
    o.abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Activated(a) => Some(&a.effects),
            AbilityKind::Triggered(t) => Some(&t.effects),
            _ => None,
        })
        .chain(o.spell_effect.as_deref())
}

pub(super) fn manifests_from_hand(program: &ResolutionProgram) -> bool {
    contains(program, EffectKind::ManifestCardFromHandEffect)
}

// ManifestBaseAi.checkPhaseRestrictions and checkApiLogic for a card
// chosen from hand. No compiled shape corresponds to a BuffedBy hint.
pub(super) fn manifest_from_hand(
    g: &GameState,
    p: PlayerId,
    act: Option<&ActivatedAbility>,
    instant: bool,
    memory: &mut Memory,
) -> i32 {
    let slow = act.map_or(!instant, |a| {
        a.is_loyalty_ability || a.timing == ActivationTiming::SorcerySpeed
    });
    let before_attack = matches!(g.turn.phase, Phase::Beginning | Phase::FirstMain)
        || g.turn.step == Some(Step::BeginCombat);
    let window = if g.turn.active_player == p {
        !matches!(
            g.turn.phase,
            Phase::Beginning | Phase::FirstMain | Phase::Combat
        ) && slow
    } else {
        !before_attack
    };
    if !window || g.players[p.index()].hand.is_empty() {
        return 0;
    }
    // playReusable, AddBoardPresence and isAbility all accept an
    // activated ability. A spell takes the 80% roll.
    if act.is_some() || g.turn.step == Some(Step::DeclareAttackers) || memory.fraction() < 0.8 {
        600
    } else {
        0
    }
}

// ManifestBaseAi.chooseSingleCard picks the best card that ManifestAi
// would apply, declining an optional choice when none qualifies and
// otherwise falling back to the first option.
pub(super) fn manifest_choice(
    g: &GameState,
    c: &SelectObjectsContext,
    memory: &mut Memory,
) -> Option<Vec<ObjectId>> {
    let source = g.object(c.source?)?;
    if !programs(source).any(|p| contains(p, EffectKind::ManifestCardFromHandEffect)) {
        return None;
    }
    let legal: Vec<_> = c
        .candidates
        .iter()
        .filter(|x| x.legal)
        .map(|x| x.id)
        .collect();
    if !legal
        .iter()
        .all(|&id| g.players[c.player.index()].hand.contains(&id))
    {
        return None;
    }
    let optional = c.min == 0;
    if legal.len() > 1 || optional {
        let filtered: Vec<_> = legal
            .iter()
            .copied()
            .filter(|&id| !etb_prevented::face_down(g, id) && g.object(id).is_some_and(applies))
            .collect();
        if !filtered.is_empty() {
            return evaluate::best(g, &filtered, memory).map(|id| vec![id]);
        }
        if optional {
            return Some(vec![]);
        }
    }
    legal.first().map(|&id| vec![id])
}

fn entering_attackers(o: &Object) -> bool {
    programs(o).any(|program| {
        let mut found = false;
        for e in program.segments.iter().flat_map(|s| &s.default_effects) {
            visit_tokens(e, 0, &mut |t| {
                found |= t.enters_attacking && t.attack_target_mode.is_none()
            });
        }
        found
    })
}

fn visit_tokens(e: &ironsmith::Effect, depth: u8, f: &mut dyn FnMut(&CreateTokenEffect)) {
    if depth >= 32 {
        return;
    }
    let e = cards::instruction(e);
    if let Some(t) = e.downcast_ref::<CreateTokenEffect>() {
        f(t);
    }
    e.visit_child_effects(&mut |child| visit_tokens(child, depth + 1, f));
}

// TokenAi.chooseSingleAttackableEntity and chooseSinglePlayer through
// ComputerUtilCombat.addAttackerToCombat. A source attacking a
// planeswalker or battle sends the token there. Otherwise Java takes the
// first defender whose controller cannot block profitably, and falls back
// to the first: with a single defending player every candidate gives the
// same answer, so the profitability test is skipped.
pub(super) fn defender(g: &GameState, c: &SelectOptionsContext) -> Option<usize> {
    use ironsmith::combat_state::AttackTarget as A;
    if c.max != 1 || !c.reselect_targets.is_empty() || !c.player_choices.is_empty() {
        return None;
    }
    let source = g.object(c.source?)?;
    if !entering_attackers(source) {
        return None;
    }
    let mut targets = vec![];
    for q in g
        .players
        .iter()
        .filter(|q| q.is_in_game() && g.are_opponents(c.player, q.id))
    {
        targets.push((A::Player(q.id), q.id, q.name.to_string()));
        for &id in &g.battlefield {
            let Some(o) = g.object(id) else { continue };
            let types = g.calculated_card_types(id);
            if g.controller_of(o) == q.id && types.contains(&CardType::Planeswalker) {
                targets.push((A::Planeswalker(id), q.id, o.name.to_string()));
            } else if types.contains(&CardType::Battle) && g.battle_protector(id) == Some(q.id) {
                targets.push((A::Battle(id), q.id, o.name.to_string()));
            }
        }
    }
    if targets.len() != c.options.len()
        || targets
            .iter()
            .zip(&c.options)
            .any(|(t, o)| t.2 != o.description)
    {
        return None;
    }
    let legal = |i: usize| c.options[i].legal;
    let first = (0..targets.len()).find(|&i| legal(i))?;
    let host = g
        .combat
        .as_ref()?
        .attackers
        .iter()
        .find(|a| a.creature == source.id)
        .map(|a| a.target.clone());
    if let Some(target @ (A::Planeswalker(_) | A::Battle(_))) = host
        && let Some(i) = targets.iter().position(|t| t.0 == target)
        && legal(i)
    {
        return Some(i);
    }
    Some(first)
}

// TokenAi.doTriggerNoCost with AILogic OnlyOnAlliedAttack: an optional
// token that the attacking creature's controller creates tapped and
// attacking is wanted only during our own or an ally's attack.
pub(super) fn confirm(g: &GameState, p: PlayerId, id: ObjectId) -> Option<bool> {
    let o = g.object(id)?;
    let mut allied = false;
    for program in programs(o) {
        for e in program.segments.iter().flat_map(|s| &s.default_effects) {
            let e = cards::instruction(e);
            if let Some(may) = e.downcast_ref::<ironsmith::effects::MayEffect>() {
                for child in &may.effects {
                    visit_tokens(child, 0, &mut |t| {
                        allied |= t.enters_attacking
                            && matches!(t.controller, ironsmith::PlayerFilter::ControllerOf(_))
                    });
                }
            }
        }
    }
    allied.then(|| g.combat.is_some() && !g.are_opponents(p, g.turn.active_player))
}

// TokenAi.tgtRoleAura without the mandatory fallbacks. Cursed Role has
// AttachAILogic Curse; the compiled token sets the enchanted creature's
// base power and toughness, or reduces them like an AttachAi curse.
fn role_target(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    face: &Object,
) -> Option<ObjectId> {
    let curse = face.has_static_ability_id(Key::SetBasePowerToughnessForFilter)
        || spell::aura_role(face) == Role::Shrink;
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        program,
        p,
        Some(id),
        None,
    );
    let candidates: Vec<_> = reqs
        .iter()
        .flat_map(|r| &r.legal_targets)
        .filter_map(|t| match t {
            Target::Object(o) => Some(*o),
            _ => None,
        })
        .filter(|&c| {
            !g.battlefield.iter().any(|&a| {
                g.object(a).is_some_and(|att| {
                    att.attached_to == Some(ironsmith::object::AttachmentTarget::Object(c))
                        && g.current_controller(a) == Some(p)
                        && g.calculated_subtypes(a).contains(&ironsmith::Subtype::Role)
                })
            })
        })
        .filter(|&c| {
            g.current_controller(c)
                .is_some_and(|owner| g.are_opponents(p, owner) == curse)
        })
        .collect();
    candidates
        .iter()
        .copied()
        .filter(|&c| g.calculated_card_types(c).contains(&CardType::Creature))
        .min_by_key(|&c| std::cmp::Reverse(body(g, c).value))
}

// TokenAi.checkApiLogic for a non-Role target: the weakest opponent when
// only opponents can be targeted, otherwise the AI itself, otherwise
// (Flash Foliage) the best opponent's creature, preferring lethal damage 1
// and no trample. No compiled shape corresponds to AITgts Opponent.
fn token_target(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    effect: &CreateTokenEffect,
) -> Option<Target> {
    let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        program,
        p,
        Some(id),
        None,
    );
    let [req] = reqs.as_slice() else {
        return None;
    };
    let legal = &req.legal_targets;
    if matches!(&effect.controller, ironsmith::PlayerFilter::Target(f) if **f == ironsmith::PlayerFilter::Opponent)
    {
        let opp = Target::Player(weakest(g, p).id);
        return legal.contains(&opp).then_some(opp);
    }
    if legal.contains(&Target::Player(p)) {
        return Some(Target::Player(p));
    }
    let mut list: Vec<_> = legal
        .iter()
        .filter_map(|t| match t {
            Target::Object(o) => Some(*o),
            _ => None,
        })
        .filter(|&o| {
            g.current_controller(o)
                .is_some_and(|c| g.are_opponents(p, c))
        })
        .collect();
    let better: Vec<_> = list
        .iter()
        .copied()
        .filter(|&o| body(g, o).life == 1)
        .collect();
    if !better.is_empty() {
        list = better;
    }
    let better: Vec<_> = list
        .iter()
        .copied()
        .filter(|&o| !g.object_has_static_ability_id(o, Key::Trample))
        .collect();
    if !better.is_empty() {
        list = better;
    }
    list.iter()
        .copied()
        .filter(|&o| g.calculated_card_types(o).contains(&CardType::Creature))
        .min_by_key(|&o| std::cmp::Reverse(body(g, o).value))
        .map(Target::Object)
}

// ComputerUtilCost.getMaxXValue through determineLeftoverMana. Each
// affordable X rolls isManaSourceReserved once per source it pays with.
// The failed increment rolls two fewer than the last affordable payment,
// or one fewer than the fixed part when no X is affordable (measured on
// the Java AI with {X}{G}, {X}{1}, {X}{G}{G} and {X}{1}{G}).
fn maximum_x(g: &GameState, p: PlayerId, id: ObjectId, memory: &mut Memory) -> Option<u32> {
    use ironsmith::{
        costs::PaymentReason,
        mana_payment::{ManaPaymentRequest, plan_first_mana_payment},
    };
    let card = g.object(id)?;
    if card.zone == Zone::Battlefield {
        return None;
    }
    let cost = card.mana_cost.as_deref().filter(|cost| cost.has_x())?;
    let request = ManaPaymentRequest::new(p, id, PaymentReason::CastSpell, cost.clone())
        .with_spend_policy(g.mana_spend_policy_for_cast(p, Some(id)));
    let steps = |x: u32| {
        plan_first_mana_payment(g, &request.clone().with_x(x))
            .ok()
            .map(|payment| payment.mana_ability_steps.len())
    };
    let mut top = 0;
    let mut last = steps(0).unwrap_or(0) + 1;
    for x in 1..=99 {
        let Some(sources) = steps(x) else {
            break;
        };
        for _ in 0..sources {
            let _ = memory.percent_roll();
        }
        top = x;
        last = sources;
    }
    if top < 99 {
        for _ in 0..last.saturating_sub(2) {
            let _ = memory.percent_roll();
        }
    }
    Some(top)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn score(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    act: Option<&ActivatedAbility>,
    instant: bool,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    let mut token = None;
    let mut temporary = false;
    fn visit(
        e: &ironsmith::Effect,
        token: &mut Option<CreateTokenEffect>,
        temporary: &mut bool,
        depth: u8,
    ) {
        if depth >= 32 {
            return;
        }
        let e = cards::instruction(e);
        if token.is_none() {
            *token = e.downcast_ref::<CreateTokenEffect>().cloned();
        } else if e.0.effect_kind() == EffectKind::ScheduleDelayedTriggerEffect {
            *temporary = true;
        }
        e.visit_child_effects(&mut |child| visit(child, token, temporary, depth + 1));
    }
    for segment in &program.segments {
        for e in &segment.default_effects {
            visit(e, &mut token, &mut temporary, 0)
        }
    }
    let effect = token?;
    let face = cards::face(&effect.token);
    let role = face.subtypes.contains(&ironsmith::Subtype::Role);
    // Only the token instruction's own target is handled: a player who
    // creates the token, or the attacker a Flash Foliage token blocks.
    if !plan.targets.is_empty()
        && !role
        && !matches!(effect.controller, ironsmith::PlayerFilter::Target(_))
        && effect.enters_blocking.is_none()
    {
        return None;
    }
    let creature = face.is_creature();
    let haste = face.has_static_ability_id(Key::Haste);
    let own = g.turn.active_player == p;
    let loyalty = act.is_some_and(|a| a.is_loyalty_ability);
    let slow = act.map_or(!instant, |a| {
        a.is_loyalty_ability || a.timing == ActivationTiming::SorcerySpeed
    });
    let early = matches!(g.turn.phase, Phase::Beginning | Phase::FirstMain)
        || g.turn.step == Some(Step::BeginCombat);
    let sacrifice = g.stack.last().is_some_and(|s| {
        g.are_opponents(p, s.controller)
            && !g.is_face_down(s.object_id)
            && s.ability_effects
                .as_ref()
                .or_else(|| g.object(s.object_id)?.spell_effect.as_deref())
                .is_some_and(|prog| {
                    matches!(
                        Plan::from_program(prog).kind,
                        Some(
                            EffectKind::SacrificePlayerEffect
                                | EffectKind::EachPlayerSacrificesEffect
                        )
                    )
                })
    });
    if !g.stack.is_empty() && !sacrifice {
        return Some(0);
    }
    preview(memory);
    if creature
        && effect.dynamic_power_toughness.is_none()
        && face.toughness().is_some_and(|t| t < 1)
        && !loyalty
    {
        return Some(0);
    }
    // TokenAi sets PayX to the maximum value and declines zero tokens.
    if matches!(effect.count.unhinted(), ironsmith::Value::X)
        && let Some(x) = maximum_x(g, p, id, memory)
    {
        if x == 0 {
            return Some(0);
        }
        plan.pay_x = Some(x);
    }
    if !sacrifice
        && ((!haste
            && !loyalty
            && ((own
                && matches!(
                    g.turn.phase,
                    Phase::Beginning | Phase::FirstMain | Phase::Combat
                ))
                || (!slow && (own || early))))
            || (temporary && !(own && early)))
    {
        return Some(0);
    }
    preview(memory);
    if face.is_legendary()
        && g.battlefield.iter().copied().any(|x| {
            g.current_controller(x) == Some(p)
                && !g.is_face_down(x)
                && g.object(x).is_some_and(|o| o.name == face.name)
        })
    {
        return Some(0);
    }
    if role && !plan.targets.is_empty() {
        // A successful tgtRoleAura is WillPlay at once, before the chance roll.
        let Some(target) = role_target(g, p, id, program, &face) else {
            return Some(0);
        };
        plan.announcement.targets = Some(vec![Target::Object(target)]);
        return Some(300);
    }
    if !plan.targets.is_empty() {
        let Some(target) = token_target(g, p, id, program, &effect) else {
            return Some(0);
        };
        plan.announcement.targets = Some(vec![target]);
    }
    if loyalty {
        return Some(500);
    }
    if creature
        && !own
        && g.turn.step == Some(Step::DeclareAttackers)
        && let Some(combat) = &g.combat
        && !combat.attackers.is_empty()
    {
        // Use an actual token on a trial board so flying, reach, and
        // continuous effects are evaluated by the engine's blocking rules.
        let mut trial = g.clone();
        let token_id =
            trial.create_token_object_from_definition(&effect.token, p, Zone::Battlefield);
        let blocker = trial.object(token_id)?;
        let blocks = !effect.enters_tapped
            && combat.attackers.iter().any(|a| {
                trial.object(a.creature).is_some_and(|attacker| {
                    ironsmith::rules::combat::can_block(attacker, blocker, &trial)
                })
            });
        return Some(if blocks { 700 } else { 0 });
    }
    if memory.fraction() > memory.profile.settings().token_chance {
        return Some(0);
    }
    Some(300)
}
