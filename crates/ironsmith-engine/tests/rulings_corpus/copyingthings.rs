//! Resolve real copy effects. Track new tokens independently from their
//! donors and, where appropriate, test the resulting values with another copy.
use super::*;
use ironsmith::{
    AbilityKind, ColorSet, DecisionMaker, ObjectKind, OptionalCostsPaid, StackEntry, StaticAbility,
    Subtype, Supertype, Target, TriggerQueue, UnifiedObjectSnapshot,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    rules::state_based::apply_state_based_actions_with,
    static_abilities::StaticAbilityId as K,
};
const BF: Zone = Zone::Battlefield;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
struct Pick(ObjectId, bool);
impl DecisionMaker for Pick {
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if c.requirements.len() == 1
            && c.requirements[0]
                .legal_targets
                .contains(&Target::Object(self.0))
        {
            return vec![Target::Object(self.0)];
        }
        First.decide_targets(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.1
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if !self.1 {
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description == "Don't copy")
            {
                return vec![o.index];
            }
        }
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.object_id == Some(self.0))
        {
            return vec![o.index];
        }
        c.options
            .iter()
            .filter(|o| o.legal)
            .take(c.min)
            .map(|o| o.index)
            .collect()
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if !self.1 && c.min == 0 {
            return vec![];
        }
        if c.min <= 1 && c.candidates.iter().any(|o| o.legal && o.id == self.0) {
            return vec![self.0];
        }
        First.decide_objects(g, c)
    }
}
fn card(name: &str) -> CardDefinition {
    subject(&json!({"route":name.to_lowercase().replace(' ',"-"),"faces":[name]})).remove(0)
}
fn enter(g: &mut GameState, d: &CardDefinition, pick: ObjectId, yes: bool) -> ObjectId {
    let hand = g.create_object_from_definition(d, A, Zone::Hand);
    let s = g.object(hand).unwrap().stable_id;
    let step = g
        .move_object_with_etb_processing_with_dm(hand, Zone::Battlefield, &mut Pick(pick, yes))
        .unwrap();
    assert!(!step.pending && step.programs.is_empty());
    let x = g.find_object_by_stable_id(s).unwrap();
    assert!(g.battlefield.contains(&x));
    x
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}

fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| g.object(id).unwrap().kind == ObjectKind::Token)
        .collect()
}

