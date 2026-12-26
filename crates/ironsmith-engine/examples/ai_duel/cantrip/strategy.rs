//! Tactical decisions from the acting player's hand and public objects.
use super::*;
use crate::forge::{Role, spell_role};
use ironsmith::{Zone, game_state::Target};

pub(super) fn stack_card(g: &GameState, source: Option<ObjectId>) -> Option<ObjectId> {
    let o = g.object(source?)?;
    (o.zone == Zone::Stack).then(|| o.stable_id.object_id())
}

// A simulated cast moves the same physical card to a new stack object.
// Only tolerate that one ID difference. In particular, target identities,
// menu order, the pilot's answer and the visible position must still match.
pub(super) fn same_prompt(a: &Menu, b: &Menu) -> bool {
    a.stack_card.is_some()
        && a.stack_card == b.stack_card
        && a.actor == b.actor
        && a.view == b.view
        && a.items == b.items
        && a.base == b.base
}

fn target(g: &GameState, m: &Menu, id: ObjectId, responses: bool) -> Option<usize> {
    let o = g.object(id)?;
    if !matches!(o.zone, Zone::Stack | Zone::Hand)
        || g.is_face_down(id)
        || o.aura_attach_filter.is_some()
    {
        return None;
    }
    let role = spell_role(o.spell_effect.as_ref()?);
    if !responses && matches!(role, Role::Drain | Role::Draw | Role::Life) {
        return None;
    }
    if !matches!(
        role,
        Role::Destroy
            | Role::Exile
            | Role::Steal
            | Role::Bounce
            | Role::Shrink
            | Role::Discard
            | Role::Drain
            | Role::Draw
            | Role::Life
            | Role::Counter
            | Role::Pump
            | Role::Grow
            | Role::Untap
            | Role::Tap
            | Role::Save
            | Role::Burn(_)
    ) {
        return None;
    }
    let mut best = None;
    for (i, &item) in m.items.iter().enumerate() {
        let Item::Target(t) = item else { return None };
        if let Target::Object(x) = t {
            let obj = g.object(x)?;
            if g.is_face_down(x) || !matches!(obj.zone, Zone::Battlefield | Zone::Stack) {
                return None;
            }
        }
        let v = role.target(g, m.actor, t, 0);
        if v > 0 {
            best = best.max(Some((v, i == m.base, i)));
        }
    }
    best.map(|(_, _, i)| i)
}

fn hold(g: &GameState, m: &Menu, id: ObjectId) -> bool {
    let p = m.actor;
    if !g.players[p.index()].hand.contains(&id) {
        return false;
    }
    let Some(o) = g.object(id) else { return false };
    let Some(program) = &o.spell_effect else {
        return false;
    };
    let role = spell_role(program);
    match role {
        Role::Ritual => {
            let mana = crate::interaction::mana_up(g, p.index());
            !g.players[p.index()].hand.iter().any(|&x| {
                x != id
                    && g.object(x).is_some_and(|c| {
                        !c.is_land()
                            && c.mana_cost.as_ref().is_some_and(|cost| {
                                let mv = cost.mana_value() as usize;
                                mv > 0 && mv <= mana + 3
                            })
                    })
            })
        }
        Role::Destroy | Role::Exile | Role::Steal | Role::Counter | Role::Shrink | Role::Bounce => {
            let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                g,
                program,
                p,
                Some(id),
                None,
            );
            let [r] = req.as_slice() else { return false };
            r.min_targets == 1
                && r.max_targets == Some(1)
                && r.chooser.is_none()
                && !r.legal_targets.is_empty()
                && r.legal_targets.iter().all(|&t| {
                    matches!(t, Target::Object(x) if g.object(x).is_some_and(|obj|
                        matches!(obj.zone,Zone::Stack|Zone::Battlefield)
                        && g.controller_of(obj) == p && role.target(g,p,t,0)<0))
                })
        }
        _ => false,
    }
}

pub(super) fn decision(g: &GameState, m: &Menu, responses: bool) -> Option<usize> {
    let p = m.actor;
    let first = m.items[m.base];
    if matches!(first, Item::Target(_)) {
        return target(g, m, m.source?, responses);
    }
    let pass = m.items.iter().position(|&x| x == Item::Pass)?;
    let main = g.turn.active_player == p && g.turn.step.is_none() && g.stack.is_empty();
    if main && let Some(i) = m.items.iter().position(|&x| land(x)) {
        // Develop mana before spending resources on spells.
        if !land(first) && !matches!(first, Item::Activate(..)) {
            return Some(i);
        }
    }
    if let Item::Cast(id) = first
        && hold(g, m, id)
    {
        return Some(
            m.items
                .iter()
                .position(|&x| {
                    matches!(x, Item::Cast(y) if g.players[p.index()].hand.contains(&y)
                        && g.object(y).is_some_and(|o| o.is_creature()))
                })
                .unwrap_or(pass),
        );
    }
    None
}

