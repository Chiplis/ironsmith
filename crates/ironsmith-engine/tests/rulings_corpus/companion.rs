//! Distinguish a player's own commander from any commander they control.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, CastingMethod, ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost,
    ManaSymbol as M, PriorityLoopState, PriorityResponse, StackEntry, Step, Subtype, Supertype,
    Target, TotalCost, TriggerQueue, compute_legal_actions,
    decision::{
        GameProgress, SelectFirstDecisionMaker as First,
        calculate_effective_mana_cost_for_casting_method, spell_mana_cost_for_cast,
    },
    decisions::context::{BooleanContext, DecisionContext, SelectObjectsContext},
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm, check_and_apply_sbas_with,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    static_abilities::StaticAbilityId as K,
};

fn body(name: &str, mv: u32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Creature])
        .supertypes(vec![Supertype::Legendary])
        .mana_cost(ManaCost::from_generic(mv))
        .power_toughness(PowerToughness::fixed(4, 4))
        .partner()
        .build()
}
fn commander(g: &mut GameState, p: PlayerId, z: Zone, mv: u32) -> ObjectId {
    let x = g.create_object_from_definition(&body(&format!("Partner {mv}"), mv), p, z);
    g.set_as_commander(x, p);
    x
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn stack(g: &mut GameState, q: &mut TriggerQueue, src: ObjectId) -> usize {
    q.entries.retain(|t| t.source == src);
    let n = q.entries.len();
    put_triggers_on_stack_with_dm(g, q, &mut First).unwrap();
    n
}
fn drain(g: &mut GameState, src: ObjectId) -> usize {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    stack(g, &mut q, src)
}
fn phase(g: &mut GameState, src: ObjectId, end: bool) -> usize {
    g.turn.phase = if end { Phase::Ending } else { Phase::Combat };
    g.turn.step = Some(if end { Step::End } else { Step::BeginCombat });
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    stack(g, &mut q, src)
}
fn deck(c: &Case) {
    let mut g = game();
    if c.scenario == "symbols" {
        for (symbols, ok) in [
            (vec![vec![M::X], vec![M::Red]], true),
            (vec![vec![M::X], vec![M::X], vec![M::Red]], false),
            (vec![vec![M::Green, M::Red], vec![M::Green, M::Red]], false),
            (vec![vec![M::Green, M::Red], vec![M::Red]], true),
        ] {
            let d = CardDefinitionBuilder::new(CardId::new(), "Probe")
                .card_types(vec![CardType::Instant])
                .mana_cost(ManaCost::from_pips(symbols))
                .build();
            assert_eq!(g.validate_companion_definition(&c.def, &[d], 1).is_ok(), ok);
        }
        return;
    }
    let name = c.name.split(',').next().unwrap();
    let id = g.create_object_from_definition(&c.def, A, Zone::OutsideGame);
    // Test the companion condition in isolation, independent of format bans.
    let mut cards = vec![];
    for i in 0..99 {
        let spell = CardDefinitionBuilder::new(CardId::new(), format!("Spell {i}"))
            .card_types(vec![if name == "Umori" {
                CardType::Artifact
            } else {
                CardType::Instant
            }])
            .mana_cost(ManaCost::from_generic(if name == "Gyruda" { 2 } else { 3 }))
            .build();
        cards.push(g.create_object_from_definition(&spell, A, Zone::Library));
    }
    for good in [false, true] {
        let mut t = g.clone();
        let mut d = CardDefinitionBuilder::new(
            CardId::new(),
            if !good && name == "Lutri" {
                "Spell 0"
            } else {
                "Commander"
            },
        )
        .card_types(vec![CardType::Creature])
        .supertypes(vec![Supertype::Legendary])
        .power_toughness(PowerToughness::fixed(2, 2));
        let mv = match name {
            "Gyruda" | "Lurrus of the Dream-Den" => {
                if good {
                    2
                } else {
                    3
                }
            }
            "Obosh" | "Keruga" => {
                if good {
                    3
                } else {
                    2
                }
            }
            _ => 3,
        };
        if good && name == "Kaheera" {
            d = d.subtypes(vec![Subtype::Cat]);
        }
        if good && name == "Zirda" {
            d = d.with_activated(
                TotalCost::mana(ManaCost::from_generic(1)),
                vec![Effect::gain_life(1)],
            );
        }
        if good && name == "Umori" {
            d = d.card_types(vec![CardType::Artifact, CardType::Creature]);
        }
        let leader = t.create_object_from_definition(
            &d.mana_cost(ManaCost::from_generic(mv)).build(),
            A,
            Zone::Command,
        );
        t.set_as_commander(leader, A);
        let mut deck = cards.clone();
        deck.push(leader);
        let ok = good && name != "Yorion";
        assert_eq!(t.designate_companion(A, id, &deck, 100).is_ok(), ok);
        assert_eq!(t.player(A).unwrap().companion, ok.then_some(id));
        assert_eq!(t.object(id).unwrap().zone, Zone::OutsideGame);
        assert_eq!(t.player(A).unwrap().library.len(), 99);
        if name == "Yorion" {
            // The Commander deck cannot be enlarged. As a control, the
            // same 100 cards meet Yorion’s condition with a minimum of 80.
            assert!(t.designate_companion(A, id, &deck, 81).is_err());
            t.designate_companion(A, id, &deck, 80).unwrap();
        }
        if ok {
            let other = t.create_object_from_definition(&c.def, A, Zone::OutsideGame);
            assert!(t.designate_companion(A, other, &deck, 100).is_err());
        }
    }
}
fn loyal(c: &Case) {
    for n in 0..=2 {
        for lose in [false, true] {
            let mut g = game();
            let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            let witness = creature(&mut g, "Witness", 2, 2);
            g.create_object_from_definition(&c.def, A, Zone::Library);
            let mut ids = vec![];
            for i in 0..2 {
                let x = commander(
                    &mut g,
                    A,
                    if i < n {
                        Zone::Battlefield
                    } else {
                        Zone::Command
                    },
                    2 + i,
                );
                if i < n {
                    ids.push(x);
                }
            }
            let count = phase(&mut g, src, false);
            assert_eq!(count, usize::from(n > 0));
            if n > 0 {
                if lose {
                    for x in ids {
                        g.set_current_controller(x, B).unwrap();
                    }
                }
                let before = g.battlefield.len();
                resolve(&mut g);
                let yes = !lose;
                match c.name.as_str() {
                    "Loyal Apprentice" | "Siege-Gang Lieutenant" => assert_eq!(
                        g.battlefield.len() - before,
                        if yes {
                            if c.id >= 58996 { 2 } else { 1 }
                        } else {
                            0
                        }
                    ),
                    "Loyal Drake" => assert_eq!(g.player(A).unwrap().hand.len(), usize::from(yes)),
                    "Loyal Guardian" => assert_eq!(
                        g.counter_count(witness, CounterType::PlusOnePlusOne),
                        u32::from(yes)
                    ),
                    "Loyal Subordinate" => {
                        assert_eq!(g.player(B).unwrap().life, if yes { 17 } else { 20 })
                    }
                    "Loyal Unicorn" => {
                        assert_eq!(g.current_has_static_ability_id(witness, K::Vigilance), yes);
                        g.set_current_controller(src, B).unwrap();
                        assert_eq!(g.current_has_static_ability_id(witness, K::Vigilance), yes);
                    }
                    _ => unreachable!(),
                }
            }
        }
    }
}
fn honor(c: &Case) {
    for active in [A, B] {
        for had in [false, true] {
            for have in [false, true] {
                let mut g = game();
                g.turn.active_player = active;
                let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                let x = commander(
                    &mut g,
                    if active == A { B } else { A },
                    Zone::Battlefield,
                    3,
                );
                let other = if active == A { B } else { A };
                g.set_current_controller(x, if had { active } else { other })
                    .unwrap();
                assert_eq!(phase(&mut g, src, true), 1);
                g.set_current_controller(x, if have { active } else { other })
                    .unwrap();
                resolve(&mut g);
                assert_eq!(g.player(active).unwrap().life, if have { 20 } else { 16 });
            }
        }
    }
}
fn guard(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if c.id == 2107 {
        g.set_as_commander(src, A);
    }
    let mine = commander(&mut g, A, Zone::Battlefield, 2);
    let theirs = commander(&mut g, B, Zone::Battlefield, 3);
    let artifact = g.create_object_from_definition(
        &CardDefinitionBuilder::new(CardId::new(), "Relic")
            .card_types(vec![CardType::Artifact])
            .build(),
        B,
        Zone::Battlefield,
    );
    g.set_as_commander(artifact, B);
    g.set_current_controller(artifact, A).unwrap();
    let k = if c.name == "Guardian Augmenter" {
        K::Hexproof
    } else {
        K::Indestructible
    };
    for swap in [false, true] {
        if swap {
            g.set_current_controller(mine, B).unwrap();
            g.set_current_controller(theirs, A).unwrap();
        }
        g.refresh_continuous_state().unwrap();
        for (x, yes) in [(mine, !swap), (theirs, swap)] {
            assert_eq!(g.current_has_static_ability_id(x, k), yes);
            assert_eq!(
                g.current_power(x),
                Some(if yes && !c.name.starts_with("Anara") {
                    6
                } else {
                    4
                })
            );
        }
        assert_eq!(
            g.current_has_static_ability_id(artifact, k),
            c.name != "Bastion Protector"
        );
    }
    if c.id == 2107 {
        assert!(g.current_has_static_ability_id(src, k));
    }
    if c.id == 29162 {
        let before = g.battlefield.clone();
        g.push_to_stack(StackEntry::ability(
            src,
            A,
            vec![Effect::create_token_copy(ChooseSpec::SpecificObject(
                theirs,
            ))],
        ));
        resolve(&mut g);
        let copy = *g.battlefield.iter().find(|x| !before.contains(x)).unwrap();
        assert!(!g.is_commander(copy));
        assert_eq!(g.current_power(copy), Some(4));
        assert!(!g.current_has_static_ability_id(copy, k));
    }
}
fn action(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    // The commander menu is deliberately separate from regular priority choices.
    let actions = if g.object(id).unwrap().zone == Zone::Command {
        ironsmith::decision::compute_commander_actions(g, A).unwrap()
    } else {
        compute_legal_actions(g, A).unwrap()
    };
    actions
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}
fn announce(c: &Case, cost: Option<&str>) {
    for n in 0..=2 {
        let mut g = game();
        let x = g.create_object_from_definition(&c.def, A, Zone::Hand);
        creature(&mut g, "Friend", 3, 4);
        g.create_object_from_definition(&body("Enemy", 2), B, Zone::Battlefield);
        g.create_object_from_definition(&body("Fallen", 2), A, Zone::Graveyard);
        g.create_object_from_definition(
            &CardDefinitionBuilder::new(CardId::new(), "Land")
                .card_types(vec![CardType::Land])
                .build(),
            A,
            Zone::Battlefield,
        );
        let mut ids = vec![];
        for i in 0..2 {
            let id = commander(&mut g, B, Zone::Battlefield, 3 + i);
            if i < n {
                g.set_current_controller(id, A).unwrap();
                ids.push(id);
            }
        }
        if let Some(cost) = cost {
            fund(&mut g, cost);
            let mut state = PriorityLoopState::new(g.players_in_game());
            let mut q = TriggerQueue::new();
            let cast = action(&g, x).unwrap();
            let mut step = apply_priority_response_with_dm(
                &mut g,
                &mut q,
                &mut state,
                &PriorityResponse::PriorityAction(cast),
                &mut First,
            )
            .unwrap();
            let modes = if n == 0 { vec![0] } else { vec![0, 1] };
            let mut seen = false;
            for _ in 0..20 {
                if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
                    break;
                }
                let GameProgress::NeedsDecisionCtx(ctx) = step else {
                    panic!("paused during announcement")
                };
                step = if let DecisionContext::Modes(m) = &ctx {
                    assert_eq!(m.spec.max_modes, modes.len());
                    assert_eq!(m.spec.min_modes, 1);
                    seen = true;
                    apply_priority_response_with_dm(
                        &mut g,
                        &mut q,
                        &mut state,
                        &PriorityResponse::Modes(modes.clone()),
                        &mut First,
                    )
                } else {
                    apply_decision_context_with_dm(&mut g, &mut q, &mut state, &ctx, &mut First)
                }
                .unwrap();
            }
            assert!(seen && state.pending_cast.is_none());
            for id in ids {
                g.set_current_controller(id, B).unwrap();
            }
            assert_eq!(g.stack[0].chosen_modes.as_deref(), Some(modes.as_slice()));
        } else {
            if matches!(c.id, 16286 | 16287 | 23538 | 23539) {
                let d = CardDefinitionBuilder::new(CardId::new(), "Response target")
                    .card_types(vec![CardType::Instant])
                    .with_spell_effect(vec![Effect::gain_life(1)])
                    .build();
                let spell = g.create_object_from_definition(&d, B, Zone::Stack);
                g.push_to_stack(StackEntry::new(spell, B));
            }
            let cast = action(&g, x);
            assert_eq!(cast.is_some(), n > 0);
            if let Some(cast) = cast {
                act(&mut g, A, cast, &mut First).unwrap();
                for id in ids {
                    g.set_current_controller(id, B).unwrap();
                }
                let top = g.stack.last().unwrap();
                assert_eq!(
                    g.object(top.object_id).unwrap().name.as_str(),
                    c.def.card.name.as_str()
                );
                assert_eq!(
                    g.object(top.object_id).unwrap().mana_spent_to_cast.total(),
                    0
                );
            }
        }
    }
}
fn cast(c: &Case, cost: &str) {
    for z in [Zone::Hand, Zone::Command] {
        let mut g = game();
        let x = g.create_object_from_definition(&c.def, A, z);
        g.set_as_commander(x, A);
        let key = g.object(x).unwrap().stable_id;
        fund(&mut g, cost);
        let a = action(&g, x).expect("cast commander");
        act(&mut g, A, a, &mut First).unwrap();
        resolve(&mut g);
        let src = g.find_object_by_stable_id(key).unwrap();
        let hand = z == Zone::Hand;
        match c.id {
            32716 | 48651 => assert_eq!(
                drain(&mut g, src),
                usize::from(if c.id == 48651 { !hand } else { hand })
            ),
            35161 => assert_eq!(g.counter_count(src, CounterType::Loyalty), u32::from(!hand)),
            35333 => {
                assert_eq!(drain(&mut g, src), 1);
                resolve(&mut g);
                assert_eq!(g.battlefield.len(), 1 + usize::from(!hand));
            }
            _ => assert_eq!(g.counter_count(src, CounterType::Divinity), u32::from(hand)),
        }
    }
}
struct Pick(Option<ObjectId>, bool);
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, b: &BooleanContext) -> bool {
        self.1 && !b.description.contains("command zone instead")
    }
    fn decide_objects(&mut self, g: &GameState, ctx: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(x) = self.0
            && ctx.candidates.iter().any(|t| t.id == x && t.legal)
        {
            vec![x]
        } else {
            First.decide_objects(g, ctx)
        }
    }
}
fn tax(g: &GameState, p: PlayerId, x: ObjectId) -> u32 {
    let o = g.object(x).unwrap();
    let method = CastingMethod::Normal;
    let base = spell_mana_cost_for_cast(g, p, o, &method, o.zone).unwrap();
    calculate_effective_mana_cost_for_casting_method(g, p, o, &base, &method).mana_value()
}
fn retrieve(c: &Case) {
    let altar = c.name == "Netherborn Altar";
    let sanctum = c.name == "Sanctum of Eternity";
    for n in 0..=2 {
        if n == 0 && sanctum {
            continue;
        }
        let mut g = game();
        let mut ids = vec![];
        for i in 0..n {
            let id = commander(
                &mut g,
                A,
                if sanctum {
                    Zone::Battlefield
                } else {
                    Zone::Command
                },
                3 + i,
            );
            g.record_commander_cast_from_command_zone_by(id, A);
            ids.push(id);
        }
        let choice = ids.last().copied();
        let stable = choice.map(|x| g.object(x).unwrap().stable_id);
        let entry = if c.name == "Road of Return" {
            let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let mut e = StackEntry::new(x, A);
            e.chosen_modes = Some(vec![1]);
            e
        } else {
            let x = g.create_object_from_definition(
                &c.def,
                A,
                if c.name == "Command Beacon" {
                    Zone::Graveyard
                } else {
                    Zone::Battlefield
                },
            );
            if altar {
                g.add_counters(x, CounterType::Soul, 1);
            }
            let program = c
                .def
                .abilities
                .iter()
                .find_map(|a| match &a.kind {
                    AbilityKind::Activated(t) if !t.is_mana_ability() => Some(t.effects.clone()),
                    _ => None,
                })
                .unwrap();
            let mut entry = StackEntry::ability(x, A, program);
            if sanctum {
                entry.targets = vec![Target::Object(choice.unwrap())];
            }
            entry
        };
        g.push_to_stack(entry);
        resolve_stack_entry_with(&mut g, &mut Pick(choice, false))
            .unwrap()
            .expect_complete();
        assert_eq!(g.player(A).unwrap().life, if altar { 17 } else { 20 });
        assert_eq!(g.player(A).unwrap().hand.len(), usize::from(n > 0));
        if let Some(key) = stable {
            let x = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.object(x).unwrap().zone, Zone::Hand);
            if n == 2 {
                assert_eq!(
                    g.object(ids[0]).unwrap().zone,
                    if sanctum {
                        Zone::Battlefield
                    } else {
                        Zone::Command
                    }
                );
            }
            assert_eq!(tax(&g, A, x), 2 + n);
            g.player_mut(A).unwrap().mana_pool.colorless = 2 + u64::from(n);
            g.turn.priority_player = Some(A);
            let a = action(&g, x).unwrap();
            act(&mut g, A, a, &mut First).unwrap();
            resolve(&mut g);
            let field = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.object(field).unwrap().zone, Zone::Battlefield);
            let back = g.move_object_by_effect(field, Zone::Command).unwrap();
            assert_eq!(tax(&g, A, back), 4 + n);
        }
    }
}
fn god(c: &Case) {
    for z in [Zone::Graveyard, Zone::Exile] {
        for save in [false, true] {
            let mut g = game();
            let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            g.set_as_commander(x, A);
            let key = g.object(x).unwrap().stable_id;
            for _ in 0..4 {
                g.create_object_from_definition(&c.def, A, Zone::Library);
            }
            g.move_object_by_effect(x, z).unwrap();
            let mut q = TriggerQueue::new();
            check_and_apply_sbas_with(&mut g, &mut q, &mut Pick(None, save)).unwrap();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert_eq!(stack(&mut g, &mut q, x), 1);
            // After declining the SBA, choose library placement and decline the
            // optional replacement that would redirect a library move to command.
            resolve_stack_entry_with(&mut g, &mut Pick(None, true))
                .unwrap()
                .expect_complete();
            let id = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(
                g.object(id).unwrap().zone,
                if save { Zone::Command } else { Zone::Library }
            );
        }
    }
}
fn vacuum(c: &Case) {
    for n in 0..=2 {
        let mut g = game();
        g.create_object_from_definition(&c.def, A, Zone::Library);
        let plain = g.create_object_from_definition(&body("Ordinary", 1), B, Zone::Battlefield);
        let mut keys = vec![];
        for i in 0..n {
            let d = CardDefinitionBuilder::new(CardId::new(), format!("Hexproof {i}"))
                .hexproof()
                .card_types(vec![CardType::Creature])
                .mana_cost(ManaCost::from_generic(3))
                .power_toughness(PowerToughness::fixed(2, 2))
                .build();
            let x = g.create_object_from_definition(&d, B, Zone::Battlefield);
            g.set_as_commander(x, B);
            g.record_commander_cast_from_command_zone_by(x, B);
            keys.push(g.object(x).unwrap().stable_id);
        }
        let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            &g,
            c.def.spell_effect.as_ref().unwrap(),
            A,
            Some(spell),
            None,
        );
        assert_eq!(req.len(), 1);
        assert!(req[0].legal_targets.contains(&Target::Player(B)));
        g.push_to_stack(StackEntry::new(spell, A).with_targets(vec![Target::Player(B)]));
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
        assert!(g.battlefield.contains(&plain));
        for key in keys {
            let id = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.object(id).unwrap().zone, Zone::Command);
            assert_eq!(tax(&g, B, id), 5);
        }
    }
}
fn study(c: &Case) {
    for n in [2, 4] {
        let mut g = game();
        let a = commander(&mut g, A, Zone::Battlefield, n);
        g.set_current_controller(a, B).unwrap();
        if c.id == 62776 {
            commander(&mut g, A, Zone::Command, 3);
        }
        commander(&mut g, B, Zone::Battlefield, 7);
        let x = creature(&mut g, "Witness", 7, 7);
        for _ in 0..6 {
            g.create_object_from_definition(&c.def, A, Zone::Library);
        }
        let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(spell, A));
        resolve_stack_entry_with(&mut g, &mut Pick(Some(a), false))
            .unwrap()
            .expect_complete();
        if c.id == 12006 {
            assert_eq!(g.current_power(x), Some(7 - n as i32));
            assert_eq!(g.current_toughness(x), Some(7 - n as i32));
        } else {
            assert_eq!(g.player(A).unwrap().life, 20 - n as i32);
            assert_eq!(g.player(A).unwrap().hand.len(), n as usize);
        }
    }
}
fn myth(c: &Case) {
    use ironsmith::grant_registry::{GrantSource, PlayFromConstraints};
    // Separate observer and zone, so the cross-player case cannot make the
    // command-zone tax and own-hand rulings appear to fail as well.
    let (z, caster) = match c.id {
        44257 => (Zone::Command, A),
        44258 => (Zone::Hand, A),
        44259 => (Zone::Exile, B),
        _ => unreachable!(),
    };
    let mut g = game();
    g.turn.active_player = caster;
    g.turn.priority_player = Some(caster);
    g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let x = commander(&mut g, A, z, 5);
    let other = commander(&mut g, B, z, 5);
    if z == Zone::Exile {
        let src = creature(&mut g, "Permission", 1, 1);
        for id in [x, other] {
            g.effect_store.grant_registry.grant_play_from_to_card(
                id,
                z,
                caster,
                PlayFromConstraints::default(),
                GrantSource::Effect {
                    source_id: src,
                    expires_end_of_turn: 2,
                },
            );
        }
        g.player_mut(caster).unwrap().mana_pool.add(M::Colorless, 5);
        let legal = compute_legal_actions(&g, caster).unwrap();
        for id in [x, other] {
            assert!(
                legal
                    .iter()
                    .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id)),
                "exile permission"
            );
        }
    }
    for n in 0..=2 {
        let full = if z == Zone::Command { 5 + 2 * n } else { 5 };
        assert_eq!(tax(&g, B, other), full, "opponent's own commander");
        assert_eq!(
            tax(&g, caster, x),
            full - n,
            "owner's commander, from {z:?}, casts {n}"
        );
        g.record_commander_cast_from_command_zone_by(x, A);
        g.record_commander_cast_from_command_zone_by(other, B);
    }
}
fn count(c: &Case) {
    let mut g = game();
    let x = commander(&mut g, A, Zone::Command, 2);
    let y = commander(&mut g, A, Zone::Command, 3);
    let w = creature(&mut g, "Witness", 1, 2);
    let insignia = c.name == "Commander's Insignia";
    let src = g.create_object_from_definition(
        &c.def,
        A,
        if insignia {
            Zone::Battlefield
        } else {
            Zone::Hand
        },
    );
    for (n, id) in [x, y].into_iter().enumerate() {
        g.turn.priority_player = Some(A);
        g.player_mut(A).unwrap().mana_pool.colorless = 2 + n as u64;
        let a = action(&g, id).unwrap();
        act(&mut g, A, a, &mut First).unwrap();
        assert_eq!(g.commanders_cast_from_command_zone_by(A), 1 + n as u32);
        if insignia {
            assert_eq!(g.current_power(w), Some(2 + n as i32));
        }
        let spell = g.stack.last().unwrap().object_id;
        g.push_to_stack(StackEntry::ability(
            w,
            A,
            vec![Effect::counter(ChooseSpec::SpecificObject(spell))],
        ));
        resolve(&mut g);
        assert!(g.stack.is_empty());
        if insignia {
            assert_eq!(g.current_power(w), Some(2 + n as i32));
        }
    }
    if !insignia {
        let src = g.move_object_by_effect(src, Zone::Battlefield).unwrap();
        assert_eq!(drain(&mut g, src), 1);
        let before = g.battlefield.clone();
        resolve(&mut g);
        let new: Vec<_> = g
            .battlefield
            .iter()
            .copied()
            .filter(|id| !before.contains(id))
            .collect();
        assert_eq!(new.len(), 2);
        for x in new {
            let sub = g.current_subtypes(x).unwrap();
            assert!(sub.contains(&Subtype::Dryad) && sub.contains(&Subtype::Forest));
            assert_eq!(g.current_power(x), Some(1));
        }
    }
}
pub(super) fn run(c: &Case) {
    let mut parts = c.scenario.split(':');
    match parts.next().unwrap() {
        "symbols" | "deck" => deck(c),
        "guard" => guard(c),
        "honor" => honor(c),
        "loyal" => loyal(c),
        "will" => announce(c, Some(parts.next().unwrap())),
        "free" => announce(c, None),
        "cast" => cast(c, parts.next().unwrap()),
        "return" => retrieve(c),
        "god" => god(c),
        "vacuum" => vacuum(c),
        "study" => study(c),
        "myth" => myth(c),
        "count" => count(c),
        _ => unreachable!(),
    }
}
