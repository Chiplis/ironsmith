//! Keep the snow supertype separate from basic status and land subtypes.
use super::myriad::{act, fund};
use super::*;
use Subtype::{Forest, Island, Mountain, Plains, Swamp};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    CombatState, DecisionMaker, LegalAction, ManaSymbol, ObjectKind, StackEntry, Step, Subtype,
    Supertype, Target, TriggerQueue, Until,
    ability::ActivatedAbilityRuntimeExt,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext, SelectOptionsContext},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
        validate_stack_entry_targets,
    },
    object::AttachmentTarget,
    special_actions::perform_activate_mana_ability,
};
const BF: Zone = Zone::Battlefield;
fn named(n: &str) -> CardDefinition {
    super::subject(&json!({"route":n.to_lowercase().replace(',',"").replace([' ',char::from(39)],"-"),"faces":[n]})).remove(0)
}
fn solve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn spell(g: &mut GameState, c: &Case, targets: Vec<Target>) {
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_targets(targets));
}
fn stage(g: &mut GameState, id: ObjectId, trigger: bool, n: usize, targets: Vec<Target>) {
    let (i, p) = g
        .object(id)
        .unwrap()
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(t) if !trigger => Some((i, t.effects.clone())),
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects.clone())),
            _ => None,
        })
        .nth(n)
        .expect("printed ability");
    g.push_to_stack(
        StackEntry::ability(id, A, p)
            .with_ability_index(i)
            .with_targets(targets),
    );
}
fn place(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, p, z)
}
fn test(g: &mut GameState, p: PlayerId, t: CardType) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Control")
        .card_types(vec![t])
        .power_toughness(PowerToughness::fixed(3, 6))
        .build();
    place(g, &d, p, BF)
}
fn attach(g: &mut GameState, x: ObjectId, y: ObjectId) {
    assert!(g.attach_object_to_target(x, AttachmentTarget::Object(y)));
    g.refresh_continuous_state().unwrap();
}
fn tick(g: &mut GameState) {
    ironsmith::turn::execute_cleanup_step(g);
    g.next_turn();
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Untap);
    ironsmith::turn::execute_untap_step(g);
}
fn pend(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn at(g: &mut GameState, s: Step) {
    g.turn.phase = match s {
        Step::End => Phase::Ending,
        Step::Upkeep => Phase::Beginning,
        _ => Phase::Combat,
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    stack(g, q);
}
fn declare(g: &mut GameState, a: ObjectId) -> (CombatState, TriggerQueue) {
    g.remove_summoning_sickness(a);
    g.mark_combat_phase_started();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    ironsmith::apply_attacker_declarations(
        g,
        &mut combat,
        &mut q,
        &[AttackerDeclaration {
            creature: a,
            target: AttackTarget::Player(B),
        }],
    )
    .unwrap();
    (combat, q)
}
fn abilities(g: &GameState, id: ObjectId) -> Vec<usize> {
    g.current_abilities(id)
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(x) if x.is_runtime_mana_ability(g, id, A) => Some(i),
            _ => None,
        })
        .collect()
}
fn enter(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let id = place(g, d, p, Zone::Hand);
    let k = g.object(id).unwrap().stable_id;
    let moved = g
        .move_object_with_etb_processing_with_dm(id, BF, &mut First)
        .unwrap();
    assert!(!moved.pending);
    let x = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&x));
    x
}
fn triggers(g: &mut GameState, id: ObjectId, n: usize) {
    let mut q = pend(g);
    q.entries.retain(|t| t.source == id);
    assert_eq!(q.entries.len(), n, "triggers");
    stack(g, q);
}
fn clean(g: &mut GameState) {
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::Cleanup);
    ironsmith::turn::execute_cleanup_step(g);
    g.refresh_continuous_state().unwrap();
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn stats(g: &GameState, x: ObjectId, p: i32, t: i32) {
    assert!(g.current_is_creature(x));
    assert_eq!(
        (g.current_power(x), g.current_toughness(x)),
        (Some(p), Some(t))
    );
}
fn put(g: &mut GameState, n: &str) -> ObjectId {
    place(g, &named(n), A, BF)
}
fn activate(g: &mut GameState, src: ObjectId, i: usize, x: Option<ObjectId>) {
    stage(
        g,
        src,
        false,
        i,
        x.into_iter().map(Target::Object).collect(),
    );
    solve(g);
}
fn use_mana(g: &mut GameState, x: ObjectId) {
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==x))
        .expect("mana action");
    super::myriad::act(g, A, a, &mut First).unwrap();
    assert!(g.is_tapped(x));
}
const BASIC: [Subtype; 5] = [Plains, Island, Swamp, Mountain, Forest];
fn color(t: Subtype) -> ManaSymbol {
    match t {
        Plains => ManaSymbol::White,
        Island => ManaSymbol::Blue,
        Swamp => ManaSymbol::Black,
        Mountain => ManaSymbol::Red,
        Forest => ManaSymbol::Green,
        _ => unreachable!(),
    }
}
fn outputs(g: &GameState, id: ObjectId, want: &[ManaSymbol]) {
    let mut got = vec![];
    for (i, a) in g.current_abilities(id).unwrap().iter().enumerate() {
        if let AbilityKind::Activated(action) = &a.kind {
            if action.is_runtime_mana_ability(g, id, A) {
                let mut copy = g.clone();
                copy.remove_summoning_sickness(id);
                copy.untap(id);
                perform_activate_mana_ability(&mut copy, A, id, i, &mut First).unwrap();
                let pool = &copy.player(A).unwrap().mana_pool;
                assert_eq!(pool.total(), 1);
                let sym = BASIC
                    .map(color)
                    .into_iter()
                    .chain([ManaSymbol::Colorless])
                    .find(|&s| pool.amount(s) == 1)
                    .unwrap();
                got.push(sym);
            }
        }
    }
    got.sort();
    got.dedup();
    let mut expected = want.to_vec();
    expected.sort();
    expected.dedup();
    assert_eq!(got, expected);
}
fn count(g: &GameState, p: PlayerId) -> usize {
    g.battlefield
        .iter()
        .filter(|&&x| g.current_controller(x) == Some(p) && g.current_has_card_type(x, Land))
        .count()
}
fn activate_action(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==id))
}
fn animate(g: &mut GameState, x: ObjectId) {
    for m in [
        Modification::AddCardTypes(vec![CardType::Creature]),
        Modification::SetPowerToughness {
            power: 3.into(),
            toughness: 3.into(),
            sublayer: ironsmith::continuous::PtSublayer::Setting,
        },
    ] {
        let src = g.new_object_id();
        g.effect_store.continuous_effects.add_effect(
            ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
        );
    }
    g.refresh_continuous_state().unwrap();
    assert!(g.object_has_card_type(x, CardType::Creature));
}
#[derive(Default)]
struct Pick {
    last: bool,
    limit: Option<usize>,
    second: bool,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.limit != Some(0) && c.can_accept
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(o) = c.options.iter().find(|o| {
            o.legal
                && o.description.eq_ignore_ascii_case(if self.second {
                    "Island"
                } else {
                    "Mountain"
                })
        }) {
            self.second = true;
            return vec![o.index];
        }
        if self.last && c.max == 1 && c.options.len() > 1 {
            return vec![c.options.iter().rev().find(|o| o.legal).unwrap().index];
        }
        First.decide_options(g, c)
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut ids: Vec<_> = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect();
        if self.last {
            ids.reverse();
        }
        ids.truncate(
            self.limit
                .unwrap_or(ids.len())
                .max(c.min)
                .min(c.max.unwrap_or(ids.len())),
        );
        ids
    }
}
fn choose(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn valid(g: &GameState) -> bool {
    !validate_stack_entry_targets(g, g.stack.last().unwrap())
        .unwrap()
        .2
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn remove(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Exile).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn types(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            8399 | 32137 | 67739 => {
                let x = put(
                    &mut g,
                    if alt {
                        "Snow-Covered Mountain"
                    } else {
                        "Mountain"
                    },
                );
                spell(&mut g, c, vec![Target::Object(x)]);
                if c.id == 67739 {
                    g.stack.last_mut().unwrap().chosen_modes = Some(vec![usize::from(alt)]);
                }
                if c.id == 32137 {
                    assert!(valid(&g));
                    change(
                        &mut g,
                        x,
                        if alt {
                            Modification::RemoveSupertypes(vec![Supertype::Snow])
                        } else {
                            Modification::AddSupertypes(vec![Supertype::Snow])
                        },
                    );
                }
                assert_eq!(valid(&g), c.id != 8399 || alt);
                solve(&mut g);
                match c.id {
                    8399 => assert_eq!(g.battlefield.contains(&x), !alt),
                    32137 => {
                        assert!(!g.battlefield.contains(&x));
                        assert_eq!(g.player(A).unwrap().life, if alt { 20 } else { 19 });
                    }
                    _ => {
                        assert!(
                            g.current_has_card_type(x, Land)
                                && g.current_has_supertype(x, Supertype::Basic)
                                && g.current_has_subtype(x, Mountain)
                        );
                        assert_eq!(g.current_has_supertype(x, Supertype::Snow), !alt);
                        clean(&mut g);
                        assert_eq!(g.current_has_supertype(x, Supertype::Snow), alt);
                    }
                }
            }
            12821 => {
                let x = place(&mut g, &c.def, A, BF);
                let p = g.current_power(x).unwrap();
                let t = g.current_toughness(x).unwrap();
                stage(&mut g, x, false, 0, vec![]);
                put(&mut g, if alt { "Snow-Covered Island" } else { "Island" });
                solve(&mut g);
                let n = if alt { 2 } else { 1 };
                stats(&g, x, p + n, t + n);
            }
            13196 | 15005 | 32393 | 48686 | 67700 => {
                let x = put(
                    &mut g,
                    if alt {
                        "Snow-Covered Mountain"
                    } else {
                        "Mountain"
                    },
                );
                let ty = match c.id {
                    13196 => {
                        // Existing and later Mountains are both covered by a static effect.
                        spell(&mut g, c, vec![]);
                        solve(&mut g);
                        let after = put(&mut g, "Mountain");
                        g.refresh_continuous_state().unwrap();
                        assert!(
                            g.current_has_subtype(after, Plains),
                            "Conversion did not apply to a later Mountain"
                        );
                        Plains
                    }
                    32393 => {
                        spell(&mut g, c, vec![]);
                        choose(&mut g, &mut dm);
                        Island
                    }
                    48686 => {
                        dm.second = true;
                        spell(&mut g, c, vec![Target::Object(x)]);
                        choose(&mut g, &mut dm);
                        Island
                    }
                    _ => {
                        let s = place(&mut g, &c.def, A, BF);
                        g.turn.phase = Phase::Beginning;
                        g.turn.step = Some(Step::Upkeep);
                        activate(&mut g, s, 0, Some(x));
                        if c.id == 15005 { Swamp } else { Forest }
                    }
                };
                g.refresh_continuous_state().unwrap();
                assert!(g.current_has_subtype(x, ty) && !g.current_has_subtype(x, Mountain));
                assert_eq!(g.current_has_supertype(x, Supertype::Snow), alt);
                assert!(g.current_has_supertype(x, Supertype::Basic));
            }
            25289 => {
                let x = test(&mut g, B, Creature);
                for _ in 0..2 {
                    put(&mut g, "Snow-Covered Island");
                }
                let y = put(&mut g, if alt { "Island" } else { "Snow-Covered Island" });
                spell(&mut g, c, vec![Target::Object(x)]);
                if alt {
                    change(
                        &mut g,
                        y,
                        Modification::AddSupertypes(vec![Supertype::Snow]),
                    );
                } else {
                    remove(&mut g, y);
                }
                solve(&mut g);
                assert_eq!(g.damage_on(x), if alt { 3 } else { 2 });
            }
            27596 | 12887 => {
                let x = put(
                    &mut g,
                    if alt {
                        "Snow-Covered Mountain"
                    } else {
                        "Island"
                    },
                );
                let src = place(&mut g, &c.def, A, BF);
                attach(&mut g, src, x);
                if c.id == 27596 {
                    let gob = put(&mut g, "Mons's Goblin Raiders");
                    stats(&g, gob, 1, if alt { 3 } else { 1 });
                } else {
                    if !alt {
                        remove(&mut g, src);
                    }
                    let id = place(&mut g, &named("Stone Rain"), A, Zone::Stack);
                    g.push_to_stack(StackEntry::new(id, A).with_targets(vec![Target::Object(x)]));
                    assert!(valid(&g));
                    solve(&mut g);
                    assert_eq!(g.battlefield.contains(&x), alt);
                }
            }
            40960 => {
                let src = place(&mut g, &c.def, A, BF);
                for _ in 0..8 {
                    put(&mut g, "Snow-Covered Island");
                }
                let y = put(&mut g, "Snow-Covered Forest");
                at(&mut g, Step::Upkeep);
                assert_eq!(g.stack.len(), 1);
                if !alt {
                    remove(&mut g, y);
                }
                solve(&mut g);
                assert_eq!(g.battlefield.contains(&src), !alt);
                assert_eq!(tokens(&g).len(), usize::from(alt));
            }
            44513 => {
                let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
                    .card_types(vec![Creature])
                    .supertypes(vec![Supertype::Snow])
                    .subtypes(vec![Subtype::Zombie])
                    .power_toughness(PowerToughness::fixed(2, 2))
                    .build();
                let x = place(&mut g, &d, if alt { A } else { B }, BF);
                place(&mut g, &c.def, A, BF);
                g.refresh_continuous_state().unwrap();
                let n = if alt { 3 } else { 2 };
                stats(&g, x, n, n);
            }
            54066 | 76926 => {
                let x = place(&mut g, &c.def, A, BF);
                let y = test(&mut g, B, Creature);
                let l = place(
                    &mut g,
                    &named(if alt {
                        "Snow-Covered Forest"
                    } else {
                        "Snow-Covered Island"
                    }),
                    B,
                    BF,
                );
                let can = |g: &GameState| {
                    ironsmith::can_block(g.object(x).unwrap(), g.object(y).unwrap(), g)
                };
                assert_eq!(can(&g), !alt && c.id == 54066);
                remove(&mut g, l);
                place(&mut g, &named("Forest"), B, BF);
                assert!(can(&g));
            }
            75524 => {
                let x = test(&mut g, B, Creature);
                let src = place(&mut g, &c.def, A, BF);
                attach(&mut g, src, x);
                let l = put(&mut g, "Snow-Covered Island");
                g.tap(x);
                tick(&mut g);
                assert!(g.is_tapped(x));
                remove(&mut g, l);
                tick(&mut g);
                tick(&mut g);
                assert!(!g.is_tapped(x));
                if alt {
                    put(&mut g, "Snow-Covered Plains");
                }
                g.tap(x);
                tick(&mut g);
                tick(&mut g);
                assert_eq!(g.is_tapped(x), alt);
            }
            75689 => {
                let src = place(&mut g, &c.def, A, BF);
                fund(&mut g, "bbbb");
                put(&mut g, "Swamp");
                assert!(activate_action(&g, src).is_none());
                put(&mut g, "Snow-Covered Swamp");
                let a = activate_action(&g, src).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                solve(&mut g);
                assert!(activate_action(&g, src).is_none());
                put(
                    &mut g,
                    if alt {
                        "Snow-Covered Swamp"
                    } else {
                        "Snow-Covered Island"
                    },
                );
                assert_eq!(activate_action(&g, src).is_some(), alt);
            }
            12078 => {
                put(&mut g, "Transguild Courier");
                put(&mut g, "Tundra");
                put(&mut g, "Badlands");
                spell(&mut g, c, vec![]);
                if alt {
                    put(&mut g, "Forest");
                }
                solve(&mut g);
                // WinTheGameEffect directly marks opponents lost before priority advances.
                assert_eq!(g.player(B).unwrap().has_lost, alt);
            }
            47570 => {
                let src = place(&mut g, &c.def, A, BF);
                // Trigger zero is the impending countdown, not the token ability.
                stage(&mut g, src, true, 1, vec![]);
                solve(&mut g);
                assert_eq!(tokens(&g).len(), 1);
                let l = tokens(&g)[0];
                for ty in BASIC {
                    assert!(g.current_has_subtype(l, ty));
                }
                assert!(!g.current_has_supertype(l, Supertype::Basic));
                outputs(&g, l, &BASIC.map(color));
            }
            46291 => {
                let x = place(&mut g, &named(if alt { "Wastes" } else { "Island" }), B, BF);
                g.tap(x);
                let id = place(&mut g, &c.def, A, Zone::Hand);
                fund(&mut g, "2rr");
                assert_eq!(
                    ironsmith::compute_legal_actions(&g, A)
                        .unwrap()
                        .iter()
                        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id)),
                    alt
                );
            }
            31060 => {
                if !alt {
                    put(&mut g, "Forest");
                }
                spell(&mut g, c, vec![]);
                solve(&mut g);
                let x = put(&mut g, if alt { "Island" } else { "Forest" });
                use_mana(&mut g, x);
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if alt { 2 } else { 1 }
                );
            }
            _ => unreachable!(),
        }
    }
}
fn lands(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            391 | 70519 | 68815 => {
                put(&mut g, "Island");
                let x = place(&mut g, &named("Island"), B, BF);
                spell(
                    &mut g,
                    c,
                    if c.id == 68815 {
                        vec![Target::Player(B)]
                    } else {
                        vec![]
                    },
                );
                if alt {
                    place(&mut g, &named("Tropical Island"), B, BF);
                } else {
                    remove(&mut g, x);
                }
                if c.id == 68815 {
                    for _ in 0..2 {
                        place(&mut g, &named("Plains"), A, Zone::Library);
                    }
                }
                choose(&mut g, &mut dm);
                if c.id == 68815 {
                    assert_eq!(g.player(A).unwrap().hand.len(), if alt { 2 } else { 1 });
                } else {
                    assert_eq!(g.player(B).unwrap().life, if alt { 18 } else { 20 });
                    assert_eq!(g.player(A).unwrap().life, if c.id == 391 { 19 } else { 20 });
                }
            }
            708 => {
                let src = place(&mut g, &c.def, A, BF);
                animate(&mut g, src);
                place(&mut g, &named("Plains"), A, Zone::Library);
                place(&mut g, &named("Forest"), B, BF);
                if !alt {
                    put(&mut g, "Island");
                }
                let (co, mut q) = declare(&mut g, src);
                g.combat = Some(co);
                q.entries.retain(|e| e.source == src);
                assert_eq!(q.entries.len(), usize::from(alt));
                if alt {
                    stack(&mut g, q);
                    let mut h = g.clone();
                    choose(&mut h, &mut dm);
                    assert_eq!(count(&h, A), 1);
                    put(&mut g, "Island");
                    choose(&mut g, &mut dm);
                    assert_eq!(g.player(A).unwrap().library.len(), 1);
                }
            }
            2510 => {
                let src = place(&mut g, &c.def, A, BF);
                let x = enter(&mut g, &named("Forest"), A);
                triggers(&mut g, src, 1);
                change(&mut g, x, Modification::ChangeController(B));
                assert_eq!(g.current_controller(x), Some(B));
                if alt {
                    remove(&mut g, x);
                }
                solve(&mut g);
                assert_eq!(g.player(A).unwrap().life, 20);
                assert_eq!(g.player(B).unwrap().life, 18);
            }
            5306 | 37984 => {
                let x = test(&mut g, B, Creature);
                let l = put(&mut g, "Mountain");
                spell(
                    &mut g,
                    c,
                    vec![if c.id == 5306 {
                        Target::Object(x)
                    } else {
                        Target::Player(B)
                    }],
                );
                assert!(g.battlefield.contains(&l));
                if alt {
                    put(&mut g, "Snow-Covered Mountain");
                } else {
                    remove(&mut g, l);
                }
                choose(&mut g, &mut dm);
                assert_eq!(count(&g, A), 0);
                if c.id == 5306 {
                    assert_eq!(g.player(A).unwrap().hand.len(), if alt { 2 } else { 0 });
                    assert_eq!(g.damage_on(x), if alt { 4 } else { 0 });
                } else {
                    assert_eq!(
                        g.player(A).unwrap().graveyard.len(),
                        if alt { 3 } else { 1 }
                    );
                    assert_eq!(g.player(B).unwrap().life, if alt { 18 } else { 20 });
                }
            }
            5371 | 55080 => {
                let x = test(&mut g, A, Creature);
                let src = place(
                    &mut g,
                    &c.def,
                    A,
                    if c.id == 5371 { BF } else { Zone::Hand },
                );
                put(&mut g, "Island");
                if c.id == 5371 {
                    stage(&mut g, src, false, 0, vec![]);
                } else {
                    let (co, _) = declare(&mut g, x);
                    g.combat = Some(co);
                    stage(&mut g, src, false, 0, vec![Target::Object(x)]);
                    g.move_object_by_effect(src, Zone::Graveyard).unwrap();
                }
                if alt {
                    put(&mut g, "Mountain");
                }
                solve(&mut g);
                put(&mut g, "Plains");
                let n = if alt { 2 } else { 1 };
                if c.id == 5371 {
                    stats(&g, tokens(&g)[0], n, n);
                } else {
                    stats(&g, x, 3 + n, 6 + n);
                }
            }
            19143 => {
                let src = place(&mut g, &c.def, A, BF);
                let x = test(&mut g, A, Creature);
                let (co, _) = declare(&mut g, x);
                g.combat = Some(co);
                stage(&mut g, src, false, 0, vec![Target::Object(x)]);
                assert!(!valid(&g));
                let l = put(&mut g, "Island");
                assert!(valid(&g));
                if !alt {
                    remove(&mut g, l);
                }
                assert_eq!(valid(&g), alt);
            }
            40639 | 48226 => {
                let src = place(&mut g, &c.def, A, BF);
                if c.id == 48226 {
                    fund(&mut g, "1");
                    let a = activate_action(&g, src).unwrap();
                    act(&mut g, A, a, &mut First).unwrap();
                } else {
                    at(&mut g, Step::End);
                }
                assert_eq!(g.stack.len(), 1);
                for _ in 0..3 {
                    place(&mut g, &named("Forest"), A, Zone::Hand);
                }
                if c.id == 48226 {
                    let mut h = g.clone();
                    choose(
                        &mut h,
                        &mut Pick {
                            limit: Some(0),
                            ..Default::default()
                        },
                    );
                    assert_eq!(count(&h, A), 0);
                    dm.limit = Some(if alt { 2 } else { 1 });
                } else if !alt {
                    dm.limit = Some(0);
                }
                assert_eq!(count(&g, A), 0);
                choose(&mut g, &mut dm);
                let n = if c.id == 48226 {
                    if alt { 2 } else { 1 }
                } else if alt {
                    3
                } else {
                    0
                };
                assert_eq!(count(&g, A), n);
                assert_eq!(g.player(A).unwrap().hand.len(), 3 - n);
            }
            55092 => {
                let x = put(&mut g, "Island");
                let y = place(&mut g, &named("Forest"), B, BF);
                spell(&mut g, c, vec![]);
                g.stack.last_mut().unwrap().chosen_modes = Some(vec![1]);
                solve(&mut g);
                stats(&g, x, 2, 2);
                let later = if alt {
                    change(&mut g, y, Modification::ChangeController(A));
                    y
                } else {
                    enter(&mut g, &named("Island"), A)
                };
                assert!(!g.current_is_creature(later));
            }
            57738 => {
                place(&mut g, &c.def, A, BF);
                let l = put(&mut g, "Forest");
                at(&mut g, Step::Upkeep);
                assert!(g.battlefield.contains(&l));
                if alt {
                    put(&mut g, "Island");
                    remove(&mut g, l);
                }
                choose(&mut g, &mut dm);
                assert_eq!(count(&g, A), 0);
                assert_eq!(g.player(A).unwrap().life, if alt { 17 } else { 20 });
            }
            62587 => {
                let src = place(&mut g, &c.def, A, BF);
                let x = put(&mut g, "Island");
                let y = put(&mut g, "Forest");
                attach(&mut g, src, x);
                let i = abilities(&g, x)[0];
                perform_activate_mana_ability(&mut g, A, x, i, &mut First).unwrap();
                triggers(&mut g, src, 1);
                let k = g.object(src).unwrap().stable_id;
                if alt {
                    remove(&mut g, src);
                }
                choose(&mut g, &mut dm);
                assert!(!g.battlefield.contains(&x));
                assert_eq!(g.player(A).unwrap().life, 19);
                if alt {
                    assert_eq!(
                        g.object(g.find_object_by_stable_id(k).unwrap())
                            .unwrap()
                            .zone,
                        Zone::Exile
                    );
                } else {
                    assert_eq!(
                        g.object(src).unwrap().attached_to,
                        Some(AttachmentTarget::Object(y))
                    );
                }
            }
            _ => unreachable!(),
        }
    }
}
fn entry(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            3115 | 61465 | 67609 => {
                place(&mut g, &c.def, A, BF);
                let mut results = vec![];
                for last in [false, true] {
                    let mut h = g.clone();
                    let mut pick = Pick {
                        last,
                        ..Default::default()
                    };
                    let x = place(&mut h, &named("Bojuka Bog"), A, Zone::Hand);
                    let k = h.object(x).unwrap().stable_id;
                    let m = h
                        .move_object_with_etb_processing_with_dm(x, BF, &mut pick)
                        .unwrap();
                    assert!(!m.pending);
                    let y = h.find_object_by_stable_id(k).unwrap();
                    assert!(h.battlefield.contains(&y));
                    results.push(h.is_tapped(y));
                }
                let x = place(&mut g, &named("Island"), A, Zone::Hand);
                let k = g.object(x).unwrap().stable_id;
                let mut m = ironsmith::effects::MoveToZoneEffect::new(
                    ironsmith::ChooseSpec::SpecificObject(x),
                    BF,
                    false,
                );
                m.enters_tapped = alt;
                g.push_to_stack(StackEntry::ability(x, A, vec![ironsmith::Effect::new(m)]));
                solve(&mut g);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&y) && !g.is_tapped(y));
                results.sort();
                assert_eq!(results, [false, true]);
            }
            19456 => {
                // The first replacement option declines copying. The second takes Forest.
                dm.last = alt;
                place(&mut g, &named("Forest"), A, Zone::Graveyard);
                let x = place(&mut g, &c.def, A, Zone::Hand);
                let k = g.object(x).unwrap().stable_id;
                if !alt {
                    dm.limit = Some(0);
                }
                let m = g
                    .move_object_with_etb_processing_with_dm(x, BF, &mut dm)
                    .unwrap();
                assert!(!m.pending);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&y));
                assert_eq!(g.is_tapped(y), alt);
                assert_eq!(g.current_has_subtype(y, Forest), alt);
            }
            63309 => {
                let s = place(&mut g, &c.def, A, BF);
                let x = enter(
                    &mut g,
                    &named(if alt {
                        "Coldsteel Heart"
                    } else {
                        "Arcbound Worker"
                    }),
                    A,
                );
                triggers(&mut g, s, 0);
                if alt {
                    assert!(g.is_tapped(x));
                } else {
                    assert_eq!(g.counter_count(x, CounterType::PlusOnePlusOne), 1);
                }
            }
            64226 => {
                let x = test(&mut g, A, Creature);
                if alt {
                    g.tap(x);
                }
                let s = enter(&mut g, &c.def, A);
                triggers(&mut g, s, usize::from(alt));
                if alt {
                    let mut h = g.clone();
                    solve(&mut h);
                    assert_eq!(tokens(&h).len(), 1);
                    g.untap(x);
                    solve(&mut g);
                } else {
                    g.tap(x);
                    triggers(&mut g, s, 0);
                }
                assert!(tokens(&g).is_empty());
            }
            60467 => {
                let x = test(&mut g, A, Creature);
                let y = test(&mut g, B, Creature);
                for _ in 0..3 {
                    place(&mut g, &named("Forest"), A, Zone::Library);
                }
                spell(&mut g, c, vec![Target::Object(x), Target::Object(y)]);
                remove(&mut g, x);
                if !alt {
                    remove(&mut g, y);
                }
                solve(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(alt));
                assert_eq!(g.player(A).unwrap().library.len(), if alt { 1 } else { 3 });
            }
            7127 | 7136 => {
                let x = put(&mut g, "Ornithopter");
                let k = g.object(x).unwrap().stable_id;
                if alt {
                    g.move_object_by_effect(x, Zone::Graveyard).unwrap();
                }
                spell(&mut g, c, vec![]);
                g.stack.last_mut().unwrap().chosen_modes = Some(vec![usize::from(alt)]);
                choose(&mut g, &mut dm);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert_ne!(x, y);
                assert!(g.battlefield.contains(&y));
            }
            37959 | 71627 => {
                let x = place(
                    &mut g,
                    &named(if alt {
                        "Snow-Covered Forest"
                    } else {
                        "Snow-Covered Island"
                    }),
                    A,
                    Zone::Library,
                );
                let k = g.object(x).unwrap().stable_id;
                place(&mut g, &named("Tropical Island"), A, Zone::Library);
                if c.id == 37959 {
                    place(&mut g, &c.def, A, BF);
                    place(&mut g, &named("Island"), B, BF);
                    at(&mut g, Step::Upkeep);
                } else {
                    spell(&mut g, c, vec![]);
                }
                choose(&mut g, &mut dm);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(
                    g.object(y).unwrap().zone,
                    if c.id == 71627 { BF } else { Zone::Hand }
                );
                assert_eq!(g.player(A).unwrap().library.len(), 1);
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "lands" => lands(c),
        "types" => types(c),
        "entry" => entry(c),
        _ => unreachable!(),
    }
}