// Wait for attackers or blockers before spending a temporary boost, even
// when the engine offers an alternative cost. Leave responses available.
pub(super) fn reserve_trick(g: &GameState, m: &Menu, pick: usize) -> usize {
    let (Item::Cast(id) | Item::CastVia(id, 1..=240)) = m.items[pick] else {
        return pick;
    };
    if !g.stack.is_empty()
        || matches!(
            g.turn.step,
            Some(Step::DeclareAttackers | Step::DeclareBlockers)
        )
        || !g.players[m.actor.index()].hand.contains(&id)
        || !g.object(id).is_some_and(|o| {
            o.card_types.contains(&CardType::Instant)
                && o.spell_effect
                    .as_ref()
                    .is_some_and(|program| matches!(spell_role(program), Role::Pump | Role::Fog))
        })
    {
        return pick;
    }
    let develop = |item: &Item| {
        matches!(*item, Item::Cast(x)
        if g.players[m.actor.index()].hand.contains(&x)
            && g.object(x).is_some_and(|o| o.is_creature()))
    };
    m.items
        .iter()
        .position(|&x| land(x))
        .or_else(|| m.items.iter().position(develop))
        .or_else(|| m.items.iter().position(|&x| x == Item::Pass))
        .unwrap_or(pick)
}

// None asks the normal search to compare passing with the activation.
// A trigger can remove the source before we receive priority again.
fn idle_pass(m: &Menu, responses: bool) -> Option<usize> {
    let activation = m
        .items
        .iter()
        .any(|item| matches!(item, Item::Activate(..)));
    if responses && activation {
        None
    } else {
        Some(m.base)
    }
}

// When a priority window would go unused, ask Forge about the offered
// activations. A spell or ability must be in the legal, payment-filtered menu.
pub(super) fn opportunity(
    g: &GameState,
    m: &Menu,
    ctx: &DecisionContext,
    a: &Agent<'_>,
    responses: bool,
) -> Option<usize> {
    use ironsmith::decision::LegalAction;
    let DecisionContext::Priority(c) = ctx else {
        return None;
    };
    let p = m.actor;
    if m.items[m.base] != Item::Pass {
        return None;
    }
    let response = !g.stack.is_empty();
    if g.stack.last().is_some_and(|s| s.controller == p) {
        return idle_pass(m, responses);
    }
    if response && !responses {
        return None;
    }
    let active = g.turn.active_player == p;
    let main = active && g.turn.step.is_none();
    let end = !active && g.turn.step == Some(Step::End);
    if !main && !end && !response {
        return match g.turn.step {
            Some(
                Step::DeclareAttackers | Step::DeclareBlockers | Step::BeginCombat | Step::Upkeep,
            ) => None,
            _ => idle_pass(m, responses),
        };
    }
    if responses
        && main
        && !response
        && let Some((
            ironsmith::decision::LegalAction::ActivateAbility {
                source,
                ability_index,
            },
            "fetch",
        )) = crate::resources::develop(g, p, a, c.actions.iter())
    {
        if let Some(i) = m
            .items
            .iter()
            .position(|&v| v == Item::Activate(*source, *ability_index))
        {
            return Some(i);
        }
    }
    if !m
        .items
        .iter()
        .any(|&x| matches!(x, Item::Activate(..)) || cast(x))
    {
        return None;
    }
    let mut memory = a.forge[p.index()].clone();
    let advice = crate::forge::priority(
        g,
        c,
        || crate::forge::starting_lands(&a.lists, p),
        &mut memory,
        &a.payments.exhausted(p),
    )?;
    match advice {
        LegalAction::ActivateAbility {
            source,
            ability_index,
        } => {
            let ability = g.current_ability(source, ability_index)?;
            if ability.is_mana_ability() || g.is_face_down(source) {
                return None;
            }
            let f = crate::cards::ability_features(&ability);
            if f.contains_key("activated.cost.discard")
                || f.contains_key("activated.cost.SacrificeEffect")
            {
                return None;
            }
            m.items
                .iter()
                .position(|&v| v == Item::Activate(source, ability_index))
        }
        LegalAction::CastSpell {
            spell_id,
            casting_method: ironsmith::CastingMethod::Normal,
            ..
        } if g.players[p.index()].hand.contains(&spell_id) && !hold(g, m, spell_id) => {
            m.items.iter().position(|&v| v == Item::Cast(spell_id))
        }
        LegalAction::CastSpell {
            spell_id,
            casting_method: ironsmith::CastingMethod::Alternative(index),
            ..
        } if responses
            && index < 240
            && g.players[p.index()].hand.contains(&spell_id)
            && !hold(g, m, spell_id) =>
        {
            m.items
                .iter()
                .position(|&v| v == Item::CastVia(spell_id, index as u8 + 1))
        }
        _ => None,
    }
}

