//! Relentless Dead through Rescuer Sphinx.
use super::myriad::{act, fund};
use super::*;
use CounterType::{MinusOneMinusOne as Minus, PlusOnePlusOne as Plus};
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Exile, Graveyard as GY, Hand, Library, Stack};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, ColorSet, CombatState,
    DecisionMaker, Effect, LegalAction, ManaSymbol, ObjectFilter, StackEntry, StaticAbility, Step,
    Subtype, Target, TriggerQueue, Until, apply_attacker_declarations,
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        apply_multiplayer_blocker_declarations, build_target_assignments, check_and_apply_sbas,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    game_state::TargetDistribution,
    object::AttachmentTarget::Object,
};
#[derive(Default)]
struct Plan {
    pick: Vec<ObjectId>,
    ts: Vec<Target>,
    m: Vec<usize>,
    seats: Vec<(PlayerId, usize)>,
    opts: Vec<PlayerId>,
    no: bool,
    last: bool,
}
impl DecisionMaker for Plan {
    fn decide_order(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::OrderContext,
    ) -> Vec<ObjectId> {
        let mut order = c.items.iter().map(|i| i.0).collect::<Vec<_>>();
        self.opts.push(c.player);
        if self.last {
            order.reverse();
        }
        order
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.no && c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        if c.description.contains("prevention shield") {
            self.opts.push(c.player);
            return if self.last { c.max } else { c.min };
        }
        2.clamp(c.min, c.max)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.seats.push((c.player, g.battlefield.len()));
        assert!(self.seats.len() < 24);
        let mut ids: Vec<_> = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect();
        if !self.pick.is_empty() {
            ids.retain(|x| self.pick.contains(x));
        }
        ids.truncate(if self.no {
            c.min
        } else {
            c.max.unwrap_or(ids.len())
        });
        ids
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.opts.push(c.player);
        if c.description.to_lowercase().contains("choose mode") {
            return self.m.clone();
        }
        if self.last && c.max == 1 {
            if let Some(o) = c.options.iter().rev().find(|x| x.legal) {
                return vec![o.index];
            }
        }
        First.decide_options(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.ts.is_empty() {
            return First.decide_targets(g, c);
        }
        for t in &self.ts {
            assert!(c.requirements.iter().any(|r| r.legal_targets.contains(t)));
        }
        self.ts.clone()
    }
}
fn pop(g: &mut GameState, d: &mut Plan) {
    resolve_stack_entry_with(g, d).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn resolve(g: &mut GameState) {
    pop(g, &mut Plan::default());
}
fn stack(g: &mut GameState, q: &mut TriggerQueue, d: &mut Plan) -> usize {
    let n = q.entries.len();
    put_triggers_on_stack_with_dm(g, q, d).unwrap();
    n
}
fn drain(g: &mut GameState, d: &mut Plan) -> usize {
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    stack(g, &mut q, d)
}
fn step(g: &mut GameState, s: Step) {
    g.turn.phase = if s == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    stack(g, &mut q, &mut Plan::default());
}
fn place(g: &mut GameState, n: &str, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&real(n), p, z)
}
fn put(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, BF)
}
fn spell(g: &mut GameState, c: &Case, ts: Vec<Target>) -> ObjectId {
    let s = g.create_object_from_definition(&c.def, A, Stack);
    g.push_to_stack(StackEntry::new(s, A).with_targets(ts));
    s
}
fn activate(g: &mut GameState, s: ObjectId, ts: Vec<Target>) {
    let (i, p) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .find_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) => Some((i, t.effects)),
            _ => None,
        })
        .unwrap();
    g.push_to_stack(
        StackEntry::ability(s, A, p)
            .with_ability_index(i)
            .with_targets(ts),
    );
}
fn action(g: &GameState, x: ObjectId) -> LegalAction {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| {
            matches!(a,LegalAction::ActivateAbility{source,..}if *source==x)
                || matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x)
        })
        .unwrap()
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ironsmith::ObjectKind::Token)
        .collect()
}
fn fill(g: &mut GameState) {
    let d = real("Forest");
    for _ in 0..10 {
        g.create_object_from_definition(&d, A, Library);
    }
}
fn effect(g: &mut GameState, s: ObjectId, p: PlayerId, e: Effect) {
    g.push_to_stack(StackEntry::ability(s, p, vec![e]));
    resolve(g);
}
fn real(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(',',"").replace([' ','\''],"-"),"faces":[n]}))
        .remove(0)
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn move_all(g: &mut GameState, from: Zone, to: Zone) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        src,
        A,
        vec![Effect::move_to_zone(
            ChooseSpec::All(ObjectFilter::default().in_zone(from)),
            to,
            false,
        )],
    ));
    resolve(g);
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    let v = ids
        .iter()
        .map(|&x| {
            g.remove_summoning_sickness(x);
            AttackerDeclaration {
                creature: x,
                target: AttackTarget::Player(B),
            }
        })
        .collect::<Vec<_>>();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut q = TriggerQueue::new();
    let mut state = CombatState::default();
    apply_attacker_declarations(g, &mut state, &mut q, &v).unwrap();
    g.combat = Some(state);
    q
}
fn arrival(c: &Case) {
    for early in [false, true] {
        let mut g = game();
        let mut d = Plan::default();
        match c.id {
            53038 => {
                let s = g.create_object_from_definition(&c.def, A, Hand);
                let key = g.object(s).unwrap().stable_id;
                for _ in 0..2 {
                    place(&mut g, "Grizzly Bears", A, if early { BF } else { Hand });
                }
                move_all(&mut g, Hand, BF);
                let x = g.find_object_by_stable_id(key).unwrap();
                assert_eq!(g.counter_count(x, Minus), 2);
                assert_eq!(drain(&mut g, &mut d), if early { 0 } else { 2 });
                while !g.stack.is_empty() {
                    resolve(&mut g);
                }
                assert_eq!(g.counter_count(x, Minus), if early { 2 } else { 0 });
            }
            53083 => {
                put(&mut g, c);
                g.refresh_continuous_state().unwrap();
                let owner = if early { A } else { B };
                let x = place(&mut g, "Grizzly Bears", owner, Stack);
                let key = g.object(x).unwrap().stable_id;
                g.push_to_stack(StackEntry::new(x, owner));
                resolve(&mut g);
                let id = g.find_object_by_stable_id(key).unwrap();
                assert!(g.battlefield.contains(&id));
                assert_eq!(g.counter_count(id, Plus), early as u32);
            }
            53118 => {
                let x = put(&mut g, c);
                let y = place(&mut g, "Anointed Peacekeeper", A, Hand);
                let other = g.move_object_by_effect(y, BF).unwrap();
                assert_eq!(drain(&mut g, &mut d), 1);
                d.no = early;
                pop(&mut g, &mut d);
                assert_eq!(g.current_name(x) == g.current_name(other), !early);
                assert_eq!(g.chosen_named_option(x), None);
            }
            53123 => {
                let s = put(&mut g, c);
                for n in ["Grizzly Bears", "Sol Ring", "Llanowar Elves"] {
                    place(&mut g, n, A, Hand);
                }
                move_all(&mut g, Hand, BF);
                assert_eq!(drain(&mut g, &mut d), 2);
                if early {
                    g.stack.reverse();
                }
                resolve(&mut g);
                let n = g.current_name(s).unwrap().to_string();
                resolve(&mut g);
                let m = g.current_name(s).unwrap().to_string();
                assert_ne!(n, m);
                for name in [n, m] {
                    assert!(matches!(name.as_str(), "Grizzly Bears" | "Llanowar Elves"));
                }
            }
            _ => {
                let x = place(&mut g, "Kronch Wrangler", A, if early { BF } else { Hand });
                let wrangler = g.object(x).unwrap().stable_id;
                let s = g.create_object_from_definition(&c.def, A, Hand);
                let k = g.object(s).unwrap().stable_id;
                move_all(&mut g, Hand, BF);
                let s = g.find_object_by_stable_id(k).unwrap();
                let y = g.find_object_by_stable_id(wrangler).unwrap();
                assert_eq!(
                    g.counter_count(s, Plus),
                    early as u32,
                    "Wrangler initially present={early}; now {:?}",
                    g.object(y).unwrap().zone
                );
                assert_eq!(hand(&g, A), early as usize);
                assert_eq!(g.object(y).unwrap().zone, if early { Hand } else { BF });
                assert_eq!(drain(&mut g, &mut d), 0);
            }
        }
    }
}
fn copy(c: &Case) {
    for etb in [false, true] {
        let mut g = game();
        fill(&mut g);
        let d = real(if etb {
            "Elvish Visionary"
        } else {
            "Triskelion"
        });
        let kind = if etb {
            Subtype::Elf
        } else {
            Subtype::Construct
        };
        let mut dm = Plan::default();
        let renewed = matches!(c.id, 53175..=53177);
        let s = if c.id == 53036 {
            None
        } else {
            Some(put(&mut g, c))
        };
        if renewed {
            g.set_chosen_creature_type(s.unwrap(), kind);
        }
        let x = g.create_object_from_definition(&d, A, BF);
        let old = if c.id == 53036 {
            x
        } else {
            effect(
                &mut g,
                x,
                A,
                Effect::create_token_copy(ChooseSpec::SpecificObject(x)),
            );
            assert_eq!(drain(&mut g, &mut dm), usize::from(etb));
            if etb {
                resolve(&mut g);
            }
            tokens(&g)[0]
        };
        g.add_counters(old, Plus, 5).unwrap();
        if renewed {
            g.tap(old);
        }
        let before = hand(&g, A);
        if renewed {
            step(&mut g, Step::End);
        } else if let Some(s) = s {
            activate(&mut g, s, vec![O(old)]);
        } else {
            spell(&mut g, c, vec![O(old)]);
        }
        resolve(&mut g);
        let copies = tokens(&g);
        assert_eq!(copies.len(), if c.id == 53036 { 1 } else { 2 });
        let new = *copies.last().unwrap();
        assert_eq!(g.current_name(new), g.current_name(x));
        assert_eq!(g.counter_count(new, Plus), if etb { 0 } else { 3 });
        assert_eq!(g.is_tapped(new), matches!(c.id, 53236 | 53237));
        assert_eq!(drain(&mut g, &mut dm), usize::from(etb));
        if etb {
            resolve(&mut g);
        }
        assert_eq!(hand(&g, A), before + usize::from(etb));
    }
}
fn death(c: &Case) {
    for flag in [false, true] {
        let mut g = game();
        let s = put(&mut g, c);
        let mut d = Plan::default();
        match c.id {
            52978 => {
                let x = place(&mut g, "Walking Corpse", A, GY);
                d.ts = vec![O(x)];
                fund(&mut g, "2b");
                g.move_object_by_effect(s, GY).unwrap();
                let n = drain(&mut g, &mut d);
                assert_eq!(n, 2, "triggers available on stack {}", g.stack.len());
                assert_eq!(g.stack.len(), 2);
                d.no = !flag;
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 3);
                for _ in 0..2 {
                    pop(&mut g, &mut d);
                }
                assert_eq!(
                    (hand(&g, A), g.battlefield.len()),
                    (usize::from(flag), usize::from(flag))
                );
            }
            53018 => {
                let x = place(
                    &mut g,
                    if flag { "Soul Warden" } else { "Grizzly Bears" },
                    A,
                    BF,
                );
                let y = creature(&mut g, "Body", 1, 1);
                g.refresh_continuous_state().unwrap();
                g.move_object_by_effect(y, GY).unwrap();
                assert_eq!(drain(&mut g, &mut d), usize::from(flag));
                g.move_object_by_effect(x, Exile).unwrap();
                if flag {
                    resolve(&mut g);
                }
                assert_eq!(
                    (g.player(A).unwrap().life, g.player(B).unwrap().life),
                    (20 + flag as i32, 20 - flag as i32)
                );
            }
            53044 => {
                let t = creature(&mut g, "Target", 1, 1);
                let oz = place(&mut g, "The Ozolith", A, BF);
                d.ts = vec![O(t)];
                if flag {
                    g.add_counters(s, Plus, 3).unwrap();
                    g.add_counters(s, CounterType::Flying, 1).unwrap();
                }
                g.move_object_by_effect(s, GY).unwrap();
                drain(&mut g, &mut d);
                while !g.stack.is_empty() {
                    resolve(&mut g);
                }
                for x in [t, oz] {
                    assert_eq!(g.counter_count(x, Plus), 3 * flag as u32);
                    assert_eq!(g.counter_count(x, CounterType::Flying), flag as u32);
                }
            }
            _ => {
                let n = if c.id == 53061 {
                    "Grizzly Bears"
                } else {
                    "Sol Ring"
                };
                let x = if c.id == 53061 {
                    let y = place(&mut g, n, A, BF);
                    let x = place(&mut g, "Clone", A, BF);
                    copy_as(&mut g, x, y);
                    x
                } else {
                    let x = place(&mut g, n, A, BF);
                    change(
                        &mut g,
                        x,
                        Modification::AddCardTypes(vec![CardType::Creature]),
                    );
                    x
                };
                place(&mut g, if flag { n } else { "Forest" }, A, Library);
                g.move_object_by_effect(x, GY).unwrap();
                assert_eq!(drain(&mut g, &mut d), 1);
                resolve(&mut g);
                assert_eq!(hand(&g, A), usize::from(flag));
            }
        }
    }
}
use ironsmith::effects::{ApplyContinuousEffect, RuntimeModification};
fn copy_as(g: &mut GameState, id: ObjectId, other: ObjectId) {
    let e = Effect::new(ApplyContinuousEffect::new_runtime(
        EffectTarget::Specific(id),
        RuntimeModification::CopyOf {
            source: ChooseSpec::SpecificObject(other),
            preserve_source_abilities: false,
            name_override: None,
            name_override_surface: None,
            add_supertypes: vec![],
            copy_exception_surface: None,
        },
        Until::EndOfTurn,
    ));
    g.push_to_stack(StackEntry::ability(id, A, vec![e]));
    resolve(g);
    assert_eq!(g.current_name(id), g.current_name(other));
}
fn attachments(c: &Case) {
    let mut g = game();
    let mut d = Plan::default();
    match c.id {
        53019 => {
            let x = place(&mut g, "Sol Ring", A, BF);
            let y = place(&mut g, "Sol Ring", B, BF);
            let old = place(&mut g, "Ensoul Artifact", A, BF);
            assert!(g.attach_object_to_target(old, Object(x)));
            let a = put(&mut g, c);
            assert!(g.attach_object_to_target(a, Object(x)));
            g.refresh_continuous_state().unwrap();
            assert!(g.object_has_ability(x, &StaticAbility::shroud()));
            let fresh = place(&mut g, "Ensoul Artifact", A, BF);
            assert!(g.attach_object_to_target(fresh, Object(y)));
            assert!(g.attach_object_to_target(fresh, Object(x)));
            drain(&mut g, &mut d);
            for id in [old, fresh] {
                assert_eq!(g.object(id).unwrap().attached_to, Some(Object(x)));
            }
        }
        53030 | 53032 => {
            let x = place(&mut g, "Bonesplitter", A, GY);
            let k = g.object(x).unwrap().stable_id;
            spell(&mut g, c, vec![O(x)]);
            resolve(&mut g);
            let x = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(g.current_power(x), Some(5));
            if c.id == 53032 {
                change(
                    &mut g,
                    x,
                    Modification::SetPowerToughness {
                        power: 6.into(),
                        toughness: 7.into(),
                        sublayer: PtSublayer::Setting,
                    },
                );
                assert_eq!(
                    (g.current_power(x), g.current_toughness(x)),
                    (Some(6), Some(7))
                );
            } else {
                let y = creature(&mut g, "Target", 1, 1);
                fund(&mut g, "1");
                d.ts = vec![O(y)];
                let a = action(&g, x);
                act(&mut g, A, a, &mut d).unwrap();
                resolve(&mut g);
                assert!(g.object(x).unwrap().attached_to.is_none());
            }
        }
        53221 => {
            let old = place(&mut g, "Eidolon of Blossoms", A, BF);
            let mut devour = real("Thunder-Thrash Elder");
            devour.card.card_types.push(CardType::Enchantment);
            let x = g.create_object_from_definition(&devour, A, GY);
            let k = g.object(x).unwrap().stable_id;
            d.pick = vec![old];
            spell(&mut g, c, vec![]);
            pop(&mut g, &mut d);
            let y = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(g.counter_count(y, Plus), 3);
            assert_eq!(g.battlefield.len(), 1);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
        }
        53222 | 53223 | 53300 => {
            for available in [false, true] {
                let mut h = game();
                let aura = place(&mut h, "Holy Strength", A, GY);
                let k = h.object(aura).unwrap().stable_id;
                if c.id == 53222 {
                    place(&mut h, "Eidolon of Blossoms", A, GY);
                }
                let x = if available {
                    Some(
                        h.create_object_from_definition(
                            &CardDefinitionBuilder::new(CardId::new(), "Safe")
                                .card_types(vec![CardType::Creature])
                                .hexproof()
                                .power_toughness(PowerToughness::fixed(1, 1))
                                .build(),
                            B,
                            BF,
                        ),
                    )
                } else {
                    None
                };
                if c.id == 53300 {
                    d.ts = vec![O(aura)];
                    spell(&mut h, c, vec![]);
                    resolve(&mut h);
                    drain(&mut h, &mut d);
                } else {
                    spell(&mut h, c, vec![]);
                }
                pop(&mut h, &mut d);
                let id = h.find_object_by_stable_id(k).unwrap();
                assert_eq!(h.object(id).unwrap().zone, if available { BF } else { GY });
                assert_eq!(h.object(id).unwrap().attached_to, x.map(Object));
            }
        }
        53241 => {
            let x = place(&mut g, "Sol Ring", A, BF);
            let src = g.new_object_id();
            let cid = g.effect_store.continuous_effects.add_effect(
                ContinuousEffect::new(
                    src,
                    A,
                    EffectTarget::Specific(x),
                    Modification::AddCardTypes(vec![CardType::Creature]),
                )
                .until(Until::EndOfTurn),
            );
            g.refresh_continuous_state().unwrap();
            assert!(g.current_is_creature(x));
            let a = put(&mut g, c);
            assert!(g.attach_object_to_target(a, Object(x)));
            g.refresh_continuous_state().unwrap();
            g.effect_store.continuous_effects.remove_effect(cid);
            g.refresh_continuous_state().unwrap();
            assert!(g.current_is_creature(x));
            assert_eq!(g.current_toughness(x), Some(1));
        }
        _ => unreachable!(),
    }
}
fn rescue(c: &Case) {
    let mut g = game();
    let mut d = Plan::default();
    let x = place(&mut g, "Grizzly Bears", A, GY);
    let y = if c.id == 53303 {
        g.create_token_object_from_definition(&real("Llanowar Elves"), A, BF)
    } else {
        place(&mut g, "Llanowar Elves", A, BF)
    };
    if c.id == 53301 {
        place(&mut g, "Rest in Peace", A, BF);
    }
    let k = g.object(y).unwrap().stable_id;
    let s = g.create_object_from_definition(&c.def, A, Hand);
    let sk = g.object(s).unwrap().stable_id;
    fund(&mut g, "4b");
    d.ts = vec![O(x)];
    d.pick = vec![y];
    let a = action(&g, s);
    act(&mut g, A, a, &mut d).unwrap();
    assert!(!g.battlefield.contains(&y));
    if c.id == 53301 {
        assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
    }
    resolve(&mut g);
    assert!(g.exile.contains(&g.find_object_by_stable_id(sk).unwrap()));
    assert!(g.player(A).unwrap().graveyard.contains(&x));
    drain(&mut g, &mut d);
    g.next_turn();
    g.next_turn();
    step(&mut g, Step::Upkeep);
    resolve(&mut g);
    assert_eq!(
        g.battlefield
            .iter()
            .filter(|&&id| g.current_is_creature(id))
            .count(),
        if c.id == 53303 { 1 } else { 2 }
    );
}
fn spells(c: &Case) {
    for flag in [false, true] {
        let mut g = game();
        let mut d = Plan::default();
        match c.id {
            52979 => {
                for land in [false, true] {
                    let mut h = game();
                    let x = place(&mut h, "Forest", A, Library);
                    let y = place(&mut h, "Grizzly Bears", A, Library);
                    for _ in 0..2 {
                        place(&mut h, "Opt", A, Library);
                    }
                    d.pick = vec![h.new_object_id()];
                    if land {
                        d.pick.push(x);
                    }
                    if flag {
                        d.pick.push(y);
                    }
                    spell(&mut h, c, vec![]);
                    pop(&mut h, &mut d);
                    assert_eq!(hand(&h, A), flag as usize + land as usize);
                    assert_eq!(h.player(A).unwrap().graveyard.len(), 5 - hand(&h, A));
                }
            }
            53001 => {
                let s = put(&mut g, c);
                let x = place(&mut g, "Sol Ring", A, BF);
                if flag {
                    g.tap(x);
                }
                d.ts = vec![O(x)];
                let a = action(&g, s);
                act(&mut g, A, a, &mut d).unwrap();
                assert_eq!(g.stack[0].targets, d.ts);
                resolve(&mut g);
                assert!(g.is_tapped(x));
            }
            53059 => {
                let x = place(&mut g, "Grizzly Bears", A, GY);
                let y = place(&mut g, "Sol Ring", A, GY);
                d.m = if flag { vec![0, 1] } else { vec![1] };
                d.ts = if flag { vec![O(x), O(y)] } else { vec![O(y)] };
                let id = g.create_object_from_definition(&c.def, A, Hand);
                fund(&mut g, "2w");
                let a = action(&g, id);
                act(&mut g, A, a, &mut d).unwrap();
                assert_eq!(g.stack[0].chosen_modes, Some(d.m.clone()));
                assert_eq!(g.stack[0].targets, d.ts);
                resolve(&mut g);
                assert_eq!(hand(&g, A), d.ts.len());
            }
            53064 | 53065 => {
                if flag {
                    place(&mut g, "Vilis, Broker of Blood", B, BF);
                }
                spell(&mut g, c, vec![P(B)]);
                d.no = true;
                pop(&mut g, &mut d);
                assert_eq!(g.player(B).unwrap().life, 10);
                assert!(g.stack.is_empty());
                assert_eq!(drain(&mut g, &mut d), if flag { 2 } else { 0 });
            }
            53170 => {
                let x = creature(&mut g, "Target", 1, 1);
                spell(&mut g, c, vec![O(x)]);
                if flag {
                    g.move_object_by_effect(x, Exile).unwrap();
                }
                resolve(&mut g);
                let ts = tokens(&g);
                assert_eq!(ts.len(), usize::from(!flag));
                if !flag {
                    assert!(g.object_has_ability(x, &StaticAbility::indestructible()));
                    assert!(!g.object_has_ability(ts[0], &StaticAbility::indestructible()));
                }
            }
            53179 | 53245 => {
                fill(&mut g);
                spell(&mut g, c, vec![]);
                let x = creature(&mut g, "Late", 1, 1);
                d.no = !flag;
                d.pick = vec![x];
                pop(&mut g, &mut d);
                assert_eq!(g.battlefield.contains(&x), !flag);
                if c.id == 53179 {
                    assert_eq!(g.player(A).unwrap().life, 20 + 2 * flag as i32);
                } else {
                    assert_eq!(hand(&g, A), flag as usize);
                }
            }
            53181 => {
                let active = if flag { B } else { A };
                g.turn.active_player = active;
                for p in [A, B] {
                    for _ in 0..2 {
                        g.create_object_from_definition(
                            &CardDefinitionBuilder::new(CardId::new(), "Gold")
                                .card_types(vec![CardType::Artifact])
                                .color_indicator(ColorSet::RED.union(ColorSet::BLUE))
                                .build(),
                            p,
                            BF,
                        );
                    }
                }
                spell(&mut g, c, vec![]);
                pop(&mut g, &mut d);
                assert_eq!(d.seats, vec![(active, 4), (if flag { A } else { B }, 4)]);
                assert_eq!(g.battlefield.len(), 2);
            }
            53209 | 53210 => {
                let x = place(&mut g, "Grizzly Bears", B, Stack);
                g.push_to_stack(StackEntry::new(x, B));
                let target = c.id == 53209 || flag;
                let s = spell(&mut g, c, if target { vec![O(x)] } else { vec![] });
                g.object_mut(s)
                    .unwrap()
                    .mana_spent_to_cast
                    .add(ManaSymbol::White, 1);
                if c.id == 53209 || !target {
                    g.object_mut(s)
                        .unwrap()
                        .mana_spent_to_cast
                        .add(ManaSymbol::Blue, 1);
                }
                if c.id == 53209 && flag {
                    let id = place(&mut g, "Counterspell", A, Stack);
                    g.push_to_stack(StackEntry::new(id, A).with_targets(vec![O(x)]));
                    resolve(&mut g);
                }
                resolve(&mut g);
                assert_eq!(tokens(&g).len(), if c.id == 53209 && flag { 0 } else { 2 });
                assert_eq!(g.stack.len(), usize::from(c.id == 53210));
            }
            53218 => {
                fill(&mut g);
                let x = creature(&mut g, "Body", 1, 1);
                spell(&mut g, c, if flag { vec![O(x)] } else { vec![] });
                resolve(&mut g);
                assert_eq!(hand(&g, A), 1);
                assert_eq!(g.is_tapped(x), flag);
            }
            53228 => {
                let s = put(&mut g, c);
                g.add_counters(s, CounterType::Night, if flag { 8 } else { 6 })
                    .unwrap();
                assert_eq!(drain(&mut g, &mut d), 0);
                assert_eq!(tokens(&g).len(), 0);
                step(&mut g, Step::Upkeep);
                resolve(&mut g);
                assert_eq!(tokens(&g).len(), if flag { 8 } else { 0 });
                assert_eq!(
                    g.counter_count(s, CounterType::Night),
                    if flag { 0 } else { 7 }
                );
            }
            53257 => {
                let x = place(
                    &mut g,
                    if flag {
                        "Elvish Visionary"
                    } else {
                        "Triskelion"
                    },
                    A,
                    Stack,
                );
                g.push_to_stack(StackEntry::new(x, A));
                resolve(&mut g);
                drain(&mut g, &mut d);
                let s = g.create_object_from_definition(&c.faces[0], A, Stack);
                let r = requirements(
                    &g,
                    c.faces[0].spell_effect.as_ref().unwrap(),
                    A,
                    Some(s),
                    None,
                );
                assert_eq!(r[0].legal_targets.len(), flag as usize);
                if !flag {
                    assert_eq!(g.counter_count(g.battlefield[0], Plus), 3);
                }
            }
            _ => unreachable!(),
        }
    }
}
fn combat(c: &Case) {
    let mut outcomes = vec![];
    for flag in [false, true] {
        let mut g = game();
        let mut d = Plan::default();
        match c.id {
            52980 => {
                let s = put(&mut g, c);
                let x = creature(&mut g, "Other", 2, 4);
                attack(&mut g, &[s, x]);
                if flag {
                    change(&mut g, s, Modification::ChangeController(B));
                }
                g.turn.step = Some(Step::DeclareBlockers);
                let co = g.combat.clone().unwrap();
                assert_eq!(
                    ironsmith::combat_state::declare_blockers(&g, &mut co.clone(), vec![]).is_err(),
                    flag
                );
                if flag {
                    ironsmith::combat_state::declare_blockers(&g, &mut co.clone(), vec![(s, x)])
                        .unwrap();
                }
            }
            53049 | 53214 => {
                if c.id == 53049 {
                    put(&mut g, c);
                } else {
                    spell(&mut g, c, vec![]);
                    resolve(&mut g);
                }
                if flag {
                    let id = place(&mut g, "Lightning Bolt", A, Stack);
                    g.push_to_stack(StackEntry::new(id, A).with_targets(vec![P(B)]));
                    resolve(&mut g);
                } else {
                    let id = place(&mut g, "Prodigal Pyromancer", A, BF);
                    activate(&mut g, id, vec![P(B)]);
                    resolve(&mut g);
                }
                assert_eq!(
                    g.player(B).unwrap().life,
                    match (c.id, flag) {
                        (53049, true) => 16,
                        (53214, true) => 20,
                        _ => 19,
                    }
                );
            }
            53054 => {
                place(&mut g, "Furnace of Rath", A, BF);
                let id = spell(&mut g, c, vec![P(B)]);
                let r = requirements(&g, c.def.spell_effect.as_ref().unwrap(), A, Some(id), None);
                let e = &mut g.stack[0];
                e.target_assignments = build_target_assignments(&r, &[P(B)], 0).unwrap();
                e.target_distributions.push(TargetDistribution {
                    spec: r[0].spec.clone(),
                    range: 0..1,
                    allocations: vec![(P(B), 5)],
                });
                resolve(&mut g);
                let x = place(&mut g, "Lightning Bolt", A, Stack);
                g.push_to_stack(StackEntry::new(x, A).with_targets(vec![P(B)]));
                d.last = flag;
                pop(&mut g, &mut d);
                assert!(d.opts.contains(&B));
                assert!([19, 20].contains(&g.player(B).unwrap().life));
                outcomes.push(g.player(B).unwrap().life);
            }
            53055 => {
                let x = creature(&mut g, "Attacker", 0, 10);
                let blocks = [false, true].map(|linked| {
                    let mut b = CardDefinitionBuilder::new(
                        CardId::new(),
                        if linked { "Lifelink" } else { "Plain" },
                    )
                    .card_types(vec![CardType::Creature])
                    .power_toughness(PowerToughness::fixed(3, 3));
                    if linked {
                        b = b.lifelink();
                    }
                    BlockerDeclaration {
                        blocker: g.create_object_from_definition(&b.build(), B, BF),
                        blocking: x,
                    }
                });
                let id = spell(&mut g, c, vec![O(x)]);
                let r = requirements(&g, c.def.spell_effect.as_ref().unwrap(), A, Some(id), None);
                let e = &mut g.stack[0];
                e.target_assignments = build_target_assignments(&r, &[O(x)], 0).unwrap();
                e.target_distributions.push(TargetDistribution {
                    spec: r[0].spec.clone(),
                    range: 0..1,
                    allocations: vec![(O(x), 5)],
                });
                resolve(&mut g);
                attack(&mut g, &[x]);
                g.turn.step = Some(Step::DeclareBlockers);
                let mut co = g.combat.take().unwrap();
                apply_multiplayer_blocker_declarations(
                    &mut g,
                    &mut co,
                    &mut TriggerQueue::new(),
                    &blocks,
                )
                .unwrap();
                g.combat = Some(co.clone());
                g.turn.step = Some(Step::CombatDamage);
                d.last = flag;
                ironsmith::execute_combat_damage_step_with_dm(&mut g, &co, false, &mut d);
                assert_eq!(g.damage_on(x), 1);
                outcomes.push(g.player(B).unwrap().life);
                assert!(
                    d.opts.contains(&A) || d.seats.iter().any(|&(p, _)| p == A),
                    "attacker controller chooses which damage to prevent"
                );
            }
            53274 | 53275 | 53298 => {
                fill(&mut g);
                let soldier = c.id == 53298;
                let s = put(&mut g, c);
                let x = g.create_object_from_definition(
                    &CardDefinitionBuilder::new(CardId::new(), "Attacker")
                        .card_types(vec![CardType::Creature])
                        .subtypes(vec![Subtype::Soldier])
                        .power_toughness(PowerToughness::fixed(
                            1,
                            if c.id == 53274 { 2 } else { 8 },
                        ))
                        .build(),
                    A,
                    BF,
                );
                if !soldier {
                    activate(&mut g, s, vec![O(x)]);
                    d.no = true;
                    pop(&mut g, &mut d);
                }
                let n = if flag && !soldier { 2 } else { 1 };
                let blockers = (0..n)
                    .map(|_| BlockerDeclaration {
                        blocker: place(&mut g, "Grizzly Bears", B, BF),
                        blocking: x,
                    })
                    .collect::<Vec<_>>();
                attack(&mut g, &[x]);
                g.turn.step = Some(Step::DeclareBlockers);
                let mut co = g.combat.take().unwrap();
                apply_multiplayer_blocker_declarations(
                    &mut g,
                    &mut co,
                    &mut TriggerQueue::new(),
                    &blockers,
                )
                .unwrap();
                g.combat = Some(co.clone());
                if soldier && flag {
                    g.move_object_by_effect(s, Exile).unwrap();
                }
                g.turn.step = Some(Step::CombatDamage);
                let ev = ironsmith::execute_combat_damage_step(&mut g, &co, false);
                if soldier {
                    assert_eq!(g.damage_on(x), if flag { 2 } else { 0 });
                } else {
                    let mut q = TriggerQueue::new();
                    ironsmith::queue_combat_damage_triggers(&mut g, &ev, &mut q);
                    check_and_apply_sbas(&mut g, &mut q).unwrap();
                    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                    assert_eq!(stack(&mut g, &mut q, &mut d), 1);
                    assert_eq!(g.battlefield.contains(&x), c.id != 53274);
                    resolve(&mut g);
                    assert_eq!(hand(&g, A), n * 2);
                    assert_eq!(g.player(A).unwrap().life, 20 - 2 * n as i32);
                }
            }
            _ => unreachable!(),
        }
    }
    if matches!(c.id, 53054 | 53055) {
        assert_eq!(outcomes.len(), 2);
        assert_ne!(outcomes[0], outcomes[1]);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "arrival" => arrival(c),
        "copy" => copy(c),
        "death" => death(c),
        "attachments" => attachments(c),
        "rescue" => rescue(c),
        "spells" => spells(c),
        "combat" => combat(c),
        _ => unreachable!(),
    }
}
