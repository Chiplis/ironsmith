//! Trigger and activation windows around declaring attackers.
use super::*;
use ironsmith::{
    AttackTarget, AttackerDeclaration, AttackerInfo, CombatState, DecisionMaker, ManaSymbol,
    StackEntry, StaticAbility, Step, Target, TriggerQueue, Until,
    combat_state::{declare_blockers, is_blocked},
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decision::{LegalAction, SelectFirstDecisionMaker},
    decisions::context::SelectObjectsContext,
    object::AttachmentTarget,
};
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let source = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(source, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
const C: PlayerId = PlayerId(2);
fn three() -> GameState {
    let mut g = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn walker(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Planeswalker])
        .loyalty(10)
        .build();
    g.create_object_from_definition(&d, p, Zone::Battlefield)
}
fn named(g: &GameState, z: Zone, name: &str) -> Vec<ObjectId> {
    g.objects_in_zone(z)
        .into_iter()
        .filter(|&id| g.object(id).is_some_and(|o| o.name == name))
        .collect()
}
fn fund(g: &mut GameState, cost: &str) {
    for pip in cost.chars() {
        use ManaSymbol::*;
        let (symbol, n) = match pip {
            'w' => (White, 1),
            'u' => (Blue, 1),
            'b' => (Black, 1),
            'r' => (Red, 1),
            'g' => (Green, 1),
            x => (Colorless, x.to_digit(10).unwrap()),
        };
        g.player_mut(A).unwrap().mana_pool.add(symbol, n);
    }
}
fn action(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| match a {
            LegalAction::ActivateAbility { source, .. } => *source == id,
            _ => false,
        })
}
fn act<D: DecisionMaker>(
    game: &mut GameState,
    player: PlayerId,
    action: LegalAction,
    dm: &mut D,
) -> Result<(), String> {
    use ironsmith::{PriorityLoopState, PriorityResponse};
    let requested_method = match &action {
        LegalAction::CastSpell { casting_method, .. } => Some(casting_method.clone()),
        _ => None,
    };
    let mut queue = TriggerQueue::new();
    let mut state = PriorityLoopState::new(game.players_in_game());
    game.turn.priority_player = Some(player);
    let mut result = ironsmith::game_loop::apply_priority_response_with_dm(
        game,
        &mut queue,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        dm,
    );
    for _ in 0..24 {
        if result.is_err()
            || (state.pending_cast.is_none()
                && state.pending_method_selection.is_none()
                && state.pending_activation.is_none())
        {
            break;
        }
        if let Some(pending) = &state.pending_method_selection {
            let index = pending
                .available_methods
                .iter()
                .position(|choice| Some(&choice.method) == requested_method.as_ref())
                .ok_or_else(|| "requested casting method lost".to_string())?;
            result = ironsmith::game_loop::apply_priority_response_with_dm(
                game,
                &mut queue,
                &mut state,
                &PriorityResponse::CastingMethodChoice(index),
                dm,
            );
        } else {
            let context = match &result {
                Ok(ironsmith::decision::GameProgress::NeedsDecisionCtx(context)) => context.clone(),
                other => return Err(format!("pending action has no decision: {other:?}")),
            };
            result = ironsmith::game_loop::apply_decision_context_with_dm(
                game, &mut queue, &mut state, &context, dm,
            );
        }
    }
    result.map_err(|error| format!("{error:?}"))?;
    if state.pending_cast.is_some()
        || state.pending_method_selection.is_some()
        || state.pending_activation.is_some()
    {
        return Err("action exceeded decision bound".into());
    }
    // Cast triggers live in the local queue.
    ironsmith::game_loop::put_triggers_on_stack_with_dm(game, &mut queue, dm).unwrap();
    Ok(())
}

fn pay(g: &mut GameState, id: ObjectId) {
    let a = action(g, id).expect("expected payable action");
    act(g, A, a, &mut SelectFirstDecisionMaker).unwrap();
    assert!(!g.stack.is_empty());
}
fn resolve(g: &mut GameState) {
    ironsmith::game_loop::resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}
