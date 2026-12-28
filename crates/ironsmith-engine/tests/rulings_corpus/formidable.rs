//! Compare current characteristics at each rules checkpoint.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, CombatState, DecisionMaker, LegalAction,
    ManaCost, ManaSymbol, StackEntry, StaticAbility, Step, Target, TriggerQueue, Until,
    apply_attacker_declarations, check_triggers,
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decision::SelectFirstDecisionMaker,
    decisions::context::BooleanContext,
    events::SpellCastEvent,
    game_loop::{check_and_apply_sbas, put_triggers_on_stack_with_dm, resolve_stack_entry_with},
    object::AttachmentTarget,
    triggers::TriggerEvent,
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn set(g: &mut GameState, id: ObjectId, p: i32, t: i32) {
    change(
        g,
        id,
        Modification::SetPowerToughness {
            power: p.into(),
            toughness: t.into(),
            sublayer: PtSublayer::Setting,
        },
    );
}
fn pump(g: &mut GameState, id: ObjectId, power: i32, toughness: i32) {
    change(
        g,
        id,
        Modification::ModifyPowerToughness { power, toughness },
    );
}
fn pt(g: &GameState, id: ObjectId) -> (i32, i32) {
    (
        g.calculated_power(id).unwrap(),
        g.calculated_toughness(id).unwrap(),
    )
}
struct Yes;
impl DecisionMaker for Yes {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        true
    }
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Yes)
        .unwrap()
        .expect_complete();
    g.turn.priority_player = Some(A);
    g.refresh_continuous_state().unwrap();
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let list: Vec<_> = ids
        .iter()
        .map(|&creature| {
            g.remove_summoning_sickness(creature);
            AttackerDeclaration {
                creature,
                target: AttackTarget::Player(B),
            }
        })
        .collect();
    apply_attacker_declarations(g, &mut combat, &mut q, &list).unwrap();
    g.combat = Some(combat);
    q
}
fn step(g: &mut GameState, end: bool) -> TriggerQueue {
    g.turn.phase = if end { Phase::Ending } else { Phase::Combat };
    g.turn.step = Some(if end { Step::End } else { Step::BeginCombat });
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue, id: ObjectId, want: bool) {
    q.entries.retain(|e| e.source == id);
    assert_eq!(q.entries.len(), usize::from(want));
    let n = g.stack.len();
    put_triggers_on_stack_with_dm(g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
    assert_eq!(g.stack.len(), n + usize::from(want));
}
fn program(g: &GameState, id: ObjectId, active: bool, last: bool) -> StackEntry {
    let mut it = g
        .current_abilities(id)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| {
            let prog = match a.kind {
                AbilityKind::Activated(a) if active => a.effects,
                AbilityKind::Triggered(a) if !active => a.effects,
                _ => return None,
            };
            let o = g.object(id).unwrap();
            Some(
                StackEntry::ability(id, A, prog)
                    .with_source_info(o.stable_id, o.name.to_string())
                    .with_ability_index(i),
            )
        });
    if last { it.last() } else { it.next() }.unwrap()
}
fn subject(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, Zone::Battlefield)
}
fn cast(g: &mut GameState, id: ObjectId, n: u32, multi: bool, want: bool) {
    use ManaSymbol::*;
    let cost = if multi {
        vec![Red, Blue, Green, White, Black]
    } else {
        vec![Generic(6)]
    };
    let d = CardDefinitionBuilder::new(CardId::new(), "Probe")
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::from_symbols(cost.clone()))
        .build();
    let spell = g.create_object_from_definition(&d, A, Zone::Stack);
    let o = g.object_mut(spell).unwrap();
    if multi {
        for x in cost {
            o.mana_spent_to_cast.add(x, 1);
        }
    } else {
        o.mana_spent_to_cast.add(Colorless, n);
    }
    o.caster_mana_spent_to_cast = Some(n);
    g.push_to_stack(StackEntry::new(spell, A));
    let e = TriggerEvent::new(
        SpellCastEvent::from_completed_cast(spell, A, Zone::Hand, g),
        Default::default(),
    );
    let mut q = TriggerQueue::new();
    q.entries.extend(check_triggers(g, &e));
    stack(g, q, id, want);
}
fn increment(c: &Case, mode: &str) {
    let mut base = game();
    let id = subject(&mut base, c);
    set(&mut base, id, 1, 3);
    let mut low = base.clone();
    cast(&mut low, id, 1, false, false);
    let mut ok = base.clone();
    cast(&mut ok, id, 2, false, true);
    resolve(&mut ok);
    assert_eq!(ok.counter_count(id, PLUS), 1);
    let mut g = base.clone();
    cast(&mut g, id, 2, false, true);
    match mode {
        "type" => {
            change(
                &mut base,
                id,
                Modification::SetCardTypes(vec![CardType::Artifact]),
            );
            assert!(!base.current_is_creature(id));
            cast(&mut base, id, 2, false, false);
            change(
                &mut g,
                id,
                Modification::SetCardTypes(vec![CardType::Artifact]),
            );
            assert!(!g.current_is_creature(id));
        }
        "check" | "recheck" => pump(&mut g, id, 1, 0),
        "swap" => pump(&mut g, id, 2, -2),
        _ => unreachable!(),
    }
    resolve(&mut g);
    assert_eq!(g.counter_count(id, PLUS), u32::from(mode == "swap"));
}
fn mimic(c: &Case, p: i32, t: i32) {
    let mut g = game();
    let id = subject(&mut g, c);
    cast(&mut g, id, 3, false, false);
    change(&mut g, id, Modification::AddAbility(StaticAbility::haste()));
    pump(&mut g, id, 1, 2);
    g.add_counters(id, PLUS, 1).unwrap();
    change(&mut g, id, Modification::SwitchPowerToughness);
    for k in 0..2 {
        set(&mut g, id, 8 + k, 10 + k);
        assert_eq!(pt(&g, id), (13 + k, 10 + k));
        cast(&mut g, id, 5, true, true);
        resolve(&mut g);
        assert_eq!(pt(&g, id), (t + 3, p + 2));
        assert!(g.object_has_ability(id, &StaticAbility::haste()));
    }
    set(&mut g, id, 3, 1);
    assert_eq!(pt(&g, id), (4, 5));
}
fn offered(g: &GameState, id: ObjectId) -> bool {
    let i = g
        .current_abilities(id)
        .unwrap()
        .iter()
        .rposition(|a| matches!(a.kind, AbilityKind::Activated(_)))
        .unwrap();
    ironsmith::compute_legal_actions(g,A).unwrap().iter().any(|a|matches!(a,
        LegalAction::ActivateAbility{source,ability_index}|LegalAction::ActivateManaAbility{source,ability_index}
        if *source==id&&*ability_index==i))
}
fn coven(c: &Case, mode: &str) {
    let name = c.name.as_str();
    for different in [false, true] {
        let mut g = game();
        let spell = matches!(name, "Might of the Old Ways" | "Ritual of Hope");
        let id = if spell {
            g.create_object_from_definition(&c.def, A, Zone::Stack)
        } else {
            subject(&mut g, c)
        };
        if mode == "resolve" {
            let might = name == "Might of the Old Ways";
            let leinore = name == "Leinore, Autumn Sovereign";
            let first = if leinore {
                id
            } else {
                creature(&mut g, "First", if might && different { 2 } else { 1 }, 5)
            };
            creature(
                &mut g,
                "Second",
                if might && !different {
                    3
                } else if leinore && !different {
                    1
                } else {
                    2
                },
                4,
            );
            creature(
                &mut g,
                "Third",
                if name == "Ritual of Hope" && !different {
                    2
                } else {
                    5
                },
                4,
            );
            g.create_object_from_definition(&c.def, A, Zone::Library);
            let e = if leinore {
                program(&g, id, false, false)
            } else {
                StackEntry::new(id, A)
            };
            if might || leinore {
                g.push_to_stack(e.with_targets(vec![Target::Object(first)]));
                resolve(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(different));
            } else {
                g.push_to_stack(e);
                resolve(&mut g);
                assert_eq!(pt(&g, first), (if different { 3 } else { 2 }, 6));
            }
        } else {
            let first = if name == "Candletrap" {
                let host = creature(&mut g, "Enchanted", 1, 3);
                assert!(g.attach_object_to_target(id, AttachmentTarget::Object(host)));
                host
            } else {
                id
            };
            set(&mut g, first, 1, 4);
            creature(&mut g, "Second", 2, 1);
            let third = creature(&mut g, "Third", 2, 3);
            if different {
                g.add_counters(third, PLUS, 1).unwrap();
            }
            if mode == "activate" {
                let (color, num) = match name {
                    "Dawnhart Mentor" => (ManaSymbol::Green, 6),
                    "Sungold Sentinel" => (ManaSymbol::White, 2),
                    _ => (ManaSymbol::White, 3),
                };
                g.player_mut(A).unwrap().mana_pool.add(color, num);
                assert_eq!(offered(&g, id), different);
            } else {
                let q = if name == "Redemption Choir" {
                    let d = CardDefinitionBuilder::new(CardId::new(), "Relic")
                        .card_types(vec![CardType::Artifact])
                        .build();
                    g.create_object_from_definition(&d, A, Zone::Graveyard);
                    attack(&mut g, &[id])
                } else if name.starts_with("Sigarda,") {
                    attack(&mut g, &[id])
                } else {
                    step(&mut g, name == "Contortionist Troupe")
                };
                stack(&mut g, q, id, different);
            }
        }
    }
}
fn formidable(c: &Case, mode: &str) {
    let name = c.name.as_str();
    for active in [false, true] {
        let mut g = game();
        let id = subject(&mut g, c);
        g.remove_summoning_sickness(id);
        let power = pt(&g, id).0;
        let other = creature(&mut g, "Support", 9 - power, 4);
        creature(&mut g, "Ballast", if active { -1 } else { -2 }, 6);
        if mode == "trigger" {
            let q = if name == "Surrak, the Hunt Caller" {
                step(&mut g, false)
            } else {
                attack(&mut g, &[id])
            };
            stack(&mut g, q, id, active);
            if active {
                let (target, ability) = match name {
                    "Sabertooth Outrider" => (id, StaticAbility::first_strike()),
                    "Stampeding Elk Herd" => (id, StaticAbility::trample()),
                    _ => {
                        let Target::Object(target) = g.stack.last().unwrap().targets[0] else {
                            panic!()
                        };
                        (target, StaticAbility::haste())
                    }
                };
                assert!(!g.object_has_ability(target, &ability));
                let mut good = g.clone();
                resolve(&mut good);
                assert!(good.object_has_ability(target, &ability));
                pump(&mut g, other, -1, 0);
                resolve(&mut g);
                assert!(!g.object_has_ability(target, &ability));
            }
        } else {
            let (red, cost) = match name {
                "Atarka Beastbreaker" => (false, 5),
                "Atarka Pummeler" => (true, 5),
                "Circle of Elders" => (false, 0),
                "Crater Elemental" => (true, 3),
                "Dragon Whisperer" => (true, 6),
                "Dragon-Scarred Bear" => (false, 2),
                "Glade Watcher" => (false, 1),
                "Lurking Arynx" => (false, 3),
                "Shaman of Forgotten Ways" => (false, 11),
                _ => unreachable!(),
            };
            g.player_mut(A).unwrap().mana_pool.add(
                if red {
                    ManaSymbol::Red
                } else {
                    ManaSymbol::Green
                },
                cost,
            );
            assert_eq!(offered(&g, id), active);
            if active && !matches!(name, "Circle of Elders" | "Lurking Arynx") {
                g.push_to_stack(program(&g, id, true, true));
                pump(&mut g, other, -1, 0);
                resolve(&mut g);
                match name {
                    "Atarka Beastbreaker" => assert_eq!(pt(&g, id), (6, 6)),
                    "Atarka Pummeler" => {
                        assert!(g.object_has_ability(other, &StaticAbility::menace()))
                    }
                    "Crater Elemental" => assert_eq!(pt(&g, id).0, 8),
                    "Dragon Whisperer" => assert_eq!(g.battlefield.len(), 4),
                    "Dragon-Scarred Bear" => {
                        // Regeneration installs a one-shot replacement.
                        g.mark_damage(id, 5);
                        let mut q = TriggerQueue::new();
                        check_and_apply_sbas(&mut g, &mut q).unwrap();
                        assert!(g.battlefield.contains(&id));
                        assert!(g.is_tapped(id));
                        assert_eq!(g.damage_on(id), 0);
                    }
                    "Glade Watcher" => assert!(ironsmith::can_attack(g.object(id).unwrap(), &g)),
                    "Shaman of Forgotten Ways" => assert_eq!(g.player(A).unwrap().life, 3),
                    _ => unreachable!(),
                }
            }
        }
    }
}
fn switches(c: &Case) {
    let mut g = game();
    let name = c.name.as_str();
    let spell = matches!(
        name,
        "Invert // Invent" | "Twisted Reflection" | "Reverse the Polarity"
    );
    let src = if spell {
        g.create_object_from_definition(&c.def, A, Zone::Stack)
    } else {
        subject(&mut g, c)
    };
    let own = matches!(
        name,
        "Calcite Snapper" | "Fluxcharger" | "Valakut Fireboar" | "Wandering Fumarole"
    );
    let land = name == "Wandering Fumarole";
    if land {
        use ironsmith::ability::ActivatedAbilityRuntimeExt;
        let e = g
            .current_abilities(src)
            .unwrap()
            .into_iter()
            .find_map(|a| match a.kind {
                AbilityKind::Activated(a) if !a.is_runtime_mana_ability(&g, src, A) => {
                    Some(a.effects)
                }
                _ => None,
            })
            .unwrap();
        g.push_to_stack(StackEntry::ability(src, A, e));
        resolve(&mut g);
    }
    let id = if own {
        src
    } else {
        creature(&mut g, "Subject", 1, 4)
    };
    assert_eq!(pt(&g, id).0, 1);
    let t = pt(&g, id).1;
    let mut e = if spell {
        StackEntry::new(src, A)
    } else {
        program(&g, src, land, land)
    };
    if matches!(name, "Twisted Reflection" | "Reverse the Polarity") {
        e.chosen_modes = Some(vec![1]);
    }
    if !own && name != "Reverse the Polarity" {
        e = e.with_targets(vec![Target::Object(id)]);
    }
    if name == "Valakut Fireboar" {
        let q = attack(&mut g, &[src]);
        stack(&mut g, q, src, true);
    } else {
        g.push_to_stack(e);
    }
    let mut lethal = g.clone();
    lethal.mark_damage(id, 1);
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(&mut lethal, &mut q).unwrap();
    assert!(lethal.battlefield.contains(&id));
    resolve(&mut lethal);
    check_and_apply_sbas(&mut lethal, &mut q).unwrap();
    assert!(!lethal.battlefield.contains(&id));
    resolve(&mut g);
    assert_eq!(pt(&g, id), (t, 1));
    pump(&mut g, id, 2, 0);
    assert_eq!(pt(&g, id), (t, 3));
    change(&mut g, id, Modification::SwitchPowerToughness);
    assert_eq!(pt(&g, id), (3, t));
}
fn freeze(c: &Case) {
    let name = c.name.as_str();
    let active = matches!(
        name,
        "Feral Animist" | "Yew Spirit" | "Electrostatic Pummeler" | "Picard, Leading by Example"
    );
    let self_buff = active && name != "Picard, Leading by Example";
    let wide = matches!(
        name,
        "Craterhoof Behemoth" | "Cultivator of Blades" | "Wild Beastmaster" | "Pathbreaker Ibex"
    );
    let power_only = matches!(
        name,
        "Brambleguard Captain" | "Feral Animist" | "Gruul Beastmaster"
    );
    for neg in [false, true] {
        let mut g = game();
        let src = subject(&mut g, c);
        let ally = creature(
            &mut g,
            "Ally",
            if name == "Pathbreaker Ibex" { -3 } else { 2 },
            8,
        );
        if matches!(name, "Cultivator of Blades" | "Syr Faren, the Hengehammer") {
            attack(&mut g, &[src, ally]);
        }
        let mut e = program(&g, src, active, true);
        if !self_buff && !wide {
            e = e.with_targets(vec![Target::Object(ally)]);
        }
        if c.id == 23334 {
            g.push_to_stack(e.clone());
        }
        g.push_to_stack(e);
        let input = if name == "Xenagos, God of Revels" {
            ally
        } else {
            src
        };
        let output = if self_buff { src } else { ally };
        if name != "Craterhoof Behemoth" && c.id != 23334 {
            let delta = if neg { -2 } else { 4 } - pt(&g, input).0;
            pump(&mut g, input, delta, 0);
        }
        let x = if name == "Craterhoof Behemoth" {
            2
        } else {
            pt(&g, input).0.max(0)
        };
        let (p, t) = pt(&g, output);
        let expected = (p + x, t + if power_only { 0 } else { x });
        if c.id == 14523 {
            struct Decline;
            impl DecisionMaker for Decline {
                fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
                    false
                }
            }
            let mut declined = g.clone();
            resolve_stack_entry_with(&mut declined, &mut Decline)
                .unwrap()
                .expect_complete();
            assert_eq!(pt(&declined, output), (p, t));
        }
        if matches!(c.id, 3900 | 14522 | 29099 | 49000 | 53341 | 64931 | 75121) {
            let mut lki = g.clone();
            lki.move_object_by_effect(src, Zone::Exile).unwrap();
            resolve(&mut lki);
            assert_eq!(pt(&lki, output), expected);
        }
        resolve(&mut g);
        assert_eq!(pt(&g, output), expected);
        if c.id == 23334 {
            resolve(&mut g);
            assert_eq!(pt(&g, src).0, 8);
        } else if name == "Craterhoof Behemoth" {
            let new = creature(&mut g, "Late arrival", 1, 1);
            assert_eq!(pt(&g, new), (1, 1));
            assert_eq!(pt(&g, output), expected);
        } else {
            pump(&mut g, input, 3, 0);
            assert_eq!(
                pt(&g, output),
                (expected.0 + if input == output { 3 } else { 0 }, expected.1)
            );
        }
    }
}
pub(super) fn run(c: &Case) {
    let args: Vec<_> = c.scenario.split(':').collect();
    match args.as_slice() {
        ["increment", m] => increment(c, m),
        ["coven", m] => coven(c, m),
        ["total", m] => formidable(c, m),
        ["freeze"] => freeze(c),
        ["switch"] => switches(c),
        ["mimic", p, t] => mimic(c, p.parse().unwrap(), t.parse().unwrap()),
        _ => unreachable!(),
    }
}