fn resolve(g: &mut GameState, x: ObjectId) {
    resolve_stack_entry_with(g, &mut Pick(x, true))
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn pt(g: &GameState, x: ObjectId) -> (i32, i32) {
    (
        g.calculated_power(x).unwrap(),
        g.calculated_toughness(x).unwrap(),
    )
}
fn put(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
fn ability(g: &GameState, x: ObjectId, trigger: bool, n: usize) -> StackEntry {
    let (i, p) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) if !trigger => Some((i, t.effects)),
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects)),
            _ => None,
        })
        .nth(n)
        .unwrap();
    let obj = g.object(x).unwrap();
    StackEntry::ability(x, A, p)
        .with_ability_index(i)
        .with_source_info(obj.stable_id, obj.name.to_string())
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
    g.update_cant_effects();
}
const GY: Zone = Zone::Graveyard;
fn cast(g: &mut GameState, d: &CardDefinition, target: Option<ObjectId>, pick: ObjectId) {
    let s = put(g, d, Zone::Stack);
    let mut e = StackEntry::new(s, A);
    e.targets = target.into_iter().map(Target::Object).collect();
    g.push_to_stack(e);
    resolve(g, pick);
}
fn top(g: &mut GameState, x: ObjectId) {
    let mut q = pending(g);
    q.entries.retain(|e| e.source == x);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn count(g: &GameState, x: ObjectId, trig: bool) -> usize {
    g.current_abilities(x)
        .unwrap()
        .iter()
        .filter(|a| match &a.kind {
            AbilityKind::Activated(_) => !trig,
            AbilityKind::Triggered(_) => trig,
            _ => false,
        })
        .count()
}
fn gain(g: &mut GameState, x: ObjectId, n: u32) {
    g.add_counters(x, PLUS, n).unwrap();
    refresh(g);
}
const GIANT: &str = "Hill Giant";
fn add(g: &mut GameState, n: &str) -> ObjectId {
    put(g, &card(n), BF)
}
fn legendary(g: &GameState, x: ObjectId) -> bool {
    g.current_has_supertype(x, Supertype::Legendary)
}
fn ghalta() -> CardDefinition {
    subject(&json!({"route":"ghalta-primal-hunger","faces":["Ghalta, Primal Hunger"]})).remove(0)
}
fn copies(g: &GameState, prior: &[ObjectId], n: usize) -> Vec<ObjectId> {
    let result: Vec<_> = tokens(g)
        .into_iter()
        .filter(|x| !prior.contains(x))
        .collect();
    assert_eq!(result.len(), n);
    result
}
fn sprout(g: &mut GameState, marker: ObjectId) -> ObjectId {
    cast(g, &card("Sprout"), None, marker);
    tokens(g)[0]
}
fn start(g: &mut GameState, x: ObjectId, trig: bool, idx: usize, ts: &[ObjectId]) {
    let mut e = ability(g, x, trig, idx);
    e.targets = ts.iter().copied().map(Target::Object).collect();
    g.push_to_stack(e);
    resolve(g, x);
}
fn sba(g: &mut GameState) {
    apply_state_based_actions_with(g, &mut First).unwrap();
    refresh(g);
}
fn attach(g: &mut GameState, a: ObjectId, b: ObjectId) {
    assert!(g.attach_object_to_target(a, AttachmentTarget::Object(b)));
    refresh(g);
}
fn bulk(c: &Case) {
    let mut g = game();
    let art = c.id >= 41273;
    let mut changed = add(&mut g, if art { "Bonesplitter" } else { "Runeclaw Bear" });
    let untouched = g.create_object_from_definition(
        &card(if art { "Sol Ring" } else { "Llanowar Elves" }),
        B,
        BF,
    );
    let old = g.current_name(untouched);
    let base = add(&mut g, if art { "Ornithopter" } else { GIANT });
    let donor = match c.id {
        4241 | 41275 => enter(&mut g, &card("Clone"), base, true),
        4242 => sprout(&mut g, base),
        41273 => {
            let carrier = add(&mut g, "Runeclaw Bear");
            attach(&mut g, changed, carrier);
            base
        }
        41274 => {
            cast(&mut g, &card("Servo Exhibition"), None, base);
            changed = tokens(&g)[0];
            base
        }
        _ => base,
    };
    let name = g.current_name(donor);
    let size = pt(&g, donor);
    gain(&mut g, donor, 4);
    g.tap(donor);
    if art {
        let s = put(&mut g, &c.def, Zone::Stack);
        let mut e = StackEntry::new(s, A);
        e.chosen_modes = Some(vec![1]);
        e.targets = vec![Target::Object(donor)];
        g.push_to_stack(e);
        resolve(&mut g, donor);
    } else {
        cast(&mut g, &c.faces[1], Some(donor), donor);
    }
    assert_eq!(g.current_name(changed), name);
    assert_eq!(pt(&g, changed), size);
    assert!(!g.is_tapped(changed));
    assert_eq!(g.current_name(untouched), old);
    assert_eq!(
        g.object(changed).unwrap().kind == ObjectKind::Token,
        c.id == 41274
    );
    if c.id == 41273 {
        sba(&mut g);
        assert!(g.object(changed).unwrap().attached_to.is_none());
    }
    let later = add(&mut g, if art { "Sol Ring" } else { "Llanowar Elves" });
    assert_eq!(g.current_name(later), old);
}
fn combat(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def, BF);
    let drifter = c.id > 70000;
    let y = if drifter {
        x
    } else {
        add(&mut g, "Runeclaw Bear")
    };
    let coat = add(&mut g, "Bonesplitter");
    attach(&mut g, coat, y);
    gain(&mut g, y, 2);
    cast(&mut g, &card("Giant Growth"), Some(y), y);
    let donor = put(
        &mut g,
        &card(if c.id == 15999 {
            "Elvish Visionary"
        } else {
            GIANT
        }),
        Zone::Library,
    );
    let _ = pending(&mut g);
    let name = g.current_name(donor);
    start(&mut g, x, true, 0, &[]);
    assert_eq!(g.current_name(y), name);
    assert_eq!(
        g.object(coat).unwrap().attached_to,
        Some(AttachmentTarget::Object(y))
    );
    let p = if c.id == 15999 { 1 } else { 3 };
    assert_eq!(pt(&g, y), (p + 7, p + 5));
    if drifter {
        assert!(g.current_has_static_ability_id(y, K::Flying));
        assert_eq!(count(&g, y, true), 0);
        assert!(!g.object_has_ability(y, &StaticAbility::look_at_top_card_of_library()));
    } else {
        assert_ne!(g.current_name(x), name);
        assert!(!pending(&mut g).entries.iter().any(|e| e.source == y));
    }
}
fn dying(c: &Case) {
    let mut g = game();
    let s = put(&mut g, &c.def, BF);
    let patriarch = c.id < 30000;
    let kinzu = matches!(c.id, 36916..=36919);
    let extra = if c.id == 26251 {
        Some(put(&mut g, &c.def, BF))
    } else {
        None
    };
    let base = add(
        &mut g,
        if matches!(c.id, 36919 | 45274) {
            "Scion of the Wild"
        } else {
            GIANT
        },
    );
    let x = if matches!(c.id, 26250 | 26253 | 36918 | 45273) {
        enter(&mut g, &card("Clone"), base, true)
    } else {
        base
    };
    let name = g.current_name(x);
    gain(&mut g, x, 4);
    if patriarch {
        g.add_counters(x, CounterType::Infection, 1).unwrap();
    }
    cast(&mut g, &card("Murder"), Some(x), x);
    let mut q = pending(&mut g);
    q.entries
        .retain(|e| e.source == s || extra == Some(e.source));
    let n = 1 + usize::from(extra.is_some());
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    for _ in 0..n {
        resolve(&mut g, s);
    }
    if kinzu {
        assert_eq!(g.player(A).unwrap().life, 18);
    }
    add(&mut g, "Runeclaw Bear");
    for y in copies(&g, &[], n) {
        assert_eq!(g.current_name(y), name);
        assert_eq!(pt(&g, y), if patriarch { (3, 3) } else { (1, 1) });
        if patriarch {
            assert!(g.current_has_subtype(y, Subtype::Tyranid));
        } else {
            let z = enter(&mut g, &card("Clone"), y, true);
            for v in [y, z] {
                assert_eq!(pt(&g, v), (1, 1));
                if kinzu {
                    assert!(
                        g.object_has_ability(v, &StaticAbility::toxic(1)),
                        "toxic 1 missing from {}",
                        if v == y {
                            "Kinzu token"
                        } else {
                            "Clone of Kinzu token"
                        }
                    );
                } else {
                    assert!(g.current_has_subtype(v, Subtype::Nightmare));
                }
            }
        }
    }
}
fn entry(c: &Case) {
    let mut g = game();
    let base = add(
        &mut g,
        if matches!(c.id, 43641 | 33039) {
            "Arcbound Worker"
        } else {
            GIANT
        },
    );
    match c.id {
        33031 | 33035 | 33039 => {
            let r = put(&mut g, &c.def, BF);
            attach(&mut g, r, base);
            let rival = if c.id == 33031 {
                let u = subject(
                    &json!({"route":"urabrask-the-hidden","faces":["Urabrask the Hidden"]}),
                )
                .remove(0);
                g.create_object_from_definition(&u, B, BF)
            } else {
                add(&mut g, "Runeclaw Bear")
            };
            let y = enter(
                &mut g,
                &card(if c.id == 33035 {
                    "Clone"
                } else {
                    "Runeclaw Bear"
                }),
                rival,
                true,
            );
            assert_eq!(g.current_name(y), g.current_name(base));
            if c.id == 33031 {
                assert!(g.is_tapped(y));
            }
            if c.id == 33039 {
                assert_eq!(g.counter_count(y, PLUS), 1);
            }
        }
        42663 => {
            let y = enter(&mut g, &c.def, base, true);
            let z = enter(&mut g, &card("Clone"), y, true);
            for v in [y, z] {
                assert_eq!(g.current_name(v), g.current_name(base));
                assert!(g.current_has_subtype(v, Subtype::Spirit));
            }
        }
        _ => {
            let target = match c.id {
                43649 => {
                    let land = add(&mut g, "Forest");
                    cast(&mut g, &card("Vengeant Earth"), Some(land), land);
                    assert!(g.current_is_creature(land));
                    land
                }
                43647 => sprout(&mut g, base),
                _ => base,
            };
            let y = enter(&mut g, &c.def, target, true);
            assert_eq!(g.current_name(y), g.current_name(target));
            assert!(legendary(&g, y));
            assert!(g.current_has_supertype(y, Supertype::Snow));
            assert_eq!(
                g.counter_count(y, PLUS),
                match c.id {
                    43641 => 3,
                    43649 => 0,
                    _ => 2,
                }
            );
            assert_eq!(
                g.current_has_static_ability_id(y, K::Changeling),
                c.id != 43649
            );
            assert_eq!(g.current_is_creature(y), c.id != 43649);
            assert_ne!(g.object(y).unwrap().kind, ObjectKind::Token);
            if c.id == 43642 {
                sba(&mut g);
                assert!(g.battlefield.contains(&target) && g.battlefield.contains(&y));
            }
        }
    }
}
use ironsmith::{AttackTarget, AttackerDeclaration, CombatState, Step};
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    g.refresh_continuous_state().unwrap();
    let mut q = TriggerQueue::new();
    let mut combat = CombatState::default();
    let attacks: Vec<_> = ids
        .iter()
        .map(|&x| AttackerDeclaration {
            creature: x,
            target: AttackTarget::Player(B),
        })
        .collect();
    ironsmith::apply_attacker_declarations(g, &mut combat, &mut q, &attacks).unwrap();
    g.combat = Some(combat);
    q
}
fn strike(g: &mut GameState, x: ObjectId, pick: ObjectId) {
    g.remove_summoning_sickness(x);
    let mut q = attack(g, &[x]);
    q.entries.retain(|e| e.source == x);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pick(pick, true)).unwrap();
}
fn grave(c: &Case) {
    let mut g = game();
    let hour = c.id < 40000;
    let sauron = matches!(c.id, 56324 | 56325);
    let etb = matches!(c.id, 31620 | 66677);
    let d = if c.id == 66678 {
        ghalta()
    } else {
        card(if etb {
            "Elvish Visionary"
        } else {
            "Runeclaw Bear"
        })
    };
    let old = put(&mut g, &d, BF);
    let name = g.current_name(old);
    gain(&mut g, old, 5);
    g.tap(old);
    let y = g.move_object_by_effect(old, GY).unwrap();
    let _ = pending(&mut g);
    if hour {
        let s = put(&mut g, &c.def, Zone::Stack);
        g.object_mut(s).unwrap().x_value = Some(1);
        g.push_to_stack(
            StackEntry::new(s, A)
                .with_x(1)
                .with_targets(vec![Target::Object(y)]),
        );
        resolve(&mut g, y);
    } else {
        let s = put(&mut g, &c.def, BF);
        if sauron {
            strike(&mut g, s, y);
            resolve(&mut g, y);
        } else {
            start(&mut g, s, true, 0, &[y]);
        }
    }
    let t = copies(&g, &[], 1)[0];
    assert_eq!(g.current_name(t), name);
    assert_eq!(g.counter_count(t, PLUS), 0);
    assert_eq!(g.is_tapped(t), sauron);
    if etb {
        top(&mut g, t);
        put(&mut g, &card("Plains"), Zone::Library);
        resolve(&mut g, t);
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
    }
    let z = enter(&mut g, &card("Clone"), t, true);
    for v in [t, z] {
        if hour || sauron {
            let (p, typ) = if hour {
                (4, Subtype::Zombie)
            } else {
                (3, Subtype::Wraith)
            };
            assert_eq!(pt(&g, v), (p, p));
            assert!(g.current_has_subtype(v, typ));
            assert!(!g.current_has_subtype(v, Subtype::Bear));
            assert_eq!(g.current_colors(v), Some(ColorSet::BLACK));
            if c.id == 31622 {
                assert_eq!(
                    UnifiedObjectSnapshot::from_object(g.object(v).unwrap(), &g).mana_value(),
                    2
                );
            }
        } else {
            assert!(g.current_has_subtype(v, Subtype::Mutant));
            assert!(!legendary(&g, v));
            assert_eq!(
                pt(&g, v),
                if etb {
                    (1, 1)
                } else if c.id == 66678 {
                    (12, 12)
                } else {
                    (2, 2)
                }
            );
        }
    }
}
fn artifact(c: &Case) {
    let mut g = game();
    let s = put(&mut g, &c.def, BF);
    if c.id == 55675 {
        let ring = add(&mut g, "Sol Ring");
        let donor = add(&mut g, "Bonesplitter");
        assert!(g.current_has_subtype(donor, Subtype::Equipment));
        let y = add(&mut g, "Runeclaw Bear");
        let mut e = ability(&g, s, false, 0);
        e.targets = vec![Target::Object(ring), Target::Object(donor)];
        let (_, p) = g
            .current_abilities(s)
            .unwrap()
            .into_iter()
            .enumerate()
            .find_map(|(i, a)| match a.kind {
                AbilityKind::Activated(k) => Some((i, k.effects)),
                _ => None,
            })
            .unwrap();
        let r = requirements(&g, &p, A, Some(s), None);
        e.target_assignments = build_target_assignments(&r, &e.targets, 0).unwrap();
        g.push_to_stack(e);
        resolve(&mut g, ring);
        assert!(g.current_has_subtype(ring, Subtype::Equipment));
        attach(&mut g, ring, y);
        ironsmith::turn::execute_cleanup_step(&mut g);
        sba(&mut g);
        assert!(!g.current_has_subtype(ring, Subtype::Equipment));
        assert!(g.object(ring).unwrap().attached_to.is_none());
    } else {
        let y = match c.id {
            55679 => add(&mut g, "Skyscanner"),
            55681 => {
                cast(&mut g, &card("Servo Exhibition"), None, s);
                tokens(&g)[0]
            }
            _ => {
                let o = add(&mut g, "Ornithopter");
                enter(&mut g, &card("Sculpting Steel"), o, true)
            }
        };
        let name = g.current_name(y);
        let size = pt(&g, y);
        gain(&mut g, y, 3);
        g.tap(y);
        let old = tokens(&g);
        start(&mut g, s, false, 2, &[]);
        let ts = copies(&g, &old, if c.id == 55679 { 1 } else { 2 });
        for t in ts {
            assert_eq!(g.current_name(t), name);
            assert_eq!(pt(&g, t), size);
            assert!(!g.is_tapped(t));
            if c.id == 55679 {
                top(&mut g, t);
            }
        }
    }
}
fn legend(c: &Case) {
    let mut g = game();
    if c.id < 40000 {
        let s = put(&mut g, &c.def, Zone::Stack);
        let key = g.object(s).unwrap().stable_id;
        let mut costs = OptionalCostsPaid::from_costs(&c.def.optional_costs);
        costs.pay_times(0, 1);
        g.object_mut(s).unwrap().optional_costs_paid = costs.clone();
        g.push_to_stack(StackEntry::new(s, A).with_optional_costs_paid(costs));
        resolve(&mut g, s);
        let x = g.find_object_by_stable_id(key).unwrap();
        top(&mut g, x);
        g.add_counters(x, CounterType::Loyalty, 2).unwrap();
        resolve(&mut g, x);
        let t = copies(&g, &[], 1)[0];
        let z = enter(&mut g, &card("Clever Impersonator"), t, true);
        sba(&mut g);
        assert!(legendary(&g, x));
        assert_eq!(g.counter_count(x, CounterType::Loyalty), 6);
        for v in [t, z] {
            assert!(g.battlefield.contains(&v));
            assert!(!legendary(&g, v));
            assert_eq!(g.counter_count(v, CounterType::Loyalty), 1);
        }
    } else {
        let s = put(&mut g, &c.def, BF);
        let saga = c.id == 66507;
        let d = if saga {
            ghalta()
        } else if c.id == 76402 {
            card("Oath of Nissa")
        } else {
            card("Bonds of Mortality")
        };
        let y = put(&mut g, &d, BF);
        let t = if c.id == 76404 {
            let v = enter(&mut g, &card("Copy Enchantment"), y, true);
            g.move_object_by_effect(y, GY).unwrap();
            v
        } else {
            y
        };
        let _ = pending(&mut g);
        start(&mut g, s, saga, 0, &[t]);
        let copy = copies(&g, &[], 1)[0];
        assert_eq!(g.current_name(t), g.current_name(copy));
        if c.id == 76400 {
            top(&mut g, copy);
        }
        let z = enter(&mut g, &card("Clever Impersonator"), copy, true);
        for v in [copy, z] {
            assert!(!legendary(&g, v));
            assert_eq!(g.current_name(t), g.current_name(v));
            if saga {
                assert!(g.current_has_subtype(v, Subtype::Reflection));
                assert!(g.current_has_static_ability_id(v, K::Haste));
            }
        }
    }
}
fn dragon(c: &Case) {
    let mut g = game();
    let s = put(&mut g, &c.def, BF);
    let y = if c.id == 56165 {
        let a = add(&mut g, "Dragon Roost");
        start(&mut g, a, false, 0, &[]);
        tokens(&g)[0]
    } else {
        let d = card(if c.id == 56163 {
            "Dragonlord Dromoka"
        } else {
            "Shivan Dragon"
        });
        let x = put(&mut g, &d, Zone::Stack);
        let key = g.object(x).unwrap().stable_id;
        g.push_to_stack(StackEntry::new(x, A));
        resolve(&mut g, x);
        g.find_object_by_stable_id(key).unwrap()
    };
    top(&mut g, s);
    if c.id == 56166 {
        let a = add(&mut g, GIANT);
        cast(&mut g, &card("Cytoshape"), Some(y), a);
    }
    let size = pt(&g, y);
    gain(&mut g, y, 2);
    resolve(&mut g, s);
    assert_eq!(pt(&g, s), size);
    assert!(
        g.current_name(s)
            .is_some_and(|n| n.eq_ignore_ascii_case(&c.name))
    );
    assert!(legendary(&g, s));
    assert_ne!(g.object(s).unwrap().kind, ObjectKind::Token);
    sba(&mut g);
    assert!(g.battlefield.contains(&s) && g.battlefield.contains(&y));
}
fn token(c: &Case) {
    let mut g = game();
    let land = c.id >= 52574;
    let a = add(
        &mut g,
        if land {
            if c.id == 52574 {
                "Bristling Backwoods"
            } else {
                "Forest"
            }
        } else {
            GIANT
        },
    );
    let donor = match c.id {
        1164 => sprout(&mut g, a),
        52576 => {
            cast(&mut g, &c.def, Some(a), a);
            tokens(&g)[0]
        }
        52577 => enter(&mut g, &card("Vesuva"), a, true),
        _ => a,
    };
    let size = if land { (3, 3) } else { pt(&g, donor) };
    let name = g.current_name(donor);
    gain(&mut g, donor, 2);
    g.tap(donor);
    let old = tokens(&g);
    let s = put(&mut g, &c.def, Zone::Stack);
    let mut e = StackEntry::new(s, A).with_targets(vec![Target::Object(donor)]);
    if !land {
        g.object_mut(s).unwrap().x_value = Some(2);
        e = e.with_x(2);
    }
    g.push_to_stack(e);
    resolve(&mut g, donor);
    let q = pending(&mut g);
    for t in copies(&g, &old, if land { 3 } else { 2 }) {
        assert_eq!(g.current_name(t), name);
        assert_eq!(pt(&g, t), size);
        assert_eq!(g.counter_count(t, PLUS), 0);
        assert_eq!(g.is_tapped(t), c.id == 52574);
        if land {
            assert!(g.current_has_card_type(t, CardType::Land));
            assert!(g.current_has_static_ability_id(t, K::Vigilance));
            assert!(g.current_has_static_ability_id(t, K::Menace));
        }
        if matches!(c.id, 1164 | 1165 | 52574) {
            assert_eq!(q.entries.iter().filter(|e| e.source == t).count(), 1);
        }
        if c.id == 16849 {
            assert!(g.current_has_static_ability_id(t, K::Haste));
        }
    }
}
fn venser(c: &Case) {
    let mut g = game();
    let s = put(&mut g, &c.def, BF);
    let spell = c.id == 72641;
    let t = if spell {
        let id = g.create_object_from_definition(&card("Sprout"), B, Zone::Stack);
        g.push_to_stack(StackEntry::new(id, B));
        add(&mut g, "Young Pyromancer");
        id
    } else if c.id == 72637 {
        let a = add(&mut g, GIANT);
        let id = g.create_object_from_definition(&card("Clone"), B, Zone::Stack);
        let key = g.object(id).unwrap().stable_id;
        g.push_to_stack(StackEntry::new(id, B));
        resolve(&mut g, a);
        g.find_object_by_stable_id(key).unwrap()
    } else {
        g.create_object_from_definition(
            &card(if c.id == 72644 { "Soul Warden" } else { GIANT }),
            B,
            BF,
        )
    };
    if !spell {
        gain(&mut g, t, 3);
        g.tap(t);
    }
    let _ = pending(&mut g);
    let mut e = ability(&g, s, true, 0);
    e.chosen_modes = Some(vec![usize::from(!spell)]);
    e.targets = vec![Target::Object(t)];
    g.push_to_stack(e);
    resolve(&mut g, t);
    let q = pending(&mut g);
    if spell {
        assert_eq!(g.stack.len(), 3);
        assert!(q.entries.is_empty());
        for e in &g.stack[1..] {
            assert_eq!(g.object(e.object_id).unwrap().kind, ObjectKind::SpellCopy);
        }
    } else {
        for v in copies(&g, &[], 2) {
            assert_eq!(g.current_name(v), g.current_name(t));
            assert_eq!(pt(&g, v), if c.id == 72644 { (1, 1) } else { (3, 3) });
            assert!(!g.is_tapped(v));
            if c.id == 72644 {
                assert_eq!(q.entries.iter().filter(|e| e.source == v).count(), 1);
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "bulk" => bulk(c),
        "combat" => combat(c),
        "dying" => dying(c),
        "entry" => entry(c),
        "grave" => grave(c),
        "artifact" => artifact(c),
        "legend" => legend(c),
        "dragon" => dragon(c),
        "token" => token(c),
        "venser" => venser(c),
        _ => unreachable!(),
    }
}