// Consult the scripted planner on sequencing, without overriding an
// available land drop, pending spell payment or a verified finish.
pub(super) fn develop(g: &GameState, m: &Menu, ctx: &DecisionContext, a: &Agent<'_>) -> Option<usize> {
    use ironsmith::decision::LegalAction;
    let DecisionContext::Priority(c) = ctx else { return None };
    let p = m.actor;
    if m.items.iter().any(|&x| land(x)) || g.stack.last().is_some_and(|x| x.controller == p) {
        return None;
    }
    if g.stack.is_empty() && (g.turn.active_player != p || g.turn.step.is_some()) {
        return None;
    }
    let mut memory = a.forge[p.index()].clone();
    let advice = crate::forge::priority(g, c, || crate::forge::starting_lands(&a.lists, p),
        &mut memory, &a.payments.exhausted(p))?;
    let item = match advice {
        LegalAction::CastSpell {spell_id, casting_method: ironsmith::CastingMethod::Normal, ..}
            if g.players[p.index()].hand.contains(&spell_id) && !hold(g, m, spell_id) => Item::Cast(spell_id),
        LegalAction::ActivateAbility {source, ability_index}
            if !g.current_ability(source, ability_index)?.is_mana_ability()
            && !g.is_face_down(source) => Item::Activate(source, ability_index),
        _ => return None,
    };
    let idx = m.items.iter().position(|&x| x == item)?;
    (idx != m.base).then_some(idx)
}

