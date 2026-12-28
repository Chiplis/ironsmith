//! Distinguish attacking a player from attacking their permanent, and a
//! creature's own requirements from a requirement imposed on its controller.
use super::myriad::act;
use super::*;
use ironsmith::{
    AttackTarget as At, AttackerDeclaration, CardType as T, ChooseSpec, CombatState, DecisionMaker,
    Effect, EffectContext, EffectExecutor, LegalAction, ObjectFilter, StackEntry,
    StaticAbility as S, Step, Subtype, Target, TriggerQueue, Until,
    combat_state::{declare_attackers, declare_blockers, get_attack_target, is_attacking},
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::TargetsContext,
    effects::{GoadEffect, MoveToZoneEffect},
    game_loop::{
        apply_attacker_declarations_with_dm, generate_and_queue_step_triggers,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    rules::state_based::apply_state_based_actions_with,
    triggers::Trigger,
};
const C: PlayerId = PlayerId(2);
const P: CounterType = CounterType::PlusOnePlusOne;
fn table(n: usize) -> GameState {
    let mut g = GameState::new((0..n).map(|i| format!("Player {i}")).collect(), 40);
    g.turn.active_player = A;
    g.turn.turn_number = 2;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn named(name: &str, route: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn place(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Zone::Battlefield);
    g.remove_summoning_sickness(x);
    x
}
fn marker(g: &mut GameState, p: PlayerId, t: T) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Marker")
        .card_types(vec![t])
        .build();
    place(g, &d, p)
}
fn body(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Fighter")
        .card_types(vec![T::Creature])
        .subtypes(vec![Subtype::Goblin])
        .power_toughness(PowerToughness::fixed(4, 5))
        .build();
    place(g, &d, p)
}
// A new creature should enter via an effect so the normal zone transition
// and restriction caches run. Haste makes it eligible in this combat.
fn late_attacker(g: &mut GameState) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Arriving fighter")
        .card_types(vec![T::Creature])
        .power_toughness(PowerToughness::fixed(3, 3))
        .haste()
        .build();
    let x = g.create_object_from_definition(&d, A, Zone::Hand);
    let key = g.object(x).unwrap().stable_id;
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        src,
        A,
        vec![Effect::new(MoveToZoneEffect::new(
            ChooseSpec::SpecificObject(x),
            Zone::Battlefield,
            false,
        ))],
    ));
    resolve(g);
    g.find_object_by_stable_id(key).unwrap()
}
fn pw(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Walker")
        .card_types(vec![T::Planeswalker])
        .loyalty(7)
        .build();
    let x = place(g, &d, p);
    g.add_counters(x, CounterType::Loyalty, 7);
    x
}
fn give(g: &mut GameState, id: ObjectId, s: S) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            src,
            A,
            EffectTarget::Specific(id),
            Modification::AddAbility(s),
        )
        .until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, targets: Vec<Target>) {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, p).with_targets(targets));
    resolve(g);
}
fn stack(g: &mut GameState, mut q: TriggerQueue, id: ObjectId) -> usize {
    q.entries.retain(|e| e.source == id);
    let n = q.entries.len();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    n
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn etb(g: &mut GameState, c: &Case, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(&c.def, p, Zone::Hand);
    let stable = g.object(x).unwrap().stable_id;
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        src,
        p,
        vec![Effect::new(MoveToZoneEffect::new(
            ChooseSpec::SpecificObject(x),
            Zone::Battlefield,
            false,
        ))],
    ));
    resolve(g);
    let id = g.find_object_by_stable_id(stable).unwrap();
    let q = drain(g);
    assert_eq!(stack(g, q, id), 1);
    id
}
fn begin(g: &mut GameState, src: ObjectId, end: bool) {
    if end {
        g.turn.phase = Phase::Ending;
        g.turn.step = Some(Step::End);
    } else {
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::BeginCombat);
        g.mark_combat_phase_started();
        g.combat = Some(CombatState::default());
    }
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    assert_eq!(stack(g, q, src), 1);
    resolve(g);
}
fn ready(g: &mut GameState) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.refresh_continuous_state().unwrap();
}
fn legal(g: &GameState, ds: &[(ObjectId, At)]) -> bool {
    let mut h = g.clone();
    ready(&mut h);
    declare_attackers(&mut h, &mut CombatState::default(), ds.to_vec()).is_ok()
}
fn may(g: &GameState, x: ObjectId, t: At) -> bool {
    legal(g, &[(x, t)])
}
fn attack(g: &mut GameState, ds: &[(ObjectId, At)]) -> TriggerQueue {
    ready(g);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = ds
        .iter()
        .map(|(x, t)| AttackerDeclaration {
            creature: *x,
            target: t.clone(),
        })
        .collect::<Vec<_>>();
    apply_attacker_declarations_with_dm(g, &mut combat, &mut q, &ds, &mut First).unwrap();
    g.combat = Some(combat);
    q
}
fn damage(g: &mut GameState) -> TriggerQueue {
    let state = g.combat.clone().unwrap();
    let e = ironsmith::execute_combat_damage_step(g, &state, false);
    let mut q = TriggerQueue::new();
    ironsmith::queue_combat_damage_triggers(g, &e, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn goad(g: &mut GameState, x: ObjectId, p: PlayerId) {
    let mut ctx = EffectContext::new_default(g.new_object_id(), p);
    GoadEffect::new(ChooseSpec::SpecificObject(x))
        .execute(g, &mut ctx)
        .unwrap();
    assert!(g.is_goaded(x));
}
fn exempt(g: &GameState, x: ObjectId, p: PlayerId) {
    for i in 0..3 {
        let mut h = g.clone();
        match i {
            0 => h.tap(x),
            1 => h.set_summoning_sick(x),
            _ => give(&mut h, x, S::cant_attack()),
        }
        assert!(legal(&h, &[]));
        assert!(!may(&h, x, At::Player(p)));
    }
}
fn escape(g: &mut GameState, p: PlayerId) {
    spell(
        g,
        &named("Chronomantic Escape", "chronomantic-escape"),
        p,
        vec![],
    );
}
fn random(c: &Case) {
    let mut g = table(3);
    let x = place(&mut g, &c.def, A);
    // Begin the Hellkite tests after a combat in which it attacked B.
    // This isolates the rule under test from the empty-history case,
    // which 66161 probes separately after a combat with no attackers.
    let hellkite = matches!(c.id, 66160..=66164);
    if hellkite {
        g.mark_combat_phase_started();
        attack(&mut g, &[(x, At::Player(B))]);
        g.cleanup_effects_end_of_combat();
        g.combat = None;
        g.untap(x);
    }
    if c.id == 66162 {
        escape(&mut g, C);
    }
    let walkers = [pw(&mut g, B), pw(&mut g, C)];
    begin(&mut g, x, false);
    if c.id == 66162 {
        assert!(!g.is_tapped(x) && legal(&g, &[]));
        assert!(may(&g, x, At::Planeswalker(walkers[1])));
        return;
    }
    let chosen = |g: &GameState| {
        let destinations = [B, C]
            .into_iter()
            .filter(|&p| may(g, x, At::Player(p)))
            .collect::<Vec<_>>();
        assert_eq!(destinations.len(), 1);
        assert!(!legal(g, &[]));
        destinations[0]
    };
    let p = chosen(&g);
    if hellkite {
        assert_eq!(p, C);
    }
    let other = if p == B { C } else { B };
    for w in walkers {
        assert!(!may(&g, x, At::Planeswalker(w)));
    }
    match c.id {
        52265 | 55093 | 66160 | 71781 => {
            escape(&mut g, p);
            assert!(legal(&g, &[]));
            assert!(may(&g, x, At::Player(other)));
            assert!(may(&g, x, At::Planeswalker(walkers[usize::from(p == C)])));
        }
        52266 | 55094 | 71783 | 66161 => {
            g.tap(x);
            assert!(legal(&g, &[]));
            if hellkite {
                attack(&mut g, &[]);
            }
            g.cleanup_effects_end_of_combat();
            g.combat = None;
            g.untap(x);
            assert!(legal(&g, &[]));
            begin(&mut g, x, false);
            chosen(&g);
        }
        52267 | 55095 | 71784 => exempt(&g, x, p),
        37153 => {
            goad(&mut g, x, p);
            assert!(!legal(&g, &[]));
            for d in [p, other] {
                assert!(may(&g, x, At::Player(d)));
            }
        }
        71782 => assert!(g.current_has_static_ability_id(
            x,
            ironsmith::static_abilities::StaticAbilityId::Indestructible
        )),
        66163 => {
            let spell =
                g.create_object_from_definition(&named("Unsummon", "unsummon"), p, Zone::Hand);
            g.player_mut(p).unwrap().mana_pool.blue = 1;
            g.turn.priority_player = Some(p);
            assert!(
                ironsmith::compute_legal_actions(&g, p)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==spell))
            );
        }
        _ => {}
    }
}
struct Targets(Vec<Target>);
impl DecisionMaker for Targets {
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        // A priority prompt can ask for one slot, or combine multiple slots
        // in the order of the requirements. Match the requested recipients to
        // that order. Each of these abilities has one target per requirement.
        let chosen = c
            .requirements
            .iter()
            .map(|r| {
                let matches = self
                    .0
                    .iter()
                    .copied()
                    .filter(|t| r.legal_targets.contains(t))
                    .collect::<Vec<_>>();
                assert_eq!(matches.len(), 1, "intended target missing from {r:?}");
                matches[0]
            })
            .collect::<Vec<_>>();
        if self.0.len() == 2 {
            assert!(
                !c.requirements
                    .iter()
                    .any(|r| r.legal_targets.contains(&Target::Player(B)))
            );
        }
        chosen
    }
}
fn activate(g: &mut GameState, p: PlayerId, id: ObjectId, ts: Vec<Target>) {
    g.turn.priority_player = Some(p);
    let a = ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
        .unwrap();
    act(g, p, a, &mut Targets(ts)).unwrap();
}
fn siren(c: &Case) {
    let mut g = table(3);
    let x = body(&mut g, A);
    let src = place(&mut g, &c.def, B);
    let mut ts = vec![Target::Object(x)];
    let p = if c.name == "Dulcet Sirens" {
        g.player_mut(B).unwrap().mana_pool.blue = 1;
        ts.push(Target::Player(C));
        C
    } else {
        B
    };
    let w = pw(&mut g, p);
    activate(&mut g, B, src, ts.clone());
    let e = g.stack.last().unwrap();
    assert_eq!(e.targets.len(), ts.len());
    assert!(ts.iter().all(|t| e.targets.contains(t)));
    if c.id == 18881 {
        let mut h = g.clone();
        // An opponent can remain attackable after becoming an illegal target.
        place(
            &mut h,
            &named("Leyline of Sanctity", "leyline-of-sanctity"),
            C,
        );
        h.refresh_continuous_state().unwrap();
        resolve(&mut h);
        assert!(legal(&h, &[]) && may(&h, x, At::Player(C)) && may(&h, x, At::Player(B)));
        g.move_object_by_effect(x, Zone::Exile).unwrap();
        resolve(&mut g);
        assert!(legal(&g, &[]));
        return;
    }
    resolve(&mut g);
    assert!(!legal(&g, &[]));
    assert!(may(&g, x, At::Player(p)));
    assert!(!may(&g, x, At::Planeswalker(w)));
    assert!(!may(&g, x, At::Player(if p == C { B } else { C })));
    if matches!(c.id, 1710 | 18883) {
        exempt(&g, x, p);
    }
    if c.id == 18882 {
        escape(&mut g, C);
        assert!(legal(&g, &[]) && may(&g, x, At::Player(B)) && may(&g, x, At::Planeswalker(w)));
    }
}
fn tax(c: &Case) {
    let mut g = game();
    let x = if c.id == 51057 {
        place(&mut g, &c.def, A)
    } else {
        body(&mut g, A)
    };
    give(&mut g, x, S::must_attack());
    if c.id != 51057 {
        assert!(!legal(&g, &[]));
    }
    match c.id {
        51057 => {}
        24702 => {
            etb(&mut g, c, B);
            resolve(&mut g);
        }
        _ => {
            let src = place(&mut g, &c.def, B);
            match c.id {
                19188 => {
                    g.grant_enduring_story(B);
                }
                45393 => {
                    g.add_counters(x, P, 1);
                }
                46984 => assert!(g.attach_object_to_target(src, AttachmentTarget::Object(x))),
                _ => {}
            }
        }
    }
    g.player_mut(A).unwrap().mana_pool.colorless = 3;
    assert!(legal(&g, &[]), "not forced to pay for a required attack");
    if c.id == 19188 {
        let w = pw(&mut g, B);
        assert!(!legal(&g, &[]));
        assert!(may(&g, x, At::Planeswalker(w)));
    }
}
fn demand(c: &Case) {
    let mut g = table(3);
    let target = At::Player(B);
    match c.id {
        6159 | 11148 => {
            let p = if c.id == 6159 { B } else { A };
            let x = body(&mut g, p);
            if p == B {
                g.tap(x);
                g.set_summoning_sick(x);
            }
            spell(
                &mut g,
                &c.def,
                if p == B { A } else { B },
                vec![Target::Object(x)],
            );
            let w = pw(&mut g, B);
            assert_eq!(g.current_controller(x), Some(A));
            assert!(!legal(&g, &[]));
            assert!(may(&g, x, target.clone()) && may(&g, x, At::Player(C)));
            if c.id == 11148 {
                assert!(may(&g, x, At::Planeswalker(w)));
            }
        }
        11396 | 11397 => {
            spell(&mut g, &c.def, B, vec![]);
            let x = body(&mut g, A);
            let w = pw(&mut g, B);
            assert!(
                !may(&g, x, target.clone()) && may(&g, x, At::Player(C)) && may(&g, x, At::Planeswalker(w))
            );
        }
        14162 | 27829 => {
            let x = place(&mut g, &c.def, A);
            let w = pw(&mut g, B);
            let source = if c.id == 14162 {
                g.set_monarch(Some(B)).unwrap();
                None
            } else {
                Some(marker(&mut g, B, T::Enchantment))
            };
            assert!(!may(&g, x, At::Player(C)));
            assert!(may(&g, x, At::Planeswalker(w)));
            attack(&mut g, &[(x, target.clone())]);
            if let Some(src) = source {
                g.move_object_by_effect(src, Zone::Graveyard).unwrap();
            } else {
                g.set_monarch(Some(C)).unwrap();
            }
            assert!(is_attacking(g.combat.as_ref().unwrap(), x));
        }
        27611 => {
            let src = place(&mut g, &c.def, A);
            let early = body(&mut g, A);
            assert!(legal(&g, &[]));
            activate(&mut g, A, src, vec![]);
            resolve(&mut g);
            assert!(g.is_tapped(src));
            assert!(!legal(&g, &[]) && may(&g, early, target.clone()));
            g.tap(early);
            let x = late_attacker(&mut g);
            assert!(may(&g, x, target));
            assert!(!legal(&g, &[]), "late creature must also attack");
        }
        27699 | 27700 => {
            let x = place(&mut g, &c.def, A);
            assert!(legal(&g, &[]));
            let y = if c.id == 27699 {
                place(&mut g, &c.def, A)
            } else {
                body(&mut g, A)
            };
            assert!(!legal(&g, &[]) && !may(&g, x, At::Player(B)));
            if c.id == 27699 {
                assert!(!may(&g, y, At::Player(B)));
                assert!(legal(&g, &[(x, target), (y, At::Player(C))]));
            } else {
                exempt(&g, y, B);
            }
        }
        30524 | 74300 => {
            let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            if c.id == 74300 {
                g.remove_summoning_sickness(x);
            }
            assert!(!legal(&g, &[]) && may(&g, x, target));
            if c.id == 74300 {
                attack(&mut g, &[(x, At::Player(B))]);
                g.combat = None;
                g.cleanup_effects_end_of_combat();
                g.mark_combat_phase_started();
                assert!(legal(&g, &[]));
                g.untap(x);
                assert!(!legal(&g, &[]));
                assert!(may(&g, x, At::Player(C)));
            }
        }
        35966..=35968 | 41363..=41366 => {
            let x = body(&mut g, A);
            etb(&mut g, c, B);
            resolve(&mut g);
            // Only ruling 41363 asks about the goaded designation. The other
            // rulings independently check attack requirements or exemptions.
            if c.id == 41363 {
                assert!(!g.is_goaded(x));
            }
            assert!(!legal(&g, &[]) && !may(&g, x, At::Player(B)));
            assert!(may(&g, x, At::Player(C)));
            match c.id {
                35966 | 41365 => exempt(&g, x, C),
                35968 | 41366 => {
                    let y = late_attacker(&mut g);
                    assert!(!may(&g, x, At::Player(C)));
                    assert!(legal(&g, &[(x, At::Player(C)), (y, At::Player(C))]));
                }
                35967 | 41364 => {
                    escape(&mut g, C);
                    let w = pw(&mut g, B);
                    assert!(!legal(&g, &[]));
                    assert!(may(&g, x, At::Player(B)) && may(&g, x, At::Planeswalker(w)));
                }
                _ => {}
            }
        }
        40788 | 40789 => {
            let x = place(&mut g, &c.def, A);
            assert!(!legal(&g, &[]));
            let y = creature(&mut g, "Advocate of the Beast", 2, 3);
            assert!(legal(&g, &[]) && may(&g, x, target));
            g.move_object_by_effect(y, Zone::Graveyard).unwrap();
            assert!(!legal(&g, &[]));
        }
        41218 => {
            let x = place(&mut g, &c.def, A);
            let y = body(&mut g, A);
            assert!(legal(&g, &[]) && may(&g, x, target));
            assert!(!legal(&g, &[(x, At::Player(B)), (y, At::Player(C))]));
        }
        66410 => {
            let x = place(&mut g, &c.def, A);
            let w = pw(&mut g, A);
            assert!(may(&g, x, target));
            assert!(!may(&g, x, At::Player(A)) && !may(&g, x, At::Planeswalker(w)));
        }
        69939 | 69940 => {
            place(&mut g, &c.def, B);
            let x = body(&mut g, A);
            let y = body(&mut g, A);
            let w = pw(&mut g, B);
            assert!(!legal(&g, &[]) && !may(&g, x, At::Player(C)));
            assert!(may(&g, x, At::Player(B)) && may(&g, x, At::Planeswalker(w)));
            assert!(legal(&g, &[(x, At::Player(C)), (y, At::Player(B))]));
            if c.id == 69940 {
                g.tap(x);
                g.set_summoning_sick(y);
                assert!(legal(&g, &[]));
            }
        }
        _ => unreachable!(),
    }
}
fn first(c: &Case) {
    let mut g = table(3);
    let x = if c.id == 65019 {
        let id = g.create_object_from_definition(&c.def, C, Zone::Command);
        g.set_as_commander(id, C);
        g.set_commander_damage_loss_enabled(true);
        let x = g.move_object_by_effect(id, Zone::Battlefield).unwrap();
        g.record_commander_damage(B, x, 10);
        g.add_counters(x, P, 6);
        assert_eq!(g.current_power(x), Some(11));
        x
    } else {
        place(&mut g, &c.def, C)
    };
    let a = body(&mut g, A);
    if c.id == 65018 {
        give(&mut g, x, S::defender());
    }
    let obs = CardDefinitionBuilder::new(CardId::new(), "Tracker")
        .card_types(vec![T::Enchantment])
        .with_trigger(
            Trigger::attacks(ObjectFilter::creature()),
            vec![Effect::gain_life(1)],
        )
        .build();
    let witness = place(&mut g, &obs, A);
    let t = match c.id {
        65023 => At::Planeswalker(pw(&mut g, B)),
        65025 => At::Player(C),
        _ => At::Player(B),
    };
    let control = attack(&mut g.clone(), &[(a, t.clone())]);
    assert!(!control.entries.iter().any(|e| e.source == x));
    g.tap(x);
    let q = attack(&mut g, &[(a, t.clone())]);
    assert!(q.entries.iter().any(|e| e.source == witness));
    assert_eq!(stack(&mut g, q, x), 1);
    if c.id == 65022 {
        g.move_object_by_effect(a, Zone::Exile).unwrap();
    }
    resolve(&mut g);
    assert_eq!(g.current_controller(x), Some(A));
    assert!(g.is_tapped(x));
    assert!(g.stack.is_empty());
    let combat = g.combat.as_ref().unwrap();
    if c.id == 65022 {
        assert!(!is_attacking(combat, x));
        return;
    }
    assert_eq!(get_attack_target(combat, x), Some(&t));
    let more = drain(&mut g);
    assert!(!more.entries.iter().any(|e| e.source == witness));
    if c.id == 65019 {
        damage(&mut g);
        assert!(g.player(B).unwrap().life > 0);
        apply_state_based_actions_with(&mut g, &mut First).unwrap();
        assert!(g.player(B).unwrap().has_lost);
    } else if c.id == 65020 {
        g.combat = None;
        g.cleanup_effects_end_of_combat();
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_controller(x), Some(C));
        assert!(g.is_tapped(x));
        g.untap(a);
        g.mark_combat_phase_started();
        let q = attack(&mut g, &[(a, At::Player(B))]);
        assert_eq!(stack(&mut g, q, x), 1);
        resolve(&mut g);
        assert!(is_attacking(g.combat.as_ref().unwrap(), x));
    }
}
fn cast(g: &mut GameState, p: PlayerId, id: ObjectId) -> Option<LegalAction> {
    g.turn.priority_player = Some(p);
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}
fn goaded(c: &Case) {
    let mut g = table(if c.id == 31589 { 4 } else { 3 });
    let a = body(&mut g, A);
    let b = body(&mut g, B);
    match c.id {
        8064 => {
            place(&mut g, &c.def, A);
            attack(&mut g, &[(a, At::Player(B))]);
            let mut co = g.combat.take().unwrap();
            declare_blockers(&g, &mut co, vec![(b, a)]).unwrap();
            g.combat = Some(co);
            goad(&mut g, b, A);
            assert!(!ironsmith::can_block(
                g.object(a).unwrap(),
                g.object(b).unwrap(),
                &g
            ));
            assert!(g.combat.as_ref().unwrap().blockers[&a].contains(&b));
        }
        31590 => {
            let src = etb(&mut g, c, A);
            g.move_object_by_effect(src, Zone::Graveyard).unwrap();
            resolve(&mut g);
            assert!(g.is_suspected(b) && !g.is_goaded(b));
        }
        31589 => {
            let src = place(&mut g, &c.def, A);
            let y = body(&mut g, B);
            let z = body(&mut g, B);
            let other = body(&mut g, B);
            goad(&mut g, b, A);
            goad(&mut g, z, A);
            for id in [y, z] {
                g.push_to_stack(StackEntry::ability(
                    a,
                    A,
                    vec![Effect::suspect(ChooseSpec::SpecificObject(id))],
                ));
                resolve(&mut g);
                assert!(g.is_suspected(id));
            }
            assert_eq!(
                g.mark_players_lost_simultaneously(&[C, PlayerId(3)])
                    .unwrap()
                    .len(),
                2
            );
            begin(&mut g, src, false);
            for id in [b, y, z] {
                assert_eq!(g.current_controller(id), Some(A));
            }
            assert_eq!(g.current_controller(other), Some(B));
        }
        35771 => {
            let src = place(&mut g, &c.def, A);
            let aura = place(&mut g, &named("Pacifism", "pacifism"), A);
            assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(b)));
            begin(&mut g, src, true);
            assert!(g.is_goaded(b));
            let y = body(&mut g, C);
            assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(y)));
            g.refresh_continuous_state().unwrap();
            assert!(g.is_goaded(b) && !g.is_goaded(y));
        }
        65158 => {
            let y = body(&mut g, A);
            attack(&mut g, &[(a, At::Player(B)), (y, At::Player(C))]);
            spell(&mut g, &c.def, B, vec![]);
            for x in [a, y] {
                assert!(g.is_goaded(x) && !g.is_tapped(x));
                assert!(is_attacking(g.combat.as_ref().unwrap(), x));
            }
        }
        40949 | 40951 => {
            place(&mut g, &c.def, A);
            let id = g.create_object_from_definition(&named("Unsummon", "unsummon"), B, Zone::Hand);
            g.player_mut(B).unwrap().mana_pool.blue = 1;
            let siren = place(&mut g, &named("Alluring Siren", "alluring-siren"), B);
            assert!(cast(&mut g, B, id).is_some());
            ready(&mut g);
            assert!(cast(&mut g, B, id).is_none());
            activate(&mut g, B, siren, vec![Target::Object(a)]);
            assert_eq!(g.stack.last().unwrap().object_id, siren);
        }
        24033 => {
            let src = place(&mut g, &c.def, C);
            for direct in [false, true] {
                let mut h = g.clone();
                if direct {
                    give(&mut h, a, S::must_attack());
                } else {
                    place(
                        &mut h,
                        &named("Trove of Temptation", "trove-of-temptation"),
                        B,
                    );
                }
                assert!(!legal(&h, &[]));
                attack(&mut h, &[(a, At::Player(B))]);
                let q = damage(&mut h);
                assert_eq!(
                    q.entries.iter().filter(|e| e.source == src).count(),
                    usize::from(direct)
                );
            }
        }
        _ => {
            let src = place(&mut g, &c.def, A);
            attack(&mut g, &[(a, At::Player(B))]);
            let q = damage(&mut g);
            assert_eq!(stack(&mut g, q, src), 1);
            resolve(&mut g);
            assert!(g.is_goaded(b));
            match c.id {
                40948 => {
                    let y = body(&mut g, B);
                    assert!(!g.is_goaded(y));
                }
                40950 => {
                    g.next_turn();
                    assert_eq!(g.turn.active_player, B);
                    g.leave_game(A).unwrap();
                    assert!(g.is_goaded(b));
                    g.next_turn();
                    assert!(g.is_goaded(b));
                    g.next_turn();
                    assert!(!g.is_goaded(b));
                }
                40952 => {
                    g.move_object_by_effect(src, Zone::Graveyard).unwrap();
                    assert!(g.is_goaded(b));
                    g.next_turn();
                    assert!(!may(&g, b, At::Player(A)) && may(&g, b, At::Player(C)));
                }
                _ => unreachable!(),
            }
        }
    }
}
fn stock(g: &mut GameState, p: PlayerId, n: usize) {
    let d = CardDefinitionBuilder::new(CardId::new(), "Reserve")
        .card_types(vec![T::Land])
        .build();
    for _ in 0..n {
        g.create_object_from_definition(&d, p, Zone::Library);
    }
}
fn defense(c: &Case) {
    for mode in 0..4 {
        let mut g = table(3);
        let src = place(&mut g, &c.def, B);
        let w = pw(&mut g, B);
        let a = if c.id == 36307 {
            let d = CardDefinitionBuilder::new(CardId::new(), "Raider")
                .card_types(vec![T::Creature])
                .power_toughness(PowerToughness::fixed(3, 4))
                .with_trigger(Trigger::this_attacks(), vec![Effect::gain_life(1)])
                .build();
            place(&mut g, &d, A)
        } else {
            body(&mut g, A)
        };
        let y = body(&mut g, A);
        let (t, u) = match mode {
            0 => (At::Player(B), At::Player(B)),
            1 => (At::Player(B), At::Planeswalker(w)),
            2 => (At::Player(C), At::Planeswalker(w)),
            _ => (At::Player(C), At::Player(C)),
        };
        let n = [2, 2, 1, 0][mode];
        let direct = [2, 1, 0, 0][mode];
        if c.id == 11467 {
            give(&mut g, y, S::flying());
        }
        if matches!(c.id, 20274..=20276) {
            g.set_monarch(Some(B)).unwrap();
            g.create_object_from_definition(&c.def, A, Zone::Hand);
        }
        stock(&mut g, A, 3);
        stock(&mut g, B, 3);
        let mut q = attack(&mut g, &[(a, t), (y, u)]);
        let expected = match c.id {
            7089 | 36307..=36311 => n,
            11467 => usize::from(mode <= 1),
            20274..=20276 | 47204 => usize::from(direct > 0),
            21674 => usize::from(n > 0),
            23957..=23959 => 1,
            40675 => usize::from(n >= 2),
            69916 => usize::from(direct >= 2),
            _ => unreachable!(),
        };
        if c.id == 36307 {
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            assert_eq!(g.stack[0].object_id, a);
            assert!(g.stack[1..].iter().all(|e| e.object_id == src));
            assert_eq!(g.stack.len(), 1 + n);
            continue;
        }
        assert_eq!(stack(&mut g, q, src), expected);
        if c.id == 20276 {
            g.set_monarch(Some(A)).unwrap();
        }
        if c.id == 23957 {
            for id in [a, y] {
                g.move_object_by_effect(id, Zone::Graveyard).unwrap();
            }
        }
        for _ in 0..expected {
            resolve(&mut g);
        }
        match c.id {
            7089 => assert_eq!(g.player(A).unwrap().life, 40 - n as i32),
            11467 => {
                assert_eq!(g.damage_on(a), expected as u32);
                assert_eq!(g.damage_on(y), 0);
            }
            20274..=20276 => assert_eq!(g.player(A).unwrap().life, 40 - expected as i32),
            21674 | 40675 | 69916 => {
                assert_eq!(g.player(B).unwrap().hand.len(), expected);
                if c.id == 69916 && mode == 0 {
                    g.cleanup_effects_end_of_combat();
                    g.combat = None;
                    g.untap(a);
                    g.untap(y);
                    g.mark_combat_phase_started();
                    let q = attack(&mut g, &[(a, At::Player(B)), (y, At::Player(B))]);
                    assert_eq!(stack(&mut g, q, src), 1);
                    resolve(&mut g);
                    assert_eq!(g.player(B).unwrap().hand.len(), 2);
                }
            }
            23957..=23959 => assert_eq!(g.player(A).unwrap().hand.len(), usize::from(direct == 0)),
            36308..=36311 => {
                let tokens = g
                    .battlefield
                    .iter()
                    .copied()
                    .filter(|&id| g.current_has_subtype(id, Subtype::Ogre) && id != src)
                    .collect::<Vec<_>>();
                assert_eq!(tokens.len(), expected);
                if mode == 0 && c.id == 36310 {
                    let mut combat = g.combat.clone().unwrap();
                    g.turn.step = Some(Step::DeclareBlockers);
                    assert!(declare_blockers(&g, &mut combat, vec![(tokens[0], a)]).is_ok());
                }
            }
            _ => {}
        }
    }
}
fn defensive_spell(c: &Case) {
    for direct in [false, true] {
        let mut g = table(3);
        let a = body(&mut g, A);
        let y = body(&mut g, A);
        let w = pw(&mut g, B);
        let victim = body(&mut g, B);
        let id = g.create_object_from_definition(&c.def, B, Zone::Hand);
        let pool = &mut g.player_mut(B).unwrap().mana_pool;
        pool.green = 3;
        pool.white = 3;
        attack(
            &mut g,
            &[
                (a, At::Planeswalker(w)),
                (
                    y,
                    if direct {
                        At::Player(B)
                    } else {
                        At::Planeswalker(w)
                    },
                ),
            ],
        );
        let chosen = cast(&mut g, B, id);
        assert_eq!(chosen.is_some(), direct);
        if let Some(action) = chosen {
            if c.name == "Eightfold Maze" {
                act(&mut g, B, action, &mut Targets(vec![Target::Object(a)])).unwrap();
                resolve(&mut g);
                assert!(!g.battlefield.contains(&a) && g.battlefield.contains(&y));
            } else {
                act(&mut g, B, action, &mut First).unwrap();
                resolve(&mut g);
                g.push_to_stack(StackEntry::ability(
                    y,
                    A,
                    vec![
                        Effect::deal_damage(2, ChooseSpec::SpecificPlayer(B)),
                        Effect::deal_damage(2, ChooseSpec::SpecificObject(victim)),
                    ],
                ));
                resolve(&mut g);
                assert_eq!(g.player(B).unwrap().life, 40);
                assert_eq!(g.damage_on(victim), 2);
                let before = g.counter_count(w, CounterType::Loyalty);
                damage(&mut g);
                assert_eq!(g.player(B).unwrap().life, 40);
                assert_eq!(g.counter_count(w, CounterType::Loyalty), before - 4);
            }
        }
    }
}
fn offense(c: &Case) {
    if matches!(c.id, 19614 | 19615 | 30340..=30342) {
        return defensive_spell(c);
    }
    for mode in 0..4 {
        let mut g = table(3);
        let src = place(
            &mut g,
            &c.def,
            if c.id == 18862 && mode < 2 { C } else { A },
        );
        let w = pw(&mut g, B);
        let a = if matches!(c.id, 9558 | 12101 | 12105) {
            src
        } else {
            body(&mut g, A)
        };
        let y = body(&mut g, A);
        let z = body(&mut g, A);
        let r = body(&mut g, A);
        let mut ds = match mode {
            0 => vec![(a, At::Player(B)), (y, At::Player(B))],
            1 => vec![(a, At::Player(B)), (y, At::Player(C))],
            2 => vec![(a, At::Planeswalker(w)), (y, At::Player(C))],
            _ => vec![
                (a, At::Player(B)),
                (y, At::Player(B)),
                (z, At::Player(C)),
                (r, At::Player(C)),
            ],
        };
        if matches!(c.id, 1372 | 1376) {
            for (x, _) in &ds {
                let equipment = place(&mut g, &named("Bonesplitter", "bonesplitter"), A);
                assert!(g.attach_object_to_target(equipment, AttachmentTarget::Object(*x)));
            }
        }
        if matches!(c.id, 12101 | 12105) {
            marker(&mut g, B, T::Land);
            for _ in 0..3 {
                marker(&mut g, C, T::Land);
            }
            if mode == 3 {
                ds[0].1 = At::Player(C);
            }
        }
        stock(&mut g, A, 7);
        let before = g.current_power(a).unwrap();
        let q = attack(&mut g, &ds);
        let n = stack(&mut g, q, src);
        let players = [1, 2, 1, 2][mode];
        match c.id {
            1372 | 1376 | 6497 => {
                assert_eq!(n, players);
                for _ in 0..n {
                    resolve(&mut g);
                }
                assert_eq!(g.player(A).unwrap().hand.len(), players);
            }
            9525 => {
                assert_eq!(n, ds.len());
                for _ in 0..n {
                    resolve(&mut g);
                }
                let b = [2, 1, 1, 2][mode];
                assert_eq!(g.player(B).unwrap().life, 40 - b);
                assert_eq!(g.player(C).unwrap().life, 40 - ds.len() as i32 + b);
            }
            9558 => assert_eq!(n, usize::from(mode == 1 || mode == 3)),
            12101 | 12105 => {
                assert_eq!(n, 1);
                resolve(&mut g);
                assert_eq!(
                    g.current_power(a),
                    Some(before + if mode == 3 { 3 } else { 1 })
                );
            }
            12494 => {
                assert_eq!(n, 1);
                resolve(&mut g);
                assert_eq!(g.exile.len(), players);
            }
            18862 => {
                assert_eq!(n, 1);
                assert!(
                    g.stack
                        .last()
                        .unwrap()
                        .targets
                        .iter()
                        .any(|t| ds.iter().any(|(x, _)| *t == Target::Object(*x)))
                );
            }
            31501 | 31502 | 37964 | 37965 => assert_eq!(n, [1, 0, 0, 2][mode]),
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "tax" => tax(c),
        "siren" => siren(c),
        "random" => random(c),
        "demand" => demand(c),
        "first" => first(c),
        "goad" => goaded(c),
        "defense" => defense(c),
        "offense" => offense(c),
        _ => unreachable!(),
    }
}
