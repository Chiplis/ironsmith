//! Party and combat checks, including combat damage assignment choices.
use super::myriad::{act, attacks, fund};
use super::*;
use ironsmith::{
    Ability, AttackTarget, AttackerDeclaration, AttackerInfo, ChooseSpec, CombatState,
    DecisionMaker, Effect, LegalAction, StackEntry, StaticAbility, Step, Subtype, Target,
    TriggerQueue, Until,
    combat_state::{combat_damage_assignment_player, declare_blockers, is_blocking},
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, TargetsContext},
    game_loop::{
        put_triggers_on_stack_with_dm, queue_combat_damage_triggers,
        try_drain_pending_trigger_events,
    },
};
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
fn body(g: &mut GameState, p: PlayerId, abilities: Vec<StaticAbility>) -> ObjectId {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Combatant")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 8));
    for a in abilities {
        b = b.with_ability(Ability::static_ability(a));
    }
    let x = g.create_object_from_definition(&b.build(), p, Zone::Battlefield);
    g.remove_summoning_sickness(x);
    x
}
fn fight(attacker: ObjectId, target: AttackTarget) -> CombatState {
    let mut combat = CombatState::default();
    combat.attackers.push(AttackerInfo {
        creature: attacker,
        target,
    });
    combat
}
struct Exert(bool);
impl DecisionMaker for Exert {
    fn decide_boolean(&mut self, _: &GameState, ctx: &BooleanContext) -> bool {
        self.0 && ctx.can_accept
    }
}
fn declare(g: &mut GameState, ds: &[(ObjectId, AttackTarget)], accept: bool) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = ds
        .iter()
        .map(|(id, target)| {
            g.remove_summoning_sickness(*id);
            AttackerDeclaration {
                creature: *id,
                target: target.clone(),
            }
        })
        .collect::<Vec<_>>();
    g.refresh_continuous_state().unwrap();
    ironsmith::game_loop::apply_attacker_declarations_with_dm(
        g,
        &mut combat,
        &mut q,
        &ds,
        &mut Exert(accept),
    )
    .unwrap();
    g.combat = Some(combat);
    q
}
fn stack(g: &mut GameState, q: &mut TriggerQueue) {
    ironsmith::game_loop::put_triggers_on_stack_with_dm(g, q, &mut First).unwrap();
}
fn finish(g: &mut GameState) {
    for _ in 0..12 {
        if g.stack.is_empty() {
            return;
        }
        ironsmith::game_loop::resolve_stack_entry_with(g, &mut First)
            .unwrap()
            .expect_complete();
    }
    panic!("unexpected trigger loop")
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let source = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(source, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
struct Choose(ObjectId);
impl DecisionMaker for Choose {
    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
        vec![Target::Object(self.0)]
    }
}
fn battalion(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let x = creature(&mut g, "Left", 1, 2);
    let y = creature(&mut g, "Right", 1, 2);
    let guard = body(&mut g, B, vec![StaticAbility::reach()]);
    let before = g.calculated_power(id).unwrap();
    let mut ds = vec![(id, AttackTarget::Player(B)), (x, AttackTarget::Player(B))];
    let no = declare(&mut g.clone(), &ds, false);
    assert!(no.entries.iter().all(|e| e.source != id));
    ds.push((y, AttackTarget::Player(B)));
    let mut q = declare(&mut g, &ds, false);
    assert_eq!(q.entries.iter().filter(|e| e.source == id).count(), 1);
    let top = g.create_object_from_definition(&c.def, A, Zone::Library);
    let stable = g.object(top).unwrap().stable_id;
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Choose(guard)).unwrap();
    assert_eq!(g.stack.len(), 1);
    for t in [x, y] {
        g.move_object_by_effect(t, Zone::Graveyard).unwrap();
    }
    if c.scenario == "illegal" {
        g.move_object_by_effect(guard, Zone::Graveyard).unwrap();
        finish(&mut g);
        assert_eq!(g.player(A).unwrap().life, 20);
        return;
    }
    finish(&mut g);
    match c.name.as_str() {
        "Firemane Avenger" => {
            assert_eq!(g.damage_on(guard), 3);
            assert_eq!(g.player(A).unwrap().life, 23);
        }
        "Bomber Corps" => assert_eq!(g.damage_on(guard), 1),
        "Firefist Striker" => assert!(!ironsmith::can_block(
            g.object(id).unwrap(),
            g.object(guard).unwrap(),
            &g
        )),
        "Boros Strike-Captain" => assert!(
            g.exile
                .contains(&g.find_object_by_stable_id(stable).unwrap())
        ),
        _ => {
            let ability = match c.name.as_str() {
                "Wojek Halberdiers" => Some(StaticAbility::first_strike()),
                "Legion Loyalist" => Some(StaticAbility::trample()),
                "Daring Skyjek" => Some(StaticAbility::flying()),
                "Ordruun Veteran" => Some(StaticAbility::double_strike()),
                "Boros Mastiff" => Some(StaticAbility::lifelink()),
                "Frontline Medic" => Some(StaticAbility::indestructible()),
                _ => None,
            };
            if let Some(a) = ability {
                assert!(g.object_has_ability(id, &a));
            } else {
                let bonus = match c.name.as_str() {
                    "Tajic, Blade of the Legion" => 5,
                    "Boros Elite" | "Warmind Infantry" => 2,
                    "Nav Squad Commandos" => 1,
                    _ => unreachable!(),
                };
                assert_eq!(g.calculated_power(id), Some(before + bonus));
            }
        }
    }
}
fn group(c: &Case, key: &str) {
    let mut g = three();
    let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let y = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    for id in [x, y] {
        g.remove_summoning_sickness(id);
    }
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.refresh_continuous_state().unwrap();
    assert!(!attacks(&g, &[(x, B)]));
    assert!(attacks(&g, &[(x, B), (y, C)]));
    if matches!(key, "must" | "both") {
        assert!(attacks(&g, &[]));
        change(
            &mut g,
            x,
            Modification::AddAbility(StaticAbility::must_attack()),
        );
        assert!(!attacks(&g, &[]));
        assert!(attacks(&g, &[(x, B), (y, B)]));
    }
    declare(
        &mut g,
        &[(x, AttackTarget::Player(B)), (y, AttackTarget::Player(C))],
        false,
    );
    g.move_object_by_effect(y, Zone::Graveyard).unwrap();
    assert!(
        g.combat
            .as_ref()
            .unwrap()
            .attackers
            .iter()
            .any(|a| a.creature == x)
    );
    if matches!(
        c.name.as_str(),
        "Bonded Horncrest"
            | "Wojek Bodyguard"
            | "Loyal Pegasus"
            | "Ember Beast"
            | "Mogg Flunkies"
            | "Jackal Familiar"
    ) {
        let mut g = game();
        let x = g.create_object_from_definition(&c.def, B, Zone::Battlefield);
        let y = g.create_object_from_definition(&c.def, B, Zone::Battlefield);
        let left = creature(&mut g, "Left", 1, 3);
        let right = creature(&mut g, "Right", 1, 3);
        let mut combat = fight(left, AttackTarget::Player(B));
        combat.attackers.push(AttackerInfo {
            creature: right,
            target: AttackTarget::Player(B),
        });
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareBlockers);
        assert!(declare_blockers(&mut g.clone(), &mut combat.clone(), vec![(x, left)]).is_err());
        if key == "both" {
            change(
                &mut g,
                x,
                Modification::AddAbility(StaticAbility::must_block()),
            );
            assert!(declare_blockers(&mut g.clone(), &mut combat.clone(), vec![]).is_err());
        }
        declare_blockers(&mut g, &mut combat, vec![(x, left), (y, right)]).unwrap();
        g.combat = Some(combat);
        g.move_object_by_effect(y, Zone::Graveyard).unwrap();
        assert!(is_blocking(g.combat.as_ref().unwrap(), x));
    }
}
fn member(g: &mut GameState, kind: Subtype) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Member")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![kind])
        .power_toughness(PowerToughness::fixed(1, 3))
        .build();
    g.create_object_from_definition(&d, A, Zone::Battlefield)
}
fn available(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}
fn price(c: &Case, cost: &str) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    body(&mut g, B, vec![]);
    let dead = creature(&mut g, "Corpse", 2, 3);
    g.move_object_by_effect(dead, Zone::Graveyard).unwrap();
    fund(&mut g, cost);
    member(&mut g, Subtype::Warrior);
    assert!(available(&g, id).is_none());
    member(&mut g, Subtype::Rogue);
    let a = available(&g, id).expect("discounted cost");
    // Check every intermediate announcement and payment prompt. Targets
    // and mana choices are allowed, priority to respond is not.
    use ironsmith::{
        PriorityLoopState, PriorityResponse, decision::GameProgress,
        decisions::context::DecisionContext,
    };
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let mut progress = ironsmith::game_loop::apply_priority_response_with_dm(
        &mut g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(a),
        &mut First,
    )
    .unwrap();
    for _ in 0..24 {
        if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("cost payment interrupted")
        };
        assert!(
            !matches!(ctx, DecisionContext::Priority(_)),
            "priority before cost paid"
        );
        progress = ironsmith::game_loop::apply_decision_context_with_dm(
            &mut g, &mut q, &mut state, &ctx, &mut First,
        )
        .unwrap();
    }
    assert!(state.pending_cast.is_none() && state.pending_method_selection.is_none());
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
}
fn party_count(c: &Case) {
    for remove in [false, true] {
        let mut g = game();
        let target = body(&mut g, B, vec![]);
        let mut q = TriggerQueue::new();
        let id = if c.name == "Grotag Bug-Catcher" {
            let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            q = declare(&mut g, &[(x, AttackTarget::Player(B))], false);
            x
        } else {
            let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let stable = g.object(spell).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(spell, A));
            finish(&mut g);
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            g.find_object_by_stable_id(stable).unwrap()
        };
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Choose(target)).unwrap();
        assert_eq!(g.stack.len(), 1);
        let old = g.calculated_power(id).unwrap();
        let all = [
            Subtype::Warrior,
            Subtype::Cleric,
            Subtype::Wizard,
            Subtype::Rogue,
        ];
        let other = all
            .into_iter()
            .find(|k| !g.object(id).unwrap().subtypes.contains(k))
            .unwrap();
        member(&mut g, other);
        let mut count = 2;
        if remove {
            if matches!(c.name.as_str(), "Grotag Bug-Catcher" | "Emeria Captain") {
                for k in all {
                    member(&mut g, k);
                }
                count = 4;
            } else {
                g.move_object_by_effect(id, Zone::Graveyard).unwrap();
                count = 1;
            }
        }
        finish(&mut g);
        match c.name.as_str() {
            "Grotag Bug-Catcher" => assert_eq!(g.calculated_power(id), Some(old + count)),
            "Emeria Captain" => assert_eq!(
                g.counter_count(id, CounterType::PlusOnePlusOne),
                count as u32
            ),
            "Ardent Electromancer" => assert_eq!(g.player(A).unwrap().mana_pool.red, count as u64),
            "Malakir Blood-Priest" => {
                assert_eq!(g.player(A).unwrap().life, 20 + count);
                assert_eq!(g.player(B).unwrap().life, 20 - count);
            }
            "Drana's Silencer" => assert_eq!(g.calculated_power(target), Some(3 - count)),
            "Kabira Outrider" => assert_eq!(g.calculated_power(target), Some(3 + count)),
            "Shepherd of Heroes" => assert_eq!(g.player(A).unwrap().life, 20 + 2 * count),
            "Squad Commander" => assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&x| g.object(x).unwrap().kind == ironsmith::ObjectKind::Token)
                    .count(),
                count as usize
            ),
            "Thundering Sparkmage" => assert_eq!(g.damage_on(target), count as u32),
            _ => unreachable!(),
        }
    }
}
fn phase(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::generate_and_queue_step_triggers(g, &mut q);
    stack(g, &mut q);
}
fn full(c: &Case, role: &str) {
    for complete in [false, true] {
        let mut g = game();
        let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let old = g.calculated_power(x).unwrap();
        for (_, k) in [
            ("cleric", Subtype::Cleric),
            ("warrior", Subtype::Warrior),
            ("wizard", Subtype::Wizard),
            ("rogue", Subtype::Rogue),
        ]
        .into_iter()
        .filter(|(kind, _)| *kind != role)
        .take(if complete { 3 } else { 2 })
        {
            member(&mut g, k);
        }
        body(&mut g, B, vec![]);
        match c.name.as_str() {
            "The Destined Black Mage" => {
                let d = CardDefinitionBuilder::new(CardId::new(), "Relic")
                    .card_types(vec![CardType::Artifact])
                    .mana_cost(ironsmith::ManaCost::from_generic(1))
                    .build();
                let id = g.create_object_from_definition(&d, A, Zone::Hand);
                fund(&mut g, "1");
                let a = available(&g, id).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                finish(&mut g);
                assert_eq!(g.player(B).unwrap().life, if complete { 17 } else { 19 });
            }
            "The Destined White Mage" => {
                g.push_to_stack(StackEntry::ability(x, A, vec![Effect::gain_life(1)]));
                finish(&mut g);
                let mut q = TriggerQueue::new();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Choose(x)).unwrap();
                finish(&mut g);
                assert_eq!(
                    g.counter_count(x, CounterType::PlusOnePlusOne),
                    if complete { 3 } else { 1 }
                );
            }
            "The Destined Thief" => {
                for _ in 0..4 {
                    g.create_object_from_definition(&c.def, A, Zone::Library);
                }
                let events = ironsmith::execute_combat_damage_step(
                    &mut g,
                    &fight(x, AttackTarget::Player(B)),
                    false,
                );
                let mut q = TriggerQueue::new();
                queue_combat_damage_triggers(&mut g, &events, &mut q);
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                stack(&mut g, &mut q);
                finish(&mut g);
                assert_eq!(
                    g.player(A).unwrap().hand.len(),
                    if complete { 3 } else { 0 }
                );
            }
            _ => {
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                phase(&mut g);
                if c.name == "The Destined Warrior" {
                    finish(&mut g);
                    assert_eq!(
                        g.calculated_power(x),
                        Some(old + if complete { 3 } else { 1 })
                    );
                } else {
                    assert_eq!(g.stack.len(), usize::from(complete));
                }
            }
        }
    }
}
fn deal(g: &mut GameState, x: ObjectId) {
    g.push_to_stack(StackEntry::ability(
        x,
        A,
        vec![Effect::deal_damage(3, ChooseSpec::SpecificPlayer(B))],
    ));
    finish(g);
    assert_eq!(g.player(B).unwrap().life, 17);
    assert_eq!(
        g.turn_store.turn_history.total_life_lost_for_players(&[B]),
        3
    );
}
fn damage(c: &Case, p: &[&str]) {
    let mut g = three();
    let src = creature(&mut g, "Source", 2, 4);
    let key = p[0];
    if c.name == "Neheb, the Eternal" {
        let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        deal(&mut g, src);
        if key == "recover" {
            g.gain_life(B, 3);
        }
        if key == "gone" {
            assert!(g.leave_game(B).unwrap());
            assert_eq!(
                g.turn_store.turn_history.total_life_lost_for_players(&[B]),
                3,
                "loss retained after exit"
            );
        }
        if key == "removed" {
            g.move_object_by_effect(x, Zone::Graveyard).unwrap();
        }
        g.turn.phase = Phase::NextMain;
        g.turn.step = None;
        phase(&mut g);
        assert_eq!(g.stack.len(), usize::from(key != "removed"));
        assert_eq!(g.player(A).unwrap().mana_pool.red, 0);
        finish(&mut g);
        assert_eq!(
            g.player(A).unwrap().mana_pool.red,
            if key == "removed" { 0 } else { 3 }
        );
    } else {
        let grave = c.name == "Gutterbones";
        let id = g.create_object_from_definition(
            &c.def,
            A,
            if grave { Zone::Graveyard } else { Zone::Hand },
        );
        fund(
            &mut g,
            if grave {
                "1b"
            } else if key == "spectacle" {
                p[1]
            } else {
                "bbrr"
            },
        );
        let offered = |g: &GameState| {
            ironsmith::compute_legal_actions(g, A)
                .unwrap()
                .iter()
                .any(|a| match a {
                    LegalAction::ActivateAbility { source, .. } => grave && *source == id,
                    LegalAction::CastSpell {
                        spell_id,
                        casting_method,
                        ..
                    } => {
                        *spell_id == id
                            && (key != "spectacle"
                                || matches!(
                                    casting_method,
                                    ironsmith::CastingMethod::Alternative(_)
                                ))
                    }
                    _ => false,
                })
        };
        assert!(!offered(&g));
        deal(&mut g, src);
        assert!(offered(&g));
        if key == "gone" {
            assert!(g.leave_game(B).unwrap());
            assert_eq!(
                g.turn_store.turn_history.total_life_lost_for_players(&[B]),
                3,
                "loss retained after exit"
            );
            assert!(offered(&g));
        }
    }
}
fn noncombat(c: &Case) {
    for is_combat in [false, true] {
        let mut g = game();
        let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let src = creature(&mut g, "Source", 3, 4);
        body(&mut g, B, vec![]);
        let combat = fight(src, AttackTarget::Player(B));
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::CombatDamage);
        g.combat = Some(combat.clone());
        let mut q = TriggerQueue::new();
        if is_combat {
            let events = ironsmith::execute_combat_damage_step(&mut g, &combat, false);
            queue_combat_damage_triggers(&mut g, &events, &mut q);
        } else {
            deal(&mut g, src);
        }
        assert_eq!(g.player(B).unwrap().life, 17);
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert_eq!(q.entries.iter().any(|e| e.source == x), !is_combat);
    }
}
fn assign(c: &Case) {
    for bypass in [true, false] {
        let mut g = game();
        let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let band = c.scenario == "band";
        let y = body(
            &mut g,
            B,
            if band {
                vec![StaticAbility::banding()]
            } else {
                vec![]
            },
        );
        let mut combat = fight(x, AttackTarget::Player(B));
        declare_blockers(&mut g, &mut combat, vec![(y, x)]).unwrap();
        g.combat = Some(combat.clone());
        let n = g.calculated_power(x).unwrap();
        let player = if band { B } else { A };
        assert_eq!(
            combat_damage_assignment_player(&g, &combat, x),
            Some(player)
        );
        // Damage assignment is a separate decision before damage is dealt.
        let prompt =
            ironsmith::game_loop::next_combat_damage_assignment_prompt(&g, &combat, false, None)
                .expect("choose whether to bypass blockers");
        assert_eq!((prompt.source, prompt.player), (x, player));
        let chosen = if bypass {
            Target::Player(B)
        } else {
            Target::Object(y)
        };
        let assignment: Vec<_> = prompt
            .division
            .targets()
            .into_iter()
            .map(|to| (to, if to == chosen { n as u32 } else { 0 }))
            .collect();
        prompt.validate(&g, &assignment).unwrap();
        prompt.record(&mut g, &assignment);
        ironsmith::game_loop::execute_combat_damage_step(&mut g, &combat, false);
        assert_eq!(g.player(B).unwrap().life, if bypass { 20 - n } else { 20 });
        assert_eq!(g.damage_on(y), if bypass { 0 } else { n as u32 });
    }
}
fn trample(c: &Case) {
    let mut g = game();
    let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let y = CardDefinitionBuilder::new(CardId::new(), "Guard")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(0, 1))
        .reach()
        .build();
    let blocker = g.create_object_from_definition(&y, B, Zone::Battlefield);
    let mut combat = fight(x, AttackTarget::Player(B));
    declare_blockers(&mut g, &mut combat, vec![(blocker, x)]).unwrap();
    g.combat = Some(combat.clone());
    let p = g.calculated_power(x).unwrap();
    ironsmith::execute_combat_damage_step(&mut g, &combat, true);
    assert_eq!(g.player(B).unwrap().life, 21 - p);
    ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
    assert!(!g.battlefield.contains(&blocker));
    let combat = g.combat.clone().unwrap();
    ironsmith::execute_combat_damage_step(&mut g, &combat, false);
    assert_eq!(g.player(B).unwrap().life, 21 - 2 * p);
}
fn sneak(c: &Case) {
    let mut g = game();
    let level = c.name == "Ninja Teen";
    let class = g.create_object_from_definition(
        &c.def,
        A,
        if level { Zone::Battlefield } else { Zone::Hand },
    );
    let id = if level {
        let d = CardDefinitionBuilder::new(CardId::new(), "Ninja")
            .card_types(vec![CardType::Creature])
            .mana_cost(ironsmith::ManaCost::new().add_generic(2))
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        g.create_object_from_definition(&d, A, Zone::Graveyard)
    } else {
        class
    };
    let scout = creature(&mut g, "Scout", 1, 1);
    let target = if level {
        AttackTarget::Planeswalker(walker(&mut g, B))
    } else {
        AttackTarget::Player(B)
    };
    let offered = |g: &GameState| {
        ironsmith::compute_legal_actions(g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
    };
    if level {
        let mut low = g.clone();
        declare(&mut low, &[(scout, target.clone())], false);
        low.combat.as_mut().unwrap().block_declaration_complete = true;
        low.turn.step = Some(Step::DeclareBlockers);
        fund(&mut low, "3b");
        assert!(offered(&low).is_none());
        assert!(g.set_class_level(class, 3));
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.class_level(class), 3);
    }
    declare(&mut g, &[(scout, target.clone())], false);
    fund(&mut g, if level { "3b" } else { "1w" });
    assert!(offered(&g).is_none());
    g.combat.as_mut().unwrap().block_declaration_complete = true;
    g.turn.step = Some(Step::DeclareBlockers);
    assert!(ironsmith::combat_state::is_unblocked(
        g.combat.as_ref().unwrap(),
        scout
    ));
    let a = offered(&g).expect("sneak");
    g.turn.step = Some(Step::CombatDamage);
    assert!(offered(&g).is_none());
    g.turn.step = Some(Step::DeclareBlockers);
    act(&mut g, A, a, &mut First).unwrap();
    assert!(
        g.player(A)
            .unwrap()
            .hand
            .iter()
            .any(|&x| g.object(x).unwrap().name == "Scout")
    );
    finish(&mut g);
    let combat = g.combat.as_ref().unwrap();
    assert_eq!(combat.attackers.len(), if level { 1 } else { 3 });
    for a in &combat.attackers {
        if level {
            assert_eq!(a.target, target);
        }
        assert!(g.is_tapped(a.creature));
        assert!(!g.creature_attacked_this_turn(a.creature));
    }
}
pub(super) fn run(c: &Case) {
    let p = c.scenario.split(':').collect::<Vec<_>>();
    match p[0] {
        "battalion" | "illegal" => battalion(c),
        "group" => group(c, p[1]),
        "party_price" => price(c, p[1]),
        "party_count" => party_count(c),
        "full" => full(c, p[1]),
        "trample" => trample(c),
        "assign" | "band" => assign(c),
        "sneak" | "sneak_tokens" => sneak(c),
        "noncombat" => noncombat(c),
        "damage" | "spectacle" | "phase" | "removed" | "gone" | "recover" => damage(c, &p),
        _ => unreachable!(),
    }
}