fn declare(g: &mut GameState, ids: &[ObjectId], target: AttackTarget) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut q = TriggerQueue::new();
    let mut combat = CombatState::default();
    let ds = ids
        .iter()
        .map(|&creature| {
            g.remove_summoning_sickness(creature);
            AttackerDeclaration {
                creature,
                target: target.clone(),
            }
        })
        .collect::<Vec<_>>();
    g.refresh_continuous_state().unwrap();
    ironsmith::apply_attacker_declarations(g, &mut combat, &mut q, &ds).unwrap();
    g.combat = Some(combat);
    ironsmith::put_triggers_on_stack(g, &mut q).unwrap();
}
fn finish(g: &mut GameState) {
    for _ in 0..10 {
        if g.stack.is_empty() {
            return;
        }
        resolve(g);
    }
    panic!("undrained stack");
}
fn body(g: &mut GameState, p: PlayerId, name: &str, power: i32) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(power, 8))
        .build();
    g.create_object_from_definition(&d, p, Zone::Battlefield)
}
fn incoming(g: &mut GameState, x: ObjectId) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.combat
        .get_or_insert_with(CombatState::default)
        .attackers
        .push(AttackerInfo {
            creature: x,
            target: AttackTarget::Player(B),
        });
    g.tap(x);
}
fn boast(c: &Case, key: &str, cost: &str) {
    let mut g = game();
    let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let p = if key == "control" { B } else { A };
    let support = body(&mut g, p, "Ally", 2);
    let dead = body(&mut g, p, "Fallen", 1);
    g.move_object_by_effect(dead, Zone::Graveyard).unwrap();
    if c.name == "Sigurd, Jarl of Ravensthorpe" {
        let d = CardDefinitionBuilder::new(CardId::new(), "Story")
            .card_types(vec![CardType::Enchantment])
            .subtypes(vec![ironsmith::Subtype::Saga])
            .build();
        g.create_object_from_definition(&d, p, Zone::Battlefield);
    }
    let available = |g: &GameState, p| {
        ironsmith::compute_legal_actions(g, p)
            .unwrap()
            .iter()
            .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
    };
    if p == A {
        fund(&mut g, cost);
    }
    assert!(!available(&g, A));
    if key == "entry" {
        let mut put = g.clone();
        incoming(&mut put, x);
        assert!(!available(&put, A));
    }
    declare(&mut g, &[x], AttackTarget::Player(B));
    if key == "control" {
        g.set_current_controller(x, B).unwrap();
        g.turn.priority_player = Some(B);
        let mut pool = game();
        fund(&mut pool, cost);
        g.player_mut(B).unwrap().mana_pool = pool.player(A).unwrap().mana_pool.clone();
        assert_eq!(g.current_controller(support), Some(B));
        assert!(available(&g, B));
    } else {
        assert!(available(&g, A));
        for step in [Step::DeclareBlockers, Step::CombatDamage, Step::EndCombat] {
            g.turn.step = Some(step);
            g.combat.as_mut().unwrap().block_declaration_complete = true;
            assert!(available(&g, A));
        }
        g.combat = None;
        for (phase, step) in [
            (Phase::NextMain, None),
            (Phase::Ending, Some(Step::End)),
            (Phase::Ending, Some(Step::Cleanup)),
        ] {
            g.turn.phase = phase;
            g.turn.step = step;
            g.turn.priority_player = Some(A);
            assert!(available(&g, A));
        }
    }
}
fn ninja(c: &Case, key: &str) {
    let mut g = game();
    let x = creature(&mut g, "Scout", 1, 2);

    let (cost, id, name, satoru) = if c.name == "Satoru Umezawa" {
        let s = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let d = CardDefinitionBuilder::new(CardId::new(), "Visitor")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        (
            "2ub",
            g.create_object_from_definition(&d, A, Zone::Hand),
            "Visitor",
            Some(s),
        )
    } else {
        let cost = match c.name.as_str() {
            "Yuffie, Materia Hunter" => "1r",
            "Yuriko, the Tiger's Shadow" => "ub",
            "Kaito, Bane of Nightmares" => "1ub",
            _ => "1u",
        };
        let z = if c.name == "Yuriko, the Tiger's Shadow" && c.comment.starts_with("Commander") {
            Zone::Command
        } else {
            Zone::Hand
        };
        (
            cost,
            g.create_object_from_definition(&c.def, A, z),
            c.name.as_str(),
            None,
        )
    };
    g.remove_summoning_sickness(x);
    g.tap(x);
    let target = if key == "target" {
        AttackTarget::Planeswalker(walker(&mut g, B))
    } else {
        AttackTarget::Player(B)
    };
    let mut combat = CombatState::default();
    combat.attackers.push(AttackerInfo {
        creature: x,
        target: target.clone(),
    });
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.combat = Some(combat);
    fund(&mut g, cost);
    assert!(action(&g, id).is_none());
    g.turn.step = Some(Step::DeclareBlockers);
    g.combat.as_mut().unwrap().block_declaration_complete = true;
    assert!(action(&g, id).is_some());
    if key == "steps" {
        for step in [Step::CombatDamage, Step::EndCombat] {
            g.turn.step = Some(step);
            assert!(action(&g, id).is_some());
        }
        g.turn.phase = Phase::Ending;
        g.turn.step = Some(Step::End);
        assert!(action(&g, id).is_none());
    } else {
        if key == "strike" {
            g.add_counters(x, CounterType::FirstStrike, 1).unwrap();
            g.turn.step = Some(Step::CombatDamage);
            let combat = g.combat.clone().unwrap();
            ironsmith::execute_combat_damage_step(&mut g, &combat, true);
            assert_eq!(g.player(B).unwrap().life, 19);
        }
        pay(&mut g, id);
        assert_eq!(named(&g, Zone::Hand, "Scout").len(), 1);
        if key == "reveal" {
            assert!(g.is_revealed_by_pending_ninjutsu(id));
            assert_eq!(g.object(id).unwrap().zone, Zone::Hand);
        }
        if key == "remove" {
            g.move_object_by_effect(satoru.unwrap(), Zone::Graveyard)
                .unwrap();
        }
        if key == "reveal" {
            let mut removed = g.clone();
            removed.move_object_by_effect(id, Zone::Graveyard).unwrap();
            finish(&mut removed);
            assert!(named(&removed, Zone::Battlefield, name).is_empty());
        }
        // Satoru triggers above the granted ninjutsu ability.
        finish(&mut g);
        let ids = named(&g, Zone::Battlefield, name);
        assert_eq!(ids.len(), 1);
        let ninja = ids[0];
        assert!(g.is_tapped(ninja));
        assert!(!g.creature_attacked_this_turn(ninja));
        let combat = g.combat.clone().unwrap();
        assert_eq!(combat.attackers.len(), 1);
        assert_eq!(combat.attackers[0].creature, ninja);
        assert_eq!(combat.attackers[0].target, target);
        if key == "strike" {
            ironsmith::execute_combat_damage_step(&mut g, &combat, false);
            assert!(g.player(B).unwrap().life < 19);
        }
    }
}
fn attack_source(g: &mut GameState, c: &Case) -> ObjectId {
    let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if c.def.card.is_creature() {
        return x;
    }
    let y = creature(g, "Bearer", 2, 4);
    if c.name != "Behind the Scenes" {
        assert!(g.attach_object_to_target(x, AttachmentTarget::Object(y)));
    }
    g.refresh_continuous_state().unwrap();
    y
}
fn annihilator(c: &Case, key: &str, n: usize) {
    let mut g = game();
    let x = attack_source(&mut g, c);
    let target = if key == "walker" {
        AttackTarget::Planeswalker(walker(&mut g, B))
    } else {
        AttackTarget::Player(B)
    };
    for _ in usize::from(key == "walker")..n {
        body(&mut g, B, "Victim", 2);
    }
    declare(&mut g, &[x], target);
    assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
    assert!(!g.stack.is_empty());
    assert_eq!(
        g.battlefield.len(),
        n + if c.def.card.is_creature() { 1 } else { 2 }
    );
    finish(&mut g);
    assert_eq!(g.objects_in_zone(Zone::Graveyard).len(), n);
    assert!(
        g.battlefield
            .iter()
            .all(|&o| g.current_controller(o) != Some(B))
    );
    let combat = g.combat.clone().unwrap();
    assert!(combat.attackers.iter().any(|a| a.creature == x));
    if key == "walker" {
        g.turn.step = Some(Step::DeclareBlockers);
        let mut block = g.clone();
        let blockers = (0..3)
            .map(|_| {
                let id = body(&mut block, B, "Flash guard", 2);
                change(
                    &mut block,
                    id,
                    Modification::AddAbility(StaticAbility::flying()),
                );
                (id, x)
            })
            .collect();
        declare_blockers(&mut block, &mut combat.clone(), blockers).unwrap();
        g.turn.step = Some(Step::CombatDamage);
        assert!(ironsmith::execute_combat_damage_step(&mut g, &combat, false).is_empty());
        assert_eq!(g.player(B).unwrap().life, 20);
    }
}
struct Enlist(ObjectId);
impl DecisionMaker for Enlist {
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|a| a.id == self.0 && a.legal)
            .map(|a| a.id)
            .collect()
    }
}
fn enlist(c: &Case, key: &str) {
    let mut base = game();
    let x = attack_source(&mut base, c);
    base.remove_summoning_sickness(x);
    base.turn.phase = Phase::Combat;
    base.turn.step = Some(Step::DeclareAttackers);
    let helper = creature(&mut base, "Helper", 4, 4);
    let before = base.calculated_power(x).unwrap();
    let cases: &[&str] = match key {
        "eligible" => &["fresh", "tapped", "attack", "haste"],
        "once" => &["pair", "two"],
        "timing" => &["none", "normal"],
        _ => &["normal"],
    };
    for &mode in cases {
        let mut g = base.clone();
        g.remove_summoning_sickness(helper);
        let mut ids = vec![x];
        let mut other = None;
        match mode {
            "fresh" => g.set_summoning_sick(helper),
            "tapped" => g.tap(helper),
            "attack" => {
                change(
                    &mut g,
                    helper,
                    Modification::AddAbility(StaticAbility::vigilance()),
                );
                ids.push(helper);
            }
            "haste" => {
                g.set_summoning_sick(helper);
                change(
                    &mut g,
                    helper,
                    Modification::AddAbility(StaticAbility::haste()),
                );
            }
            "two" => {
                let y = creature(&mut g, "Alternate", 2, 4);
                g.remove_summoning_sickness(y);
                other = Some(y);
            }
            "pair" => {
                // Avoid the legend rule removing one of the two Aradeshes.
                let second = if c.name == "Aradesh, the Founder" {
                    let mut d = c.def.clone();
                    d.card.name = "Second enlisting attacker".into();
                    d.card.id = CardId::new();
                    g.create_object_from_definition(&d, A, Zone::Battlefield)
                } else {
                    attack_source(&mut g, c)
                };
                g.remove_summoning_sickness(second);
                ids.push(second);
                other = Some(second);
            }
            _ => {}
        }
        let mut combat = CombatState::default();
        let mut q = TriggerQueue::new();
        let ds = ids
            .iter()
            .map(|&creature| AttackerDeclaration {
                creature,
                target: AttackTarget::Player(B),
            })
            .collect::<Vec<_>>();
        let mut dm = Enlist(if mode == "none" { x } else { helper });
        ironsmith::game_loop::apply_attacker_declarations_with_dm(
            &mut g,
            &mut combat,
            &mut q,
            &ds,
            &mut dm,
        )
        .unwrap();
        g.combat = Some(combat);
        let paid = !matches!(mode, "fresh" | "attack" | "tapped" | "none");
        assert_eq!(g.is_tapped(helper), paid || mode == "tapped");
        assert_eq!(g.calculated_power(x), Some(before));
        if paid {
            assert!(!q.entries.is_empty());
        }
        ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
        finish(&mut g);
        assert_eq!(
            g.calculated_power(x),
            Some(before + if paid { 4 } else { 0 })
        );
        if mode == "pair" {
            assert_eq!(g.calculated_power(other.unwrap()), Some(before));
        }
        if mode == "two" {
            assert!(!g.is_tapped(other.unwrap()));
        }
    }
}
fn melee(c: &Case, key: &str) {
    let mut g = three();
    let x = attack_source(&mut g, c);
    let p = g.calculated_power(x).unwrap();
    let y = creature(&mut g, "Wing", 1, 1);
    let first = if key == "walker" {
        AttackTarget::Planeswalker(walker(&mut g, B))
    } else {
        AttackTarget::Player(B)
    };
    let mut ds = vec![AttackerDeclaration {
        creature: x,
        target: first,
    }];
    if key != "entry" {
        ds.push(AttackerDeclaration {
            creature: y,
            target: AttackTarget::Player(C),
        });
    }
    for id in [x, y] {
        g.remove_summoning_sickness(id);
    }
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    ironsmith::apply_attacker_declarations(&mut g, &mut combat, &mut q, &ds).unwrap();
    g.combat = Some(combat);
    assert!(!q.entries.is_empty());
    ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
    if key == "gone" {
        g.move_object_by_effect(y, Zone::Graveyard).unwrap();
        g.player_mut(C).unwrap().has_lost = true;
    } else if key == "entry" {
        g.combat.as_mut().unwrap().attackers.push(AttackerInfo {
            creature: y,
            target: AttackTarget::Player(C),
        });
    }
    finish(&mut g);
    assert_eq!(
        g.calculated_power(x),
        Some(p + if key == "gone" { 2 } else { 1 })
    );
}
fn mentor(c: &Case) {
    for grow in [false, true] {
        let mut g = game();
        let x = attack_source(&mut g, c);
        let p = g.calculated_power(x).unwrap();
        let y = creature(&mut g, "Trainee", p - 1, 4);
        declare(&mut g, &[x, y], AttackTarget::Player(B));
        assert!(!g.stack.is_empty());
        if grow {
            g.add_counters(y, CounterType::PlusOnePlusOne, 1).unwrap();
        }
        finish(&mut g);
        assert_eq!(g.counter_count(y, CounterType::PlusOnePlusOne), 1);
    }
}
fn power(g: &mut GameState, x: ObjectId, p: i32) {
    change(
        g,
        x,
        Modification::SetPowerToughness {
            power: p.into(),
            toughness: 8.into(),
            sublayer: PtSublayer::Setting,
        },
    );
}
fn evasion(c: &Case, key: &str) {
    let mut g = game();
    let x = attack_source(&mut g, c);
    let y = body(&mut g, B, "Guard", 3);
    change(&mut g, y, Modification::AddAbility(StaticAbility::reach()));
    let can = |g: &GameState| ironsmith::can_block(g.object(x).unwrap(), g.object(y).unwrap(), g);
    if key == "zero" {
        power(&mut g, x, -1);
        power(&mut g, y, 0);
        assert!(!can(&g));
        power(&mut g, y, -2);
        assert!(can(&g));
        let mut combat = CombatState::default();
        combat.attackers.push(AttackerInfo {
            creature: x,
            target: AttackTarget::Player(B),
        });
        ironsmith::execute_combat_damage_step(&mut g, &combat, false);
        assert_eq!(g.player(B).unwrap().life, 20);
    } else {
        let p = if key == "three" {
            3
        } else {
            g.calculated_power(x).unwrap()
        };
        power(&mut g, y, p);
        assert!(can(&g));
        let mut combat = CombatState::default();
        combat.attackers.push(AttackerInfo {
            creature: x,
            target: AttackTarget::Player(B),
        });
        declare_blockers(&mut g, &mut combat, vec![(y, x)]).unwrap();
        g.combat = Some(combat);
        power(&mut g, y, if key == "three" { 2 } else { p + 1 });
        assert!(!can(&g));
        assert!(is_blocked(g.combat.as_ref().unwrap(), x));
    }
}
thread_local! {
    static ZOMBIE:CardDefinition=ironsmith_compiler_runtime::compile_to_runtime_definition(
        "Decayed Zombie","Mana cost: {B}\nType: Creature — Zombie\nPower/Toughness: 2/2\nDecayed",false).unwrap();
}
fn trigger(g: &mut GameState, q: &mut TriggerQueue) {
    ironsmith::game_loop::try_drain_pending_trigger_events(g, q).unwrap();
    ironsmith::put_triggers_on_stack(g, q).unwrap();
    finish(g);
}
fn zombie(g: &mut GameState, c: &Case) -> ObjectId {
    if c.scenario.starts_with("shared:") {
        return ZOMBIE.with(|d| g.create_token_object_from_definition(d, A, Zone::Battlefield));
    }
    let mut q = TriggerQueue::new();
    match c.name.as_str() {
        "Jadar, Ghoulcaller of Nephalia" => {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
            ironsmith::game_loop::generate_and_queue_step_triggers(g, &mut q);
            trigger(g, &mut q);
        }
        "Hobbling Zombie" | "Ghoulish Procession" => {
            let s = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            let dead = if c.name == "Hobbling Zombie" {
                s
            } else {
                creature(g, "Victim", 1, 1)
            };
            g.move_object_by_effect(dead, Zone::Graveyard).unwrap();
            trigger(g, &mut q);
        }
        _ => {
            let mut targets = vec![];
            match c.name.as_str() {
                "No Way Out" => targets.push(Target::Player(B)),
                "Flip the Switch" => {
                    let d = CardDefinitionBuilder::new(CardId::new(), "Fizzle")
                        .card_types(vec![CardType::Sorcery])
                        .build();
                    let id = g.create_object_from_definition(&d, B, Zone::Stack);
                    g.push_to_stack(StackEntry::new(id, B));
                    targets.push(Target::Object(id));
                }
                "Revenge of the Drowned" | "Startle" => {
                    // Startle also draws a card. An empty library ends this game.
                    if c.name == "Startle" {
                        let d = CardDefinitionBuilder::new(CardId::new(), "Draw")
                            .card_types(vec![CardType::Land])
                            .build();
                        g.create_object_from_definition(&d, A, Zone::Library);
                    }
                    targets.push(Target::Object(body(g, B, "Target", 3)))
                }
                "Ghoulcaller's Harvest" => {
                    let y = creature(g, "Fallen", 2, 2);
                    g.move_object_by_effect(y, Zone::Graveyard).unwrap();
                }
                _ => {}
            }
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(s, A).with_targets(targets));
            resolve(g);
            trigger(g, &mut q);
        }
    }
    g.battlefield
        .iter()
        .copied()
        .find(|&x| {
            g.object(x).unwrap().kind == ironsmith::ObjectKind::Token && g.current_is_creature(x)
        })
        .expect("decayed Zombie")
}
fn decayed(c: &Case, key: &str) {
    let mut g = game();
    let x = zombie(&mut g, c);
    if c.scenario.starts_with("shared:") {
        g.set_summoning_sick(x);
    }
    let opponent = body(&mut g, B, "Opponent", 2);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    assert!(!ironsmith::can_attack(g.object(x).unwrap(), &g));
    assert!(!ironsmith::can_block(
        g.object(opponent).unwrap(),
        g.object(x).unwrap(),
        &g
    ));
    g.remove_summoning_sickness(x);
    assert!(ironsmith::can_attack(g.object(x).unwrap(), &g));
    let mut stay = g.clone();
    declare(&mut stay, &[], AttackTarget::Player(B));
    stay.turn.step = Some(Step::EndCombat);
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::generate_and_queue_step_triggers(&mut stay, &mut q);
    trigger(&mut stay, &mut q);
    assert!(stay.battlefield.contains(&x));
    declare(&mut g, &[x], AttackTarget::Player(B));
    assert!(!g.stack.is_empty());
    finish(&mut g);
    if key == "loss" {
        change(&mut g, x, Modification::RemoveAllAbilities);
    }
    assert!(g.battlefield.contains(&x));
    g.turn.step = Some(Step::EndCombat);
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::generate_and_queue_step_triggers(&mut g, &mut q);
    trigger(&mut g, &mut q);
    assert!(!g.battlefield.contains(&x));
}
pub(super) fn run(c: &Case) {
    let p = c
        .scenario
        .trim_start_matches("shared:")
        .split(':')
        .collect::<Vec<_>>();
    match p[0] {
        "boast" => boast(c, p[1], p[2]),
        "ninja" => ninja(c, p[1]),
        "annihilator" => annihilator(c, p[1], p[2].parse().unwrap()),
        "enlist" => enlist(c, p[1]),
        "mentor" => mentor(c),
        "melee" => melee(c, p[1]),
        "decayed" => decayed(c, p[1]),
        "evasion" => evasion(c, p[1]),
        _ => unreachable!(),
    }
}
