//! Two-headed teams. Physical controllers remain distinct even when sharing
//! a life total, an attacking team, and a single active turn.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, CombatState, DecisionMaker, Effect,
    EffectContext, EffectExecutor, LegalAction, ManaCost, PriorityLoopState, PriorityResponse,
    StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, SelectObjectsContext},
    effects::GainLifeEffect,
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
const C: PlayerId = PlayerId(2);
const D: PlayerId = PlayerId(3);
const ALL: [PlayerId; 4] = [A, B, C, D];
fn table() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
    g.enable_two_headed_giant(vec![vec![A, B], vec![C, D]])
        .unwrap();
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    pools(&g, 30, 30);
    assert!(!g.are_opponents(A, B) && g.are_opponents(A, C) && g.are_opponents(A, D));
    g
}
fn pools(g: &GameState, home: i32, away: i32) {
    assert_eq!(
        ALL.map(|p| g.player(p).unwrap().life),
        [home, home, away, away]
    );
}
fn body(st: Subtype) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![st])
        .power_toughness(PowerToughness::fixed(2, 4))
        .haste()
        .build()
}
fn put(g: &mut GameState, p: PlayerId, t: CardType, z: Zone) -> ObjectId {
    let d = if t == CardType::Creature {
        body(Subtype::Knight)
    } else {
        CardDefinitionBuilder::new(CardId::new(), "Resource")
            .card_types(vec![t])
            .build()
    };
    g.create_object_from_definition(&d, p, z)
}
fn place(g: &mut GameState, c: &Case) -> ObjectId {
    let d = if matches!(c.id, 14386 | 14906 | 60286) {
        c.faces.last().unwrap()
    } else {
        &c.def
    };
    let z = if matches!(c.id, 6044 | 14906 | 17124 | 32451 | 60286 | 64375 | 69186) {
        Zone::Stack
    } else {
        Zone::Battlefield
    };
    g.create_object_from_definition(d, A, z)
}
struct Accept(bool);
impl DecisionMaker for Accept {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .take(c.min.max(usize::from(self.0)))
            .collect()
    }
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Accept(yes))
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn entry(g: &GameState, x: ObjectId, act: bool, n: usize) -> StackEntry {
    let o = g.object(x).unwrap();
    if o.zone == Zone::Stack {
        return StackEntry::new(x, A);
    }
    let (i, p) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) if act => Some((i, t.effects)),
            AbilityKind::Triggered(t) if !act => Some((i, t.effects)),
            _ => None,
        })
        .nth(n)
        .expect("printed ability");
    StackEntry::ability(x, A, p)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
}
fn life(c: &Case) {
    use CardType::*;
    use Zone::*;
    for branch in [false, true] {
        let mut g = table();
        let x = place(&mut g, c);
        let mut e = entry(
            &g,
            x,
            matches!(c.id, 10870 | 14388 | 39017 | 60861),
            match c.id {
                10304 | 46713 | 71941 => 1,
                60861 => 2,
                _ => 0,
            },
        );
        let n = if branch { 2 } else { 1 };
        let (home, away) = match c.id {
            6044 => (34, 30),
            10304 => {
                for _ in 0..n {
                    put(&mut g, A, Land, Graveyard);
                }
                put(&mut g, B, Land, Graveyard);
                (30, 30 - 2 * n)
            }
            10870 => {
                put(&mut g, A, Land, Library);
                (30, 26)
            }
            14386 => (30, 24),
            14388 => (28, 28),
            14906 => {
                e = e.with_x(n as u32);
                (30, 30 - 2 * n)
            }
            22501 | 71212 => {
                if branch {
                    g.player_mut(A).unwrap().mana_pool.colorless = 1;
                }
                let gain = if !branch {
                    0
                } else if c.id == 22501 {
                    2
                } else {
                    1
                };
                (30 + gain, 30 - 2 * gain)
            }
            34444 => {
                if branch {
                    put(&mut g, A, Artifact, Battlefield);
                }
                (30, if branch { 26 } else { 30 })
            }
            36539 => (30, 28),
            37137 => {
                let t = put(&mut g, B, if branch { Instant } else { Land }, Graveyard);
                e = e.with_targets(vec![Target::Object(t)]);
                if branch { (32, 26) } else { (30, 30) }
            }
            39017 => {
                for _ in 0..3 {
                    g.create_object_from_definition(
                        &body(if branch {
                            Subtype::Zombie
                        } else {
                            Subtype::Knight
                        }),
                        A,
                        Library,
                    );
                }
                if branch { (32, 26) } else { (30, 30) }
            }
            46713 => {
                for _ in 0..2 {
                    g.push_to_stack(e.clone());
                    resolve(&mut g, false);
                }
                pools(&g, 34, 30);
                (34, 22)
            }
            52007 => {
                for p in ALL {
                    put(&mut g, p, Creature, Library);
                }
                e = e.with_chosen_modes(Some(vec![1]));
                (28, 28)
            }
            60286 => {
                for _ in 0..n {
                    put(&mut g, A, Creature, Battlefield);
                }
                put(&mut g, B, Creature, Battlefield);
                (30 + n, 30 - 2 * n)
            }
            60566 => {
                e = e.with_chosen_modes(Some(vec![1]));
                (32, 26)
            }
            60861 => {
                g.write_life_total(B, 3);
                g.write_life_total(D, if branch { 4 } else { 2 });
                (3, if branch { 4 } else { 2 })
            }
            66785 => (30, 26),
            71941 => {
                for _ in 0..n {
                    let z = put(&mut g, A, Creature, Exile);
                    g.add_exiled_with_source_link(x, z);
                }
                (30, 30 - 2 * n)
            }
            9780 => {
                g.write_life_total(B, if branch { 2 } else { 12 });
                e = e.with_chosen_modes(Some(vec![0]));
                (4, 30)
            }
            4661 => {
                g.write_life_total(D, 12);
                e = e.with_targets(vec![
                    Target::Player(A),
                    Target::Player(if branch { D } else { B }),
                ]);
                if branch { (12, 30) } else { (30, 12) }
            }
            2863 => {
                g.write_life_total(if branch { D } else { B }, 17);
                (30, 30)
            }
            _ => unreachable!(),
        };
        g.push_to_stack(e);
        resolve(&mut g, c.id != 10870);
        pools(&g, home, away);
        if c.id == 60861 {
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&id| g.current_has_subtype(id, Subtype::Vampire))
                    .count(),
                home.max(away) as usize
            );
        }
        if c.id == 71941 {
            assert_eq!(g.player(A).unwrap().graveyard.len(), n as usize);
        }
        if c.id == 52007 {
            assert!(ALL.iter().all(|&p| g.player(p).unwrap().hand.len() == 1));
        }
    }
}
fn threshold(c: &Case) {
    use CardType::*;
    use Zone::*;
    for high in [false, true] {
        let mut g = table();
        for face in &c.faces {
            g.register_linked_face_definition(face);
        }
        let boundary = match c.id {
            1357 => 45,
            4679 => 40,
            10642 => 39,
            48157 => 30,
            61253 => 37,
            64375 => 10,
            48800 => 5,
            _ => 21,
        };
        let life = boundary - i32::from(!high);
        g.write_life_total(B, life);
        if c.id == 21526 {
            let id = g.create_object_from_definition(&c.def, A, Hand);
            let stable = g.object(id).unwrap().stable_id;
            let src = g.new_object_id();
            g.push_to_stack(StackEntry::ability(
                src,
                A,
                vec![Effect::move_to_zone(
                    ironsmith::ChooseSpec::SpecificObject(id),
                    Battlefield,
                    false,
                )],
            ));
            resolve(&mut g, true);
            let x = g.find_object_by_stable_id(stable).unwrap();
            assert_eq!(g.counter_count(x, CounterType::Charge), life as u32);
            continue;
        }
        if c.id == 57999 {
            let x = g.create_object_from_definition(&c.def, A, Hand);
            let o = g.object(x).unwrap();
            let base = o.mana_cost_owned().unwrap();
            let cost = ironsmith::decision::calculate_effective_mana_cost(&g, A, o, &base);
            assert_eq!(
                cost.generic_mana_total(),
                base.generic_mana_total() - (30 - life) as u32
            );
            continue;
        }
        let x = place(&mut g, c);
        let ids = ALL.map(|p| put(&mut g, p, Creature, Battlefield));
        g.refresh_continuous_state().unwrap();
        match c.id {
            1357 => {
                g.push_to_stack(entry(&g, x, true, 2));
                resolve(&mut g, true);
                assert_eq!(g.battlefield.contains(&x), !high);
                for (i, y) in ids.iter().enumerate() {
                    assert_eq!(g.battlefield.contains(y), i < 2 || !high);
                }
            }
            4679 | 61253 => {
                g.remove_summoning_sickness(x);
                super::myriad::fund(&mut g, "1wb");
                let i = g
                    .current_abilities(x)
                    .unwrap()
                    .iter()
                    .enumerate()
                    .filter(|(_, a)| matches!(&a.kind, AbilityKind::Activated(_)))
                    .last()
                    .unwrap()
                    .0;
                let can=ironsmith::compute_legal_actions(&g,A).unwrap().iter().any(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index,..} if *source==x&&*ability_index==i));
                assert_eq!(can, high);
            }
            10642 => {
                g.push_to_stack(entry(&g, x, true, 0));
                resolve(&mut g, true);
                pools(&g, life + 1, 30);
                assert_eq!(
                    g.current_name(x).as_deref() == Some("Chalice of Death"),
                    high
                );
            }
            48157 => {
                assert_eq!(g.current_power(ids[0]), Some(if high { 3 } else { 2 }));
                assert_eq!(g.current_power(ids[1]), Some(2));
            }
            48800 => {
                let p = if high { A } else { B };
                GainLifeEffect::you(2)
                    .execute(&mut g, &mut EffectContext::new_default(x, p))
                    .unwrap();
                pools(&g, life + if high { 4 } else { 2 }, 30);
            }
            64375 => {
                g.write_life_total(C, 11);
                put(&mut g, A, Creature, Library);
                g.push_to_stack(entry(&g, x, false, 0));
                resolve(&mut g, true);
                pools(&g, life + 2, 11);
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(high));
            }
            _ => unreachable!(),
        }
    }
}
fn seats(c: &Case) {
    for branch in [false, true] {
        let mut g = table();
        let x = place(&mut g, c);
        let ids = ALL.map(|p| put(&mut g, p, CardType::Creature, Zone::Battlefield));
        match c.id {
            1468 => {
                g.push_to_stack(entry(&g, x, false, 0));
                resolve(&mut g, true);
                for (i, id) in ids.iter().enumerate() {
                    assert_eq!(
                        g.counter_count(*id, CounterType::PlusOnePlusOne),
                        u32::from(i >= 2)
                    );
                }
            }
            28388 => {
                let y = put(
                    &mut g,
                    if branch { A } else { B },
                    CardType::Creature,
                    Zone::Battlefield,
                );
                g.move_object_by_effect(y, Zone::Graveyard).unwrap();
                let mut q = TriggerQueue::new();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                q.entries.retain(|e| e.source == x);
                assert_eq!(q.entries.len(), usize::from(branch));
                if branch {
                    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                    resolve(&mut g, true);
                }
                for (i, id) in ids.iter().enumerate() {
                    assert_eq!(g.battlefield.contains(id), !branch || i == 0);
                }
            }
            32451 => {
                let w = CardDefinitionBuilder::new(CardId::new(), "Walker")
                    .card_types(vec![CardType::Planeswalker])
                    .loyalty(5)
                    .build();
                let walker = g.create_object_from_definition(&w, B, Zone::Battlefield);
                let before = g.counter_count(walker, CounterType::Loyalty);
                if before == 0 {
                    g.add_counters(walker, CounterType::Loyalty, 5).unwrap();
                }
                put(&mut g, A, CardType::Instant, Zone::Graveyard);
                if branch {
                    put(&mut g, A, CardType::Sorcery, Zone::Graveyard);
                }
                g.push_to_stack(entry(&g, x, false, 0));
                resolve(&mut g, true);
                let n = if branch { 2 } else { 1 };
                for (i, id) in ids.iter().enumerate() {
                    assert_eq!(g.damage_on(*id), if i == 0 { 0 } else { n });
                }
                assert_eq!(g.counter_count(walker, CounterType::Loyalty), 5 - n);
            }
            _ => {
                if c.id == 48461 {
                    g.mark_creature_attacked_this_turn(x);
                }
                let n = if c.id == 69186 { 2 } else { 1 };
                let mut e = entry(&g, x, c.id == 49598, 0);
                if c.id == 69186 {
                    e = e.with_x(n);
                }
                g.push_to_stack(e);
                let mut dm = Split(branch);
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                pools(&g, 30, 30 - 6 * n as i32 + if branch { 3 } else { 0 });
                for (i, id) in ids.iter().enumerate() {
                    assert_eq!(g.battlefield.contains(id), !(branch && i == 2));
                }
            }
        }
    }
}
struct Split(bool);
impl DecisionMaker for Split {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept && self.0 && c.player == C
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .take(c.min.max(usize::from(self.0 && c.player == C)))
            .collect()
    }
    fn decide_options(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        let key = if self.0 && c.player == C {
            "sacrifice"
        } else {
            "lose"
        };
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.description.to_lowercase().contains(key))
        {
            return vec![o.index];
        }
        First.decide_options(g, c)
    }
}
fn attack(c: &Case) {
    for together in [false, true] {
        let mut g = table();
        let x = place(&mut g, c);
        let ty = if c.id == 17124 {
            Subtype::Dinosaur
        } else {
            Subtype::Pirate
        };
        let y = g.create_object_from_definition(&body(ty), B, Zone::Battlefield);
        let a = match c.id {
            68865 => {
                g.push_to_stack(entry(&g, x, false, 0));
                resolve(&mut g, true);
                *g.battlefield
                    .iter()
                    .find(|&&id| g.current_has_subtype(id, Subtype::Beast))
                    .unwrap()
            }
            9526 | 17124 | 58232 => {
                g.create_object_from_definition(&body(ty), A, Zone::Battlefield)
            }
            _ => x,
        };
        let defenders = [C, D].map(|p| put(&mut g, p, CardType::Creature, Zone::Battlefield));
        g.remove_summoning_sickness(a);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.refresh_continuous_state().unwrap();
        let pow = g.current_power(a).unwrap();
        let mut ds = vec![AttackerDeclaration {
            creature: a,
            target: AttackTarget::Player(C),
        }];
        if together {
            ds.push(AttackerDeclaration {
                creature: y,
                target: AttackTarget::Player(D),
            });
        }
        let mut q = TriggerQueue::new();
        let mut combat = CombatState::default();
        let result = ironsmith::apply_attacker_declarations(&mut g, &mut combat, &mut q, &ds);
        if c.id == 68865 {
            assert_eq!(result.is_ok(), together);
            continue;
        }
        result.unwrap();
        g.combat = Some(combat);
        q.entries.retain(|e| e.source == x);
        if c.id == 17124 {
            g.push_to_stack(entry(&g, x, false, 0));
        } else {
            let n = usize::from(c.id != 39966 || !together);
            assert_eq!(q.entries.len(), n);
            if n == 0 {
                assert_eq!(g.current_power(a), Some(pow));
                continue;
            }
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        }
        resolve(&mut g, true);
        match c.id {
            9526 => pools(&g, 31, 29),
            12522 => pools(&g, 30, if together { 28 } else { 30 }),
            17124 => {
                assert_eq!(g.current_power(y), Some(if together { 4 } else { 2 }));
                assert!(g.object_has_ability(a, &StaticAbility::trample()));
                assert!(!g.object_has_ability(y, &StaticAbility::trample()));
            }
            17168 | 58232 => {
                assert_eq!(g.current_power(a), Some(pow + i32::from(together)));
                assert_eq!(g.current_power(y), Some(2));
            }
            39966 => assert_eq!(g.current_power(a), Some(pow + 1)),
            64559 => {
                assert_eq!(g.damage_on(defenders[0]), 1);
                assert_eq!(g.damage_on(defenders[1]), 0);
            }
            _ => unreachable!(),
        }
    }
}
fn step(c: &Case) {
    let scenarios: &[(bool, &[PlayerId])] = if c.id == 49900 {
        // A shared end step still checks each individual opponent's spell history.
        &[(false, &[]), (true, &[]), (true, &[C]), (true, &[D]), (true, &[C, D])]
    } else {
        &[(false, &[]), (true, &[])]
    };
    for &(flag, casters) in scenarios {
        let mut g = table();
        let x = place(&mut g, c);
        let (active, st, n) = match c.id {
            2266 => {
                g.write_life_total(B, if flag { 45 } else { 44 });
                (A, Step::End, usize::from(flag))
            }
            14387 => {
                g.write_life_total(B, 10);
                g.write_life_total(D, if flag { 10 } else { 11 });
                (A, Step::Upkeep, usize::from(flag))
            }
            17309 => (if flag { A } else { C }, Step::End, 1),
            26423 => {
                if flag {
                    put(&mut g, C, CardType::Creature, Zone::Hand);
                }
                for p in [C, D] {
                    for _ in 0..3 {
                        put(&mut g, p, CardType::Creature, Zone::Library);
                    }
                }
                (C, Step::Upkeep, if flag { 1 } else { 2 })
            }
            40745 => {
                for p in ALL {
                    put(&mut g, p, CardType::Creature, Zone::Library);
                }
                (if flag { C } else { A }, Step::Draw, 2)
            }
            49900 => (
                if flag { C } else { A },
                Step::End,
                if flag { 2 - casters.len() } else { 0 },
            ),
            _ => unreachable!(),
        };
        g.turn.active_player = active;
        g.turn.priority_player = Some(active);
        for &caster in casters {
            let spell = put(&mut g, caster, CardType::Creature, Zone::Stack);
            let snapshot = ironsmith::UnifiedObjectSnapshot::from_object(g.object(spell).unwrap(), &g);
            let cast = ironsmith::TriggerEvent::new_with_provenance(
                ironsmith::events::SpellCastEvent::new_with_snapshot(
                    spell, caster, Zone::Hand, snapshot,
                ),
                Default::default(),
            );
            g.turn_store.turn_history.record_event(&cast, None, None);
        }
        g.turn.phase = if st == Step::End {
            Phase::Ending
        } else {
            Phase::Beginning
        };
        g.turn.step = Some(st);
        g.refresh_continuous_state().unwrap();
        let mut q = TriggerQueue::new();
        ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
        q.entries.retain(|e| e.source == x);
        assert_eq!(q.entries.len(), n);
        if matches!(c.id, 26423 | 40745 | 49900) {
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            for _ in 0..n {
                resolve(&mut g, true);
            }
            match c.id {
                26423 => {
                    assert_eq!(g.player(C).unwrap().hand.len(), if flag { 1 } else { 3 });
                    assert_eq!(g.player(D).unwrap().hand.len(), 3);
                }
                40745 => {
                    pools(&g, if flag { 30 } else { 24 }, if flag { 24 } else { 30 });
                    for p in ALL {
                        assert_eq!(
                            g.player(p).unwrap().hand.len(),
                            usize::from(g.is_active_player(p))
                        );
                    }
                }
                _ => assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&id| g.current_has_subtype(id, Subtype::Lizard))
                        .count(),
                    n
                ),
            }
        }
    }
}
fn cast(c: &Case) {
    for opposing in [false, true] {
        let mut g = table();
        let x = place(&mut g, c);
        g.turn.active_player = if opposing { D } else { B };
        assert_eq!(g.is_active_player(A), !opposing);
        g.refresh_continuous_state().unwrap();
        g.turn.priority_player = Some(A);
        let d = CardDefinitionBuilder::new(CardId::new(), "Probe")
            .card_types(vec![CardType::Instant])
            .mana_cost(ManaCost::from_generic(1))
            .with_spell_effect(vec![Effect::gain_life(1)])
            .build();
        // Resolving a draw trigger must not eliminate the team before
        // the second spell is cast.
        put(&mut g, A, CardType::Land, Zone::Library);
        for index in 0..2 {
            let id = g.create_object_from_definition(&d, A, Zone::Hand);
            if c.id == 16216 {
                let o = g.object(id).unwrap();
                let cost = ironsmith::decision::calculate_effective_mana_cost(
                    &g,
                    A,
                    o,
                    &o.mana_cost_owned().unwrap(),
                );
                assert_eq!(cost.generic_mana_total(), if opposing { 4 } else { 1 });
                continue;
            }
            g.turn.priority_player = Some(A);
            g.player_mut(A).unwrap().mana_pool.colorless = 1;
            let a = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
                .unwrap();
            let mut q = TriggerQueue::new();
            let mut s = PriorityLoopState::new(g.players_in_game());
            let mut out = apply_priority_response_with_dm(
                &mut g,
                &mut q,
                &mut s,
                &PriorityResponse::PriorityAction(a),
                &mut First,
            )
            .unwrap();
            for _ in 0..12 {
                if s.pending_cast.is_none() && s.pending_method_selection.is_none() {
                    break;
                }
                let GameProgress::NeedsDecisionCtx(ctx) = out else {
                    panic!("unfinished cast")
                };
                out = apply_decision_context_with_dm(&mut g, &mut q, &mut s, &ctx, &mut First)
                    .unwrap();
            }
            assert!(s.pending_cast.is_none() && s.pending_method_selection.is_none());
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert_eq!(
                q.entries.iter().filter(|e| e.source == x).count()
                    + g.stack
                        .iter()
                        .filter(|e| e.is_ability && e.object_id == x)
                        .count(),
                usize::from(opposing && index == 0),
                "opposing={opposing} index={index}"
            );
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            let n = g.stack.len();
            assert!((1..=2).contains(&n));
            for _ in 0..n {
                resolve(&mut g, false);
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "life" => life(c),
        "threshold" => threshold(c),
        "seats" => seats(c),
        "attack" => attack(c),
        "step" => step(c),
        "cast" => cast(c),
        _ => unreachable!(),
    }
}
