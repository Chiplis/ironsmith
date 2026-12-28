//! Shrine count timing, legendary and historic checks, and permanent-card selection.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    CombatState, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, StackEntry,
    StaticAbility, Step, Subtype, Supertype, Target, TriggerQueue, Until,
    apply_attacker_declarations, compute_legal_actions,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
        validate_stack_entry_targets,
    },
    ids::StableId,
    object::AttachmentTarget::Object,
    resolution::ResolutionProgram as Program,
    rules::state_based::{apply_legend_rule_choice as keep, get_legend_rule_specs as specs},
};
fn fixture(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(',',"").replace(' ',"-"),"faces":[n]}))
        .remove(0)
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn trigger(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn ability(d: &CardDefinition, index: usize) -> Program {
    d.abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Triggered(t) => Some(t.effects.clone()),
            AbilityKind::Activated(t) => Some(t.effects.clone()),
            _ => None,
        })
        .nth(index)
        .unwrap()
}
fn aim(g: &mut GameState, mut entry: StackEntry, p: &Program, targets: Vec<Target>) {
    let req = requirements(
        g,
        p,
        entry.controller,
        Some(entry.object_id),
        entry.chosen_modes.as_deref(),
    );
    entry.target_assignments = build_target_assignments(&req, &targets, 0).unwrap();
    entry.targets = targets;
    g.push_to_stack(entry);
    assert!(
        !validate_stack_entry_targets(g, g.stack.last().unwrap())
            .unwrap()
            .2
    );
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
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn key(g: &GameState, id: ObjectId) -> StableId {
    g.object(id).unwrap().stable_id
}
fn now(g: &GameState, s: StableId) -> ObjectId {
    g.find_object_by_stable_id(s).unwrap()
}
fn put(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, Zone::Battlefield)
}
fn spell(g: &mut GameState, d: &CardDefinition, ts: Vec<Target>) {
    let x = g.create_object_from_definition(d, A, Zone::Stack);
    let e = StackEntry::new(x, A);
    if ts.is_empty() {
        g.push_to_stack(e)
    } else {
        aim(g, e, d.spell_effect.as_ref().unwrap(), ts)
    }
    resolve(g)
}
fn use_ability(g: &mut GameState, c: &Case, x: ObjectId, i: usize, ts: Vec<Target>) {
    let p = ability(&c.def, i);
    let e = StackEntry::ability(x, A, p.clone());
    if ts.is_empty() {
        g.push_to_stack(e)
    } else {
        aim(g, e, &p, ts)
    }
}
fn card(types: &[Subtype]) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Artifact, Creature])
        .subtypes(types.to_vec())
        .power_toughness(PowerToughness::fixed(2, 6))
        .build()
}
fn unit(g: &mut GameState, types: &[Subtype]) -> ObjectId {
    put(g, &card(types))
}
fn has(g: &GameState, x: ObjectId, t: Subtype) -> bool {
    g.current_has_subtype(x, t)
}
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, A, Zone::Stack);
    let k = key(g, x);
    g.push_to_stack(StackEntry::new(x, A));
    resolve(g);
    g.refresh_continuous_state().unwrap();
    let x = now(g, k);
    assert!(g.battlefield.contains(&x));
    x
}
fn sba(g: &mut GameState) {
    ironsmith::game_loop::check_and_apply_sbas_with(g, &mut TriggerQueue::new(), &mut First)
        .unwrap();
    g.refresh_continuous_state().unwrap();
}
fn make(n: &str, types: &[CardType], ts: &[Subtype], legend: bool) -> CardDefinition {
    let mut b = CardDefinitionBuilder::new(CardId::new(), n)
        .card_types(types.to_vec())
        .subtypes(ts.to_vec());
    if legend {
        b = b.supertypes(vec![Supertype::Legendary]);
    }
    if types.contains(&Creature) {
        b = b.power_toughness(PowerToughness::fixed(2, 3));
    }
    if types.contains(&Planeswalker) {
        b = b.loyalty(4);
    }
    b.build()
}
fn legend_body() -> CardDefinition {
    make("Legend", &[Creature], &[], true)
}
fn upkeep(g: &mut GameState, p: PlayerId) -> TriggerQueue {
    g.turn.active_player = p;
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn from(g: &mut GameState, mut q: TriggerQueue, x: ObjectId, n: usize) {
    q.entries.retain(|e| e.source == x);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn cast_action(g: &GameState, s: ObjectId) -> Option<LegalAction> {
    let menu = if g.object(s).unwrap().zone == Zone::Command {
        ironsmith::decision::compute_commander_actions(g, A)
    } else {
        compute_legal_actions(g, A)
    };
    menu.unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==s))
}
const BF: Zone = Zone::Battlefield;
const GY: Zone = Zone::Graveyard;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn use_on(g: &mut GameState, c: &Case, x: ObjectId, i: usize, y: ObjectId) {
    use_ability(g, c, x, i, vec![Target::Object(y)]);
    resolve(g);
    g.refresh_continuous_state().unwrap();
}
fn inert(ts: &[CardType]) -> CardDefinition {
    make("Typed", ts, &[], false)
}
fn stock(g: &mut GameState, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&inert(&[Land]), A, Zone::Library);
    }
}
fn activate(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
}
fn zone(g: &GameState, k: StableId) -> Zone {
    g.object(now(g, k)).unwrap().zone
}
fn step(g: &mut GameState, x: ObjectId) {
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    from(g, q, x, 1);
}
struct Decline;
impl DecisionMaker for Decline {
    fn decide_boolean(
        &mut self,
        _: &GameState,
        _: &ironsmith::decisions::context::BooleanContext,
    ) -> bool {
        false
    }
}
fn decline(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Decline)
        .unwrap()
        .expect_complete();
}
fn shrine(c: &Case) {
    for count in [1u32, 3] {
        let mut g = game();
        let x = put(&mut g, &c.def);
        let d = make("Other", &[Enchantment], &[Subtype::Shrine], false);
        g.create_object_from_definition(&d, B, BF);
        put(&mut g, &inert(&[Enchantment]));
        for _ in 1..count {
            put(&mut g, &d);
        }
        match c.id {
            55947 => {
                let t = unit(&mut g, &[]);
                use_on(&mut g, c, x, 0, t);
                assert_eq!(g.damage_on(t), count);
            }
            55953 => {
                let t = unit(&mut g, &[]);
                fund(&mut g, &format!("{}w", 4 - count));
                assert!(activate(&g, x).is_none());
                fund(&mut g, "1");
                let a = activate(&g, x).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                resolve(&mut g);
                assert!(g.is_tapped(t));
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            }
            _ => {
                stock(&mut g, 6);
                g.create_object_from_definition(&inert(&[Artifact]), A, Zone::Hand);
                step(&mut g, x);
                let leaves = matches!(c.id, 55940 | 55950);
                if leaves {
                    g.move_object_by_effect(x, Zone::Exile).unwrap();
                }
                let n = count - u32::from(leaves);
                if c.id == 55940 {
                    let mut h = g.clone();
                    decline(&mut h);
                    assert_eq!(h.player(A).unwrap().hand.len(), 1);
                    assert!(h.player(A).unwrap().graveyard.is_empty());
                }
                resolve(&mut g);
                let p = g.player(A).unwrap();
                match c.id {
                    55939 | 55940 => {
                        assert_eq!(p.library.len(), 6 - n as usize);
                        assert_eq!(p.graveyard.len(), 1);
                        assert_eq!(p.hand.len(), n as usize);
                    }
                    55945 => assert_eq!(p.mana_pool.total(), n),
                    _ => {
                        assert_eq!(p.life, 20 + n as i32);
                        assert_eq!(g.player(B).unwrap().life, 20 - n as i32);
                    }
                }
            }
        }
    }
}
fn shrine_upkeep(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = g.create_object_from_definition(&fixture("Honden of Seeing Winds"), A, Zone::Library);
    let k = key(&g, y);
    let q = upkeep(&mut g, A);
    from(&mut g, q, x, 1);
    resolve(&mut g);
    assert_eq!(zone(&g, k), BF);
    let y = now(&g, k);
    assert!(pending(&mut g).entries.iter().all(|e| e.source != y));
    assert!(g.stack.is_empty());
    g.turn.turn_number += 1;
    stock(&mut g, 3);
    let q = upkeep(&mut g, A);
    from(&mut g, q, y, 1);
    resolve(&mut g);
    assert_eq!(g.player(A).unwrap().hand.len(), 2);
}
fn oath(c: &Case) {
    let mut g = game();
    let a = put(&mut g, &c.def);
    let y = g.create_object_from_definition(&inert(&[Creature]), B, BF);
    let b = enter(&mut g, &c.def);
    assert_eq!(specs(&g).len(), 1);
    let q = pending(&mut g);
    keep(&mut g, a).unwrap();
    assert!(g.battlefield.contains(&a) && !g.battlefield.contains(&b));
    assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
    if c.id == 46125 {
        from(&mut g, q, b, 1);
        resolve(&mut g);
        assert!(!g.battlefield.contains(&y));
    }
}
fn legends(c: &Case) {
    let mut g = game();
    match c.id {
        8034 => {
            put(&mut g, &legend_body());
            put(&mut g, &make("Second Legend", &[Creature], &[], true));
            unit(&mut g, &[]);
            put(&mut g, &make("Ring", &[Artifact], &[], true));
            enter(&mut g, &c.def);
            trigger(&mut g);
            resolve(&mut g);
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&x| has(&g, x, Subtype::Food))
                    .count(),
                3
            );
        }
        26881 => {
            let y = unit(&mut g, &[]);
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            aim(
                &mut g,
                StackEntry::new(s, A),
                c.def.spell_effect.as_ref().unwrap(),
                vec![Target::Object(y)],
            );
            let mut h = g.clone();
            resolve(&mut h);
            assert!(!h.object_has_ability(y, &StaticAbility::trample()));
            change(
                &mut g,
                y,
                Modification::AddSupertypes(vec![Supertype::Legendary]),
            );
            resolve(&mut g);
            assert!(g.object_has_ability(y, &StaticAbility::trample()));
        }
        18797 => {
            let x = put(&mut g, &c.def);
            enter(&mut g, &legend_body());
            let q = pending(&mut g);
            from(&mut g, q, x, 1);
            resolve(&mut g);
            assert_eq!(specs(&g).len(), 1);
            assert_eq!(g.battlefield.len(), 3);
            sba(&mut g);
            assert_eq!(g.battlefield.len(), 2);
        }
        14953 => {
            let x = put(&mut g, &c.def);
            let mut h = g.clone();
            change(
                &mut h,
                x,
                Modification::AddSupertypes(vec![Supertype::Legendary]),
            );
            for (state, n) in [(&mut g, 1), (&mut h, 0)] {
                let q = attack(state, &[x]);
                assert_eq!(q.entries.iter().filter(|e| e.source == x).count(), n);
            }
        }
        1621 => {
            let x = put(&mut g, &c.def);
            let n = g.current_power(x).unwrap();
            put(&mut g, &inert(&[Artifact]));
            put(
                &mut g,
                &make("Saga", &[Enchantment], &[Subtype::Saga], false),
            );
            put(&mut g, &make("Plain", &[Creature], &[], false));
            let q = attack(&mut g, &[x]);
            from(&mut g, q, x, 1);
            let mut h = g.clone();
            resolve(&mut h);
            assert_eq!(h.current_power(x), Some(n));
            fund(&mut g, "8");
            resolve(&mut g);
            assert_eq!(g.current_power(x), Some(n + 3));
        }
        27726 => {
            let t = g.create_object_from_definition(&fixture("Mountain"), B, BF);
            let y = unit(&mut g, &[Subtype::Goblin]);
            let x = put(&mut g, &c.def);
            assert!(g.attach_object_to_target(x, Object(t)));
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.current_power(y), Some(3));
        }
        _ => unreachable!(),
    }
}
fn effect(g: &mut GameState, p: PlayerId, e: Effect) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(src, p, vec![e]));
    resolve(g);
}
fn permanent(c: &Case) {
    for ty in [
        Artifact,
        Creature,
        Planeswalker,
        Land,
        Enchantment,
        Battle,
        Instant,
        Sorcery,
    ] {
        let mut g = game();
        let d = inert(&[ty]);
        let yes = !matches!(ty, Instant | Sorcery);
        let nonland = yes && ty != Land;
        let probe = |g: &mut GameState, z| {
            let t = g.create_object_from_definition(&d, A, z);
            key(g, t)
        };
        match c.id {
            1229 | 1233 => {
                let x = put(&mut g, &c.def);
                let t = unit(&mut g, &[]);
                g.move_object_by_effect(t, Zone::Exile).unwrap();
                stock(&mut g, 1);
                let k = probe(&mut g, Zone::Library);
                g.turn.phase = Phase::Ending;
                g.turn.step = Some(Step::End);
                step(&mut g, x);
                let mut h = g.clone();
                decline(&mut h);
                assert_eq!(h.player(A).unwrap().library.last(), Some(&now(&h, k)));
                resolve(&mut g);
                assert_eq!(zone(&g, k), if yes { BF } else { Zone::Library });
                if !yes {
                    assert_eq!(g.player(A).unwrap().library.first(), Some(&now(&g, k)));
                }
            }
            17571 => {
                let t = g.create_object_from_definition(&inert(&[Creature]), B, BF);
                let y = g.create_object_from_definition(&d, B, Zone::Hand);
                let k = key(&g, y);
                spell(&mut g, &c.def, vec![Target::Object(t)]);
                assert_eq!(zone(&g, k), if yes { BF } else { Zone::Hand });
            }
            44260 => {
                let k = probe(&mut g, GY);
                spell(&mut g, &c.def, vec![]);
                assert_eq!(zone(&g, k), if yes { Zone::Hand } else { GY });
            }
            1299 | 70830 => {
                let x = put(&mut g, &c.def);
                stock(&mut g, if c.id == 1299 { 2 } else { 6 });
                let k = probe(&mut g, Zone::Library);
                use_ability(&mut g, c, x, if c.id == 1299 { 0 } else { 2 }, vec![]);
                resolve(&mut g);
                let expected = if c.id == 1299 {
                    if nonland { Zone::Hand } else { Zone::Library }
                } else if yes {
                    BF
                } else {
                    Zone::Hand
                };
                assert_eq!(zone(&g, k), expected);
            }
            20395 => {
                let x = put(&mut g, &c.def);
                let k = probe(&mut g, GY);
                enter(&mut g, &inert(&[Land]));
                let q = pending(&mut g);
                from(&mut g, q, x, 1);
                if nonland {
                    resolve(&mut g);
                } else {
                    assert!(
                        g.stack.is_empty(),
                        "no nonland permanent target for {ty:?}, stacked targets {:?}",
                        g.stack[0].targets
                    );
                }
                assert_eq!(zone(&g, k), if nonland { Zone::Hand } else { GY });
            }
            66039 => {
                let x = put(&mut g, &c.def);
                let y = g.create_object_from_definition(&d, B, Zone::Hand);
                let k = key(&g, y);
                effect(&mut g, B, Effect::discard(1));
                let q = pending(&mut g);
                from(&mut g, q, x, usize::from(yes));
                if yes {
                    resolve(&mut g);
                    assert_eq!(g.current_controller(now(&g, k)), Some(A));
                }
                assert_eq!(zone(&g, k), if yes { BF } else { GY });
            }
            69353 | 8682 => {
                let x = put(&mut g, &c.def);
                let food = put(&mut g, &make("Meal", &[Artifact], &[Subtype::Food], false));
                for _ in 0..if c.id == 8682 { 2 } else { 1 } {
                    g.create_object_from_definition(&inert(&[Instant]), A, Zone::Library);
                }
                let k = probe(&mut g, Zone::Library);
                let q = if c.id == 8682 {
                    attack(&mut g, &[x])
                } else {
                    fund(&mut g, "1");
                    effect(
                        &mut g,
                        A,
                        Effect::sacrifice(ironsmith::ObjectFilter::artifact(), 1),
                    );
                    assert!(!g.battlefield.contains(&food));
                    pending(&mut g)
                };
                from(&mut g, q, x, 1);
                resolve(&mut g);
                assert_eq!(zone(&g, k) == Zone::Hand, yes);
            }
            57095 => {
                let snow = CardDefinitionBuilder::new(CardId::new(), "Snow")
                    .card_types(vec![ty])
                    .supertypes(vec![Supertype::Snow])
                    .build();
                let t = g.create_object_from_definition(&snow, A, Zone::Library);
                let k = key(&g, t);
                spell(&mut g, &c.def, vec![]);
                assert_eq!(zone(&g, k) == Zone::Hand, yes);
            }
            _ => unreachable!(),
        }
    }
}
fn targets(c: &Case) {
    for ty in [
        Artifact,
        Creature,
        Enchantment,
        Land,
        Planeswalker,
        Battle,
        Instant,
        Sorcery,
    ] {
        let mut g = game();
        let yes = !matches!(ty, Instant | Sorcery);
        let a = if c.id == 51874 {
            make("Fellow", &[Kindred, ty], &[Subtype::Rebel], false)
        } else {
            inert(&[ty])
        };
        let y = g.create_object_from_definition(&a, A, GY);
        let t = Target::Object(y);
        let k = key(&g, y);
        if c.id == 51874 {
            let x = put(&mut g, &c.def);
            let p = ability(&c.def, 0);
            let r = requirements(&g, &p, A, Some(x), None);
            assert_eq!(r[0].legal_targets.contains(&t), yes);
            if yes {
                use_on(&mut g, c, x, 0, y);
                assert_eq!(zone(&g, k), BF);
            }
        } else {
            let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let choices = if c.id == 49380 {
                vec![1, 3, 3, 3]
            } else {
                vec![1, 2, 2]
            };
            let p = c.def.spell_effect.as_ref().unwrap();
            let r = requirements(&g, p, A, Some(x), Some(&choices));
            // An unavailable mode may have no requirements at all.
            assert_eq!(
                r.iter().any(|req| req.legal_targets.contains(&t)),
                yes,
                "{ty:?}"
            );
            if yes {
                aim(
                    &mut g,
                    StackEntry::new(x, A).with_chosen_modes(Some(choices)),
                    p,
                    vec![t],
                );
                resolve(&mut g);
                assert_eq!(zone(&g, k), Zone::Hand);
            }
        }
    }
}
fn modal(c: &Case) {
    for partial in [true, false] {
        let mut g = game();
        let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let y = g.create_object_from_definition(&inert(&[Artifact]), A, GY);
        let z = g.create_object_from_definition(&inert(&[Creature]), A, GY);
        aim(
            &mut g,
            StackEntry::new(x, A).with_chosen_modes(Some(vec![1, 1, 3, 3])),
            c.def.spell_effect.as_ref().unwrap(),
            vec![Target::Object(y), Target::Object(z)],
        );
        g.move_object_by_effect(y, Zone::Exile).unwrap();
        if !partial {
            g.move_object_by_effect(z, Zone::Exile).unwrap();
        }
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().hand.len(), usize::from(partial));
        assert_eq!(g.player(A).unwrap().life, if partial { 28 } else { 20 });
    }
}
fn returners(c: &Case) {
    for existing in [false, true] {
        let mut g = game();
        let x = unit(&mut g, &[]);
        let k = key(&g, x);
        let y = g.create_object_from_definition(&inert(&[Artifact]), A, GY);
        let ky = key(&g, y);
        let z = g.create_object_from_definition(&inert(&[Creature]), B, BF);
        let kz = key(&g, z);
        change(&mut g, z, Modification::ChangeController(A));
        g.move_object_by_effect(z, GY).unwrap();
        let aura = put(&mut g, &fixture("Holy Strength"));
        let ka = key(&g, aura);
        assert!(g.attach_object_to_target(aura, Object(x)));
        g.move_object_by_effect(aura, GY).unwrap();
        g.move_object_by_effect(x, GY).unwrap();
        let host = if existing {
            Some(unit(&mut g, &[]))
        } else {
            None
        };
        let mut keys = vec![];
        for ty in [Artifact, Creature, Enchantment, Land, Planeswalker] {
            if ty == Creature {
                continue;
            }
            let id = put(&mut g, &inert(&[ty]));
            keys.push((ty, key(&g, id)));
            g.move_object_by_effect(id, GY).unwrap();
        }
        if c.id < 26000 {
            spell(&mut g, &c.def, vec![]);
        } else {
            let s = put(&mut g, &c.def);
            fund(&mut g, "4");
            let a = activate(&g, s).unwrap();
            act(&mut g, A, a, &mut First).unwrap();
            resolve(&mut g);
        }
        assert_eq!(zone(&g, k), BF);
        assert_eq!(zone(&g, ky), GY);
        assert_eq!(zone(&g, kz), GY);
        for (ty, k) in keys {
            assert_eq!(
                zone(&g, k),
                if ty == Planeswalker && c.id > 26000 {
                    GY
                } else {
                    BF
                }
            );
        }
        if let Some(h) = host {
            assert_eq!(g.object(now(&g, ka)).unwrap().attached_to, Some(Object(h)));
        } else {
            assert_eq!(zone(&g, ka), GY);
        }
    }
}
fn old(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let x = unit(&mut g, &[]);
        let k = key(&g, x);
        let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(s, A));
        assert!(g.stack[0].targets.is_empty());
        let y = g.create_object_from_definition(&inert(&[Land]), A, Zone::Hand);
        let ky = key(&g, y);
        if alt {
            g.move_object_by_effect(y, GY).unwrap();
        }
        resolve(&mut g);
        assert_eq!(zone(&g, k), GY);
        assert_eq!(
            zone(&g, ky),
            if !alt {
                Zone::Hand
            } else if c.id > 50000 {
                BF
            } else {
                Zone::Hand
            }
        );
    }
}
fn grave(c: &Case) {
    let mut g = game();
    match c.id {
        28260 => {
            let x = put(&mut g, &c.def);
            let n = g.current_power(x).unwrap();
            let y = g.create_object_from_definition(&card(&[]), A, GY);
            use_ability(&mut g, c, x, 0, vec![]);
            g.create_object_from_definition(&inert(&[Instant]), A, GY);
            g.create_object_from_definition(&inert(&[Land]), A, GY);
            resolve(&mut g);
            assert_eq!(g.current_power(x), Some(n + 2));
            g.move_object_by_effect(y, Zone::Exile).unwrap();
            assert_eq!(g.current_power(x), Some(n + 2));
        }
        44261 => {
            let y = g.create_object_from_definition(&inert(&[Land]), A, Zone::Library);
            let k = key(&g, y);
            let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let obj = g.object_mut(x).unwrap();
            for p in [ManaSymbol::Blue, ManaSymbol::Black] {
                obj.mana_spent_to_cast.add(p, 1);
            }
            g.push_to_stack(StackEntry::new(x, A));
            resolve(&mut g);
            assert_eq!(zone(&g, k), Zone::Hand);
        }
        24466 => {
            for _ in 0..4 {
                unit(&mut g, &[]);
            }
            spell(&mut g, &c.def, vec![]);
            assert_eq!(g.battlefield.len(), 1);
            assert_eq!(g.player(A).unwrap().hand.len(), 3);
        }
        65522 => {
            let x = put(&mut g, &c.def);
            stock(&mut g, 3);
            use_ability(&mut g, c, x, 0, vec![]);
            assert!(g.stack[0].targets.is_empty());
            resolve(&mut g);
            assert_eq!(g.battlefield.len(), 2);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
        }
        67597 | 67595 => {
            let x = put(&mut g, &c.def);
            let a = unit(&mut g, &[Subtype::Dragon]);
            let b = unit(&mut g, &[Subtype::Dragon]);
            for _ in 0..2 {
                g.create_object_from_definition(&fixture("Goblin Guide"), A, Zone::Library);
            }
            let q = attack(&mut g, &[a, b]);
            from(&mut g, q, x, 1);
            resolve(&mut g);
            assert_eq!(g.battlefield.len(), 4);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(g.combat.as_ref().unwrap().attackers.len(), 2);
            assert!(pending(&mut g).entries.is_empty());
        }
        _ => unreachable!(),
    }
}
fn historic(c: &Case) {
    let mut g = game();
    let defs = [
        inert(&[Artifact]),
        legend_body(),
        make("Saga", &[Enchantment], &[Subtype::Saga], false),
        make("Double", &[Artifact], &[], true),
    ];
    match c.id {
        30092 => {
            let x = put(&mut g, &c.def);
            let ids = defs.map(|d| g.create_object_from_definition(&d, A, GY));
            g.refresh_continuous_state().unwrap();
            g.mark_damage(x, 12);
            sba(&mut g);
            assert!(g.battlefield.contains(&x));
            g.move_object_by_effect(ids[0], Zone::Exile).unwrap();
            sba(&mut g);
            assert!(!g.battlefield.contains(&x));
        }
        19872 => {
            for i in 0..4 {
                let mut g = game();
                let x = put(&mut g, &c.def);
                let d = CardDefinitionBuilder::new(CardId::new(), "Spell")
                    .card_types(vec![if i == 0 { Artifact } else { Enchantment }])
                    .supertypes(if i == 1 {
                        vec![Supertype::Legendary]
                    } else {
                        vec![]
                    })
                    .subtypes(if i == 2 { vec![Subtype::Saga] } else { vec![] })
                    .mana_cost(ManaCost::from_generic(1))
                    .build();
                let s = g.create_object_from_definition(&d, A, Zone::Hand);
                fund(&mut g, "1");
                let a = cast_action(&g, s).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                if i != 3 {
                    resolve(&mut g);
                }
                assert_eq!(g.stack.len(), 1);
                assert_eq!(g.counter_count(x, PLUS), u32::from(i != 3));
            }
        }
        66623 => {
            let cost = c.def.card.mana_value();
            for d in defs {
                g.create_object_from_definition(&d, A, GY);
            }
            let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, &(cost - 5).to_string());
            assert!(cast_action(&g, s).is_none());
            fund(&mut g, "1");
            let a = cast_action(&g, s).unwrap();
            act(&mut g, A, a, &mut First).unwrap();
            let id = g.stack[0].object_id;
            assert_eq!(
                g.object(id)
                    .unwrap()
                    .mana_cost
                    .as_ref()
                    .unwrap()
                    .mana_value(),
                cost
            );
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
        _ => unreachable!(),
    }
}
fn discard(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    g.turn.active_player = B;
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Draw);
    g.add_counters(x, CounterType::Charge, 2).unwrap();
    let y = g.create_object_from_definition(&inert(&[Creature]), B, Zone::Library);
    let k = key(&g, y);
    effect(&mut g, B, Effect::draw(1));
    assert_eq!(zone(&g, k), Zone::Hand);
    if c.id == 58797 {
        let s = g.create_object_from_definition(&fixture("Lightning Bolt"), B, Zone::Stack);
        let p = g
            .object(s)
            .unwrap()
            .spell_effect
            .as_deref()
            .unwrap()
            .clone();
        aim(&mut g, StackEntry::new(s, B), &p, vec![Target::Player(A)]);
    }
    g.turn.priority_player = Some(A);
    fund(&mut g, "4");
    assert!(activate(&g, x).is_some());
    use_ability(&mut g, c, x, 1, vec![Target::Player(B)]);
    g.move_object_by_effect(x, GY).unwrap();
    resolve(&mut g);
    assert_eq!(zone(&g, k), GY);
    if c.id == 58797 {
        assert_eq!(g.stack.len(), 1);
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().life, 17);
    }
}
fn copied(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    use_ability(&mut g, c, x, 2, vec![]);
    resolve(&mut g);
    assert_eq!(g.battlefield.len(), 3);
    assert!(specs(&g).is_empty());
    sba(&mut g);
    assert_eq!(g.battlefield.len(), 3);
    for &y in g.battlefield.iter() {
        assert_eq!(g.current_has_supertype(y, Supertype::Legendary), x == y);
        assert_eq!(g.current_name(y), g.current_name(x));
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "shrine" => shrine(c),
        "shrine_upkeep" => shrine_upkeep(c),
        "oath" => oath(c),
        "legends" => legends(c),
        "permanent" => permanent(c),
        "targets" => targets(c),
        "modal" => modal(c),
        "returners" => returners(c),
        "old" => old(c),
        "grave" => grave(c),
        "historic" => historic(c),
        "discard" => discard(c),
        "copied" => copied(c),
        _ => unreachable!(),
    }
}