// Spend idle mana only from the offered actions. Never inspect a library
// or the opponent's hand to decide whether to cycle or use a burn spell.
pub(super) fn tempo(g: &GameState, m: &Menu, pick: usize) -> usize {
    let p = m.actor;
    let us = &g.players[p.index()];
    let them = &g.players[p.index() ^ 1];
    let at_end = g.turn.active_player != p && g.turn.step == Some(Step::End);
    if matches!(m.items[pick], Item::Card(_) | Item::Done)
        && m.source.and_then(|id| g.object(id)).is_some_and(|o| o.name.as_str() == "Collected Company")
    {
        // Do not leave a second eligible creature behind.
        let best = m.items.iter().enumerate().filter_map(|(i, item)| {
            let Item::Card(id) = *item else { return None };
            let o = g.object(id)?;
            if !o.is_creature() || o.owner != p || o.zone != Zone::Library {
                return None;
            }
            let mv = o.mana_cost.as_ref().map_or(0, |cost| cost.mana_value());
            (mv <= 3).then_some((mv, i == pick, i))
        }).max();
        return best.map_or(pick, |(_, _, i)| i);
    }
    if m.items[pick] != Item::Pass || !g.stack.is_empty() {
        return pick;
    }
    let main = g.turn.active_player == p && g.turn.step.is_none();
    if !main && !at_end {
        return pick;
    }
    let lands = g.battlefield.iter().filter(|&&id| {
        g.object(id).is_some_and(|o| g.controller_of(o) == p && o.is_land())
    }).count();
    let land_in_hand = us.hand.iter().any(|&id| g.object(id).is_some_and(|o| o.is_land()));
    let mut best = (0, pick);
    for (i, item) in m.items.iter().enumerate() {
        let score = match *item {
            Item::Activate(id, _) if us.hand.contains(&id) && lands < 5 && !land_in_hand &&
                (at_end || main && us.lands_played_this_turn == 0)
                && g.object(id).is_some_and(|o| matches!(o.name.as_str(),
                    "Lórien Revealed" | "Oliphaunt" | "Generous Ent" | "Troll of Khazad-dûm" | "Eagles of the North")) => 70,
            Item::Cast(id) if us.hand.contains(&id) => {
                let Some(o) = g.object(id) else { continue };
                if main && o.is_creature() && o.mana_cost.as_ref().is_some_and(|c| c.mana_value() > 0) {
                    25
                } else if at_end {
                    match o.name.as_str() {
                        "Lightning Bolt" | "Lava Dart" | "Galvanic Blast" | "Shock" | "Burst Lightning"
                        | "Play with Fire" | "Lightning Strike" | "Skewer the Critics" => {
                            if them.life <= 6 { 100 } else { 30 }
                        }
                        "Consider" | "Opt" | "Brainstorm" | "Think Twice" | "Memory Deluge"
                        | "Impulse" | "Deduce" if us.library.len() > 4 => 50,
                        _ => 0,
                    }
                } else { 0 }
            }
            _ => 0,
        };
        if score > best.0 {
            best = (score, i);
        }
    }
    best.1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finishers::tests::compile;

    #[test]
    fn search_can_activate_before_own_trigger_resolves() {
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let us = PlayerId::from_index(0);
        let source = crate::curriculum::creature("Scout", (2, 2)).build();
        let id = g.create_object_from_definition(&source, us, Zone::Battlefield);
        let mut menu = Menu {
            actor: us,
            source: None,
            stack_card: None,
            base: 0,
            view: 0,
            items: vec![Item::Pass, Item::Activate(id, 0)],
        };
        assert_eq!(idle_pass(&menu, true), None);
        assert_eq!(idle_pass(&menu, false), Some(0));
        menu.items.pop();
        assert_eq!(idle_pass(&menu, true), Some(0));
    }

    #[test]
    fn wait_for_combat_even_when_the_pump_has_an_alternative_cost() {
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let us = PlayerId::from_index(0);
        let boost = compile(
            "Rally",
            "Mana cost: {3}{W}\nType: Instant\nCreatures you control get +1/+1 until end of turn.",
        );
        let id = g.create_object_from_definition(&boost, us, Zone::Hand);
        let menu = Menu {
            actor: us,
            source: None,
            stack_card: None,
            base: 1,
            view: 0,
            items: vec![Item::Pass, Item::CastVia(id, 1)],
        };
        g.turn.step = None;
        assert_eq!(reserve_trick(&g, &menu, 1), 0);
        g.turn.step = Some(Step::DeclareBlockers);
        assert_eq!(reserve_trick(&g, &menu, 1), 1);
    }

    #[test]
    fn keep_removal_until_an_enemy_creature_is_available() {
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let [us, them] = [0, 1].map(PlayerId::from_index);
        let unit = crate::curriculum::creature("Scout", (2, 2)).build();
        let ally = g.create_object_from_definition(&unit, us, Zone::Battlefield);
        let removal = compile(
            "Eliminate",
            "Mana cost: {1}{B}\nType: Instant\nDestroy target creature.",
        );
        let spell = g.create_object_from_definition(&removal, us, Zone::Hand);
        let mut menu = Menu {
            actor: us,
            source: None,
            stack_card: None,
            base: 0,
            view: 0,
            items: vec![Item::Cast(spell), Item::Pass],
        };
        assert_eq!(decision(&g, &menu, true), Some(1));
        let enemy = g.create_object_from_definition(&unit, them, Zone::Battlefield);
        assert_eq!(decision(&g, &menu, true), None);
        menu.source = Some(spell);
        menu.items = vec![
            Item::Target(Target::Object(ally)),
            Item::Target(Target::Object(enemy)),
        ];
        assert_eq!(decision(&g, &menu, true), Some(1));
        menu.source = Some(ally);
        assert_eq!(decision(&g, &menu, true), None);
    }

    #[test]
    fn replay_requires_the_same_card_and_ordered_choices() {
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let [us, them] = [0, 1].map(PlayerId::from_index);
        let spell = compile(
            "Bolt",
            "Mana cost: {R}\nType: Instant\nBolt deals 3 damage to any target.",
        );
        let id = g.create_object_from_definition(&spell, us, Zone::Stack);
        let copy = g.create_object_from_definition(&spell, us, Zone::Stack);
        let expected = Menu {
            actor: us,
            source: Some(id),
            stack_card: stack_card(&g, Some(id)),
            base: 0,
            view: 123,
            items: vec![
                Item::Target(Target::Player(us)),
                Item::Target(Target::Player(them)),
            ],
        };
        let mut next = expected.clone();
        next.source = Some(copy);
        assert!(same_prompt(&expected, &next));
        next.items.reverse();
        assert!(!same_prompt(&expected, &next));
        next.items.reverse();
        next.stack_card = stack_card(&g, Some(copy));
        assert!(!same_prompt(&expected, &next));
    }
}

#[test]
fn default_uses_the_competitive_policy() {
    let k = Knobs::default();
    assert_eq!(k.manual, 0);
    assert!(k.opening && k.strategy && k.responses && k.proactive && k.attachments);
}


#[test]
fn trial_flags_do_not_change_the_opponent() {
    let baseline = Knobs::parse("mode=1").unwrap();
    let trial = baseline.with_options("manual=4,mode=5,conf=55").unwrap();
    assert_eq!((baseline.manual, baseline.reader_mode), (0, 1));
    assert_eq!((trial.manual, trial.reader_mode, trial.reader_conf), (4, 5, 55));
    assert!(baseline.with_options("manual=512").is_err());
}
