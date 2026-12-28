//! Actual taps and casts exercise source-specific grants and restrictions.
//! Resolution-only cases seed the original payment before copying a spell.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    ChooseSpec, CombatState, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, ObjectKind,
    StackEntry, StaticAbility, Step, Subtype, Supertype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, NumberContext, PartitionContext, SelectObjectsContext},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    special_actions::perform_activate_mana_ability,
};
const BF: Zone = Zone::Battlefield;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn named(n: &str) -> CardDefinition {
    super::subject(&json!({"route":n.to_lowercase().replace(',',"").replace([' ',char::from(39)],"-"),"faces":[n]})).remove(0)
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
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn dummy(g: &mut GameState, owner: PlayerId, zone: Zone, ty: CardType) -> ObjectId {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Witness").card_types(vec![ty]);
    if ty == Creature {
        b = b.power_toughness(PowerToughness::fixed(3, 8));
    }
    g.create_object_from_definition(&b.build(), owner, zone)
}

fn receipt(g: &mut GameState, id: ObjectId, pips: &[(ManaSymbol, u32)]) {
    let obj = g.object_mut(id).unwrap();
    for &(pip, n) in pips {
        obj.mana_spent_to_cast.add(pip, n);
    }
    obj.caster_mana_spent_to_cast = Some(obj.mana_spent_to_cast.total());
}
fn copy(g: &mut GameState, id: ObjectId) -> ObjectId {
    let src = dummy(g, A, Zone::Battlefield, Artifact);
    let before = g.stack.len();
    g.push_to_stack(StackEntry::ability(
        src,
        A,
        vec![Effect::copy_spell_n(ChooseSpec::SpecificObject(id), 1)],
    ));
    resolve(g);
    assert_eq!(g.stack.len(), before + 1);
    let duplicate = g.stack.last().unwrap().object_id;
    assert_eq!(g.object(duplicate).unwrap().kind, ObjectKind::SpellCopy);
    assert_eq!(g.object(duplicate).unwrap().mana_spent_to_cast.total(), 0);
    assert!(g.object(id).unwrap().mana_spent_to_cast.total() > 0);
    duplicate
}
fn bind_targets(g: &GameState, def: &CardDefinition, e: &mut StackEntry) {
    use ironsmith::game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes,
    };
    let req = extract_target_requirements_from_program_with_modes(
        g,
        def.spell_effect.as_ref().unwrap(),
        A,
        Some(e.object_id),
        None,
    );
    e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
    for a in &e.target_assignments {
        for target in &e.targets[a.range.clone()] {
            assert!(
                req.iter()
                    .any(|r| r.spec == a.spec && r.legal_targets.contains(target))
            );
        }
    }
}
#[derive(Default)]
struct Pick {
    scries: Vec<usize>,
    look: Vec<usize>,
}
impl DecisionMaker for Pick {
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        c.min
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_partition(&mut self, _: &GameState, c: &PartitionContext) -> Vec<ObjectId> {
        self.scries.push(c.cards.len());
        vec![]
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut v: Vec<_> = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect();
        self.look.push(v.len());
        v.truncate(c.max.unwrap_or(v.len()));
        v
    }
}
fn cast(g: &mut GameState, d: &CardDefinition, dm: &mut Pick) -> ObjectId {
    g.turn.priority_player = Some(A);
    let x = place(g, d, A, Zone::Hand);
    let k = g.object(x).unwrap().stable_id;
    let action = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
        .expect("payable spell");
    act(g, A, action, dm).unwrap();
    let id = g.find_object_by_stable_id(k).unwrap();
    assert_eq!(g.object(id).unwrap().zone, Zone::Stack);
    id
}
fn finish(g: &mut GameState, id: ObjectId, dm: &mut Pick) -> ObjectId {
    let k = g.object(id).unwrap().stable_id;
    for _ in 0..10 {
        let s = g.stack.last().unwrap().object_id;
        resolve_stack_entry_with(g, dm).unwrap().expect_complete();
        g.refresh_continuous_state().unwrap();
        if s == id {
            return g.find_object_by_stable_id(k).unwrap();
        }
    }
    panic!("spell not reached")
}
fn tap(g: &mut GameState, src: ObjectId, i: usize, dm: &mut Pick) {
    g.remove_summoning_sickness(src);
    perform_activate_mana_ability(g, A, src, i, dm).unwrap();
}
fn make(g: &mut GameState, c: &Case, dm: &mut Pick) {
    let src = place(g, &c.def, A, BF);
    let i = if matches!(c.id, 16356 | 16357 | 8047 | 8048 | 29655) {
        1
    } else if (3375..=3380).contains(&c.id) {
        fund(g, "r");
        2
    } else {
        0
    };
    tap(g, src, i, dm);
}
fn dragon(n: u32, dragon: bool) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .subtypes(vec![if dragon {
            Subtype::Dragon
        } else {
            Subtype::Goblin
        }])
        .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Generic(n as u8)]))
        .power_toughness(PowerToughness::fixed(2, 2))
        .build()
}
fn rider(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        if c.id == 6376 {
            place(&mut g, &named("Mana Reflection"), A, BF);
        }
        make(&mut g, c, &mut dm);
        match c.id {
            3375 | 26191 | 9849 => {
                let orb = c.id == 9849;
                let d = if orb {
                    dragon(1, alt)
                } else if alt {
                    dragon(2, false)
                } else {
                    named("Mind Stone")
                };
                let s = cast(&mut g, &d, &mut dm);
                let x = finish(&mut g, s, &mut dm);
                if !alt {
                    if orb {
                        change(&mut g, x, Modification::SetSubtypes(vec![Subtype::Dragon]));
                        assert!(g.current_has_subtype(x, Subtype::Dragon));
                    } else {
                        let k = place(&mut g, &named("Karn, Silver Golem"), A, BF);
                        stage(&mut g, k, false, 0, vec![Target::Object(x)]);
                        resolve(&mut g);
                    }
                }
                assert!(g.current_is_creature(x));
                assert_eq!(g.object_has_ability(x, &StaticAbility::haste()), alt);
            }
            3376 | 26189 => {
                if c.id == 26189 && !alt {
                    fund(&mut g, "r");
                }
                let d = if alt {
                    dragon(2, false)
                } else {
                    named("Dragon Fodder")
                };
                let s = cast(&mut g, &d, &mut dm);
                finish(&mut g, s, &mut dm);
                let v: Vec<_> = g
                    .battlefield
                    .iter()
                    .copied()
                    .filter(|&x| g.current_is_creature(x))
                    .collect();
                assert_eq!(v.len(), if alt { 1 } else { 2 });
                for x in v {
                    assert_eq!(g.object_has_ability(x, &StaticAbility::haste()), alt);
                }
            }
            3377 | 9848 | 29655 | 3378 | 26192 | 26190 => {
                let split = matches!(c.id, 3378 | 26192);

                let total = if matches!(c.id, 3377 | 3378 | 26192 | 26190) {
                    2
                } else {
                    1
                };
                let count = if split && alt { 2 } else { 1 };
                let mut bodies = vec![];
                for _ in 0..count {
                    let mut d = dragon(if !split && alt { 0 } else { total / count }, true);
                    if !split && alt {
                        d.additional_cost =
                            ironsmith::TotalCost::mana(ManaCost::from_generic(total));
                    }
                    let s = cast(&mut g, &d, &mut dm);
                    assert_eq!(
                        g.object(s).unwrap().mana_spent_to_cast.total(),
                        total / count
                    );
                    let x = finish(&mut g, s, &mut dm);
                    assert!(g.object_has_ability(x, &StaticAbility::haste()));
                    bodies.push(x);
                }
                clean(&mut g);
                for x in bodies {
                    assert_eq!(
                        g.object_has_ability(x, &StaticAbility::haste()),
                        c.id == 29655
                    );
                }
            }
            3380 | 9850 | 34885 | 37999 | 56487 => {
                let n = if c.id == 3380 { 2 } else { 1 };
                let d = CardDefinitionBuilder::new(CardId::new(), "Ordinary purchase")
                    .card_types(vec![if alt { Instant } else { Sorcery }])
                    .mana_cost(ManaCost::from_generic(n))
                    .with_spell_effect(vec![Effect::gain_life(1)])
                    .build();
                let s = cast(&mut g, &d, &mut dm);
                assert_eq!(g.object(s).unwrap().mana_spent_to_cast.total(), n);
                finish(&mut g, s, &mut dm);
                assert_eq!(g.player(A).unwrap().life, 21);
                assert!(dm.scries.is_empty());
            }
            34882 | 34883 | 37997 | 56485 | 6376 | 34884 | 37998 | 56486 => {
                for _ in 0..5 {
                    dummy(&mut g, A, Zone::Library, Land);
                }
                if c.id != 6376 {
                    make(&mut g, c, &mut dm);
                }
                if matches!(c.id, 34884 | 37998 | 56486) && alt {
                    for x in g.battlefield.to_vec() {
                        g.move_object_by_effect(x, Zone::Graveyard).unwrap();
                    }
                }
                let count = if c.id == 6376 && alt { 2 } else { 1 };
                let dragon = dragon(2 / count, alt);
                for _ in 0..count {
                    let s = cast(&mut g, &dragon, &mut dm);
                    let x = finish(&mut g, s, &mut dm);
                    match c.id {
                        34882 | 34883 | 34884 => {
                            assert_eq!(g.counter_count(x, PLUS), if alt { 2 } else { 0 });
                            assert_eq!(g.object_has_ability(x, &StaticAbility::hexproof()), alt);
                        }
                        37997 | 37998 => {
                            assert_eq!(dm.scries, if alt { vec![2, 2] } else { vec![] })
                        }
                        56485 | 56486 => {
                            assert_eq!(g.player(A).unwrap().life, if alt { 24 } else { 20 })
                        }
                        _ => assert_eq!(g.counter_count(x, PLUS), 2 / count),
                    }
                }
            }
            _ => unreachable!(),
        }
    }
}
fn hybrid(c: &Case) {
    use ManaSymbol::*;
    let is_copy = matches!(c.id, 5653 | 9604 | 34278 | 71495 | 18779);
    for alt in [false, true] {
        let mut g = game();
        let a = dummy(&mut g, A, BF, Creature);
        let b = place(&mut g, &named("Ornithopter"), B, BF);
        let (x, y) = match c.id {
            5653 | 5654 => (White, Black),
            9604 | 9605 => (Black, Green),
            34278 | 34280 => (Green, Blue),
            71495 | 71496 => (Blue, Red),
            _ => (Green, White),
        };
        let combat = if c.id == 5653 || c.id == 5654 {
            let (cs, _) = declare(&mut g, a);
            g.combat = Some(cs.clone());
            Some(cs)
        } else {
            None
        };
        if c.id == 18779 {
            g.tap(a);
        }
        let id = place(&mut g, &c.def, A, Zone::Stack);
        let n = c.def.card.mana_value();
        if c.id == 18779 {
            receipt(&mut g, id, &[(Green, 2), (White, 1), (Colorless, n - 3)])
        } else {
            receipt(
                &mut g,
                id,
                &[
                    (x, 1),
                    (y, u32::from(is_copy || alt)),
                    (Colorless, n - 1 - u32::from(is_copy || alt)),
                ],
            )
        }
        let mut e = StackEntry::new(id, A);
        if matches!(c.id, 9604 | 9605) {
            e.targets = vec![Target::Object(b), Target::Object(a)];
            bind_targets(&g, &c.def, &mut e);
        }
        g.push_to_stack(e);
        let copied = is_copy && alt;
        if copied {
            copy(&mut g, id);
        }
        resolve_stack_entry_with(&mut g, &mut Pick::default())
            .unwrap()
            .expect_complete();
        g.refresh_continuous_state().unwrap();
        let first = !copied;
        let second = first && (is_copy || alt);
        match c.id {
            5653 | 5654 => {
                assert_eq!(g.player(A).unwrap().life, if second { 19 } else { 20 });
                let _ = ironsmith::game_loop::execute_combat_damage_step(
                    &mut g,
                    &combat.unwrap(),
                    false,
                );
                assert_eq!(g.player(B).unwrap().life, if first { 20 } else { 17 });
            }
            9604 | 9605 => {
                assert_eq!(g.current_power(b), Some(if first { -3 } else { 0 }));
                assert_eq!(g.current_power(a), Some(if second { 6 } else { 3 }));
            }
            34278 | 34280 => {
                assert_eq!(g.object_has_ability(b, &StaticAbility::flying()), !first);
                assert_eq!(g.object_has_ability(a, &StaticAbility::flying()), second);
            }
            71495 | 71496 => {
                assert_eq!(g.current_power(b), Some(if first { -1 } else { 0 }));
                assert_eq!(g.current_power(a), Some(if second { 4 } else { 3 }));
            }
            _ => {
                assert_eq!(g.player(A).unwrap().life, 22);
                assert_eq!(g.is_tapped(a), copied);
            }
        }
    }
}
fn snow(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        if matches!(c.id, 7923 | 7924 | 7930) {
            let n = if c.id == 7924 { 2 } else { 1 };
            for _ in 0..n {
                place(&mut g, &c.def, A, BF);
            }
            for land in [
                if alt { "Snow-Covered Forest" } else { "Forest" },
                if c.id == 7923 && alt {
                    "Snow-Covered Forest"
                } else if c.id == 7930 {
                    "Snow-Covered Island"
                } else {
                    "Island"
                },
            ] {
                let x = place(&mut g, &named(land), A, BF);
                tap(&mut g, x, 0, &mut dm);
            }
            let id = cast(&mut g, &named("Grizzly Bears"), &mut dm);
            assert_eq!(g.stack.len(), 1 + if alt { n } else { 0 });
            let x = finish(&mut g, id, &mut dm);
            assert_eq!(g.counter_count(x, PLUS), if alt { n as u32 } else { 0 });
            continue;
        }
        let foe = dummy(&mut g, B, BF, Creature);
        if matches!(c.id, 70066 | 70068) {
            // The amount of mana created counts actual snow sources, not
            // just the summarized snow payment on the spell.
            let snowy = c.id == 70066 || alt;
            for i in 0..3 {
                let land = place(
                    &mut g,
                    &named(if snowy && i < 2 {
                        "Snow-Covered Mountain"
                    } else {
                        "Mountain"
                    }),
                    A,
                    BF,
                );
                tap(&mut g, land, 0, &mut dm);
            }
            let id = cast(&mut g, &c.def, &mut dm);
            assert_eq!(
                g.object(id).unwrap().snow_mana_spent_to_cast.total(),
                if snowy { 2 } else { 0 }
            );
            let copied = c.id == 70066 && alt;
            if copied {
                let y = copy(&mut g, id);
                assert_eq!(g.object(y).unwrap().snow_mana_spent_to_cast.total(), 0);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            }
            resolve(&mut g);
            if copied {
                assert_eq!(
                    g.stack.last().unwrap().object_id,
                    id,
                    "original is still pending"
                );
            }
            assert_eq!(g.damage_on(foe), 4);
            assert_eq!(
                g.player(A).unwrap().mana_pool.colorless,
                if snowy && !copied { 2 } else { 0 }
            );
            continue;
        }
        let pip = match c.id {
            6118 | 6122 => ManaSymbol::Blue,
            7128 | 7130 => ManaSymbol::Black,
            57096 | 57097 => ManaSymbol::White,
            _ => ManaSymbol::Red,
        };
        let copied = matches!(c.id, 6118 | 7128 | 57096) && alt;
        let paid = matches!(c.id, 6118 | 7128 | 57096) || alt;
        let amount = if paid { 2 } else { 0 };
        let id = place(&mut g, &c.def, A, Zone::Stack);
        receipt(&mut g, id, &[(pip, c.def.card.mana_value())]);
        g.object_mut(id)
            .unwrap()
            .snow_mana_spent_to_cast
            .add(pip, amount);
        let mut e = StackEntry::new(id, A);
        if matches!(c.id, 57096 | 57097) {
            place(&mut g, &named("Snow-Covered Island"), A, Zone::Library);
        }
        if matches!(c.id, 7128 | 7130) {
            e.chosen_modes = Some(vec![1]);
            place(&mut g, &named("Grizzly Bears"), A, Zone::Graveyard);
            if !paid || copied {
                place(&mut g, &named("Ornithopter"), A, Zone::Graveyard);
            }
        }
        g.push_to_stack(e);
        if copied {
            let x = copy(&mut g, id);
            assert_eq!(g.object(x).unwrap().snow_mana_spent_to_cast.total(), 0);
        }
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        let bonus = paid && !copied;
        match c.id {
            6118 | 6122 => {
                let q = pend(&mut g);
                assert_eq!(q.entries.len(), 1);
                stack(&mut g, q);
                resolve(&mut g);
                assert!(g.is_tapped(foe));
                tick(&mut g);
                assert_eq!(g.is_tapped(foe), bonus);
                tick(&mut g);
                tick(&mut g);
                assert!(!g.is_tapped(foe));
            }
            7128 | 7130 => {
                let name = if bonus {
                    "Grizzly Bears"
                } else {
                    "Ornithopter"
                };
                assert!(
                    g.battlefield
                        .iter()
                        .any(|&x| g.object(x).unwrap().name == name)
                );
                assert_eq!(
                    g.player(A)
                        .unwrap()
                        .graveyard
                        .iter()
                        .filter(|&&x| g.object(x).unwrap().name == "Grizzly Bears")
                        .count(),
                    usize::from(!bonus)
                );
            }
            57096 | 57097 => {
                assert_eq!(g.player(A).unwrap().life, if bonus { 22 } else { 20 });
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            }
            _ => unreachable!(),
        }
    }
}
fn xprice(n: u8) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Variable")
        .card_types(vec![Sorcery])
        .mana_cost(ManaCost::from_symbols(vec![
            ManaSymbol::X,
            ManaSymbol::Generic(n),
        ]))
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build()
}
fn variable(c: &Case) {
    for split in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        let src = place(&mut g, &c.def, A, BF);
        let total = if matches!(c.id, 54929..=54932) { 4 } else { 2 };
        match c.id {
            45085..=45088 => {
                let x = place(&mut g, &named("Forest"), A, BF);
                use ironsmith::ability::ActivatedAbilityRuntimeExt;
                let abs = g.current_abilities(x).unwrap();
                let choices: Vec<_> = abs
                    .iter()
                    .enumerate()
                    .filter_map(|(i, a)| match &a.kind {
                        AbilityKind::Activated(t) if t.is_runtime_mana_ability(&g, x, A) => Some(i),
                        _ => None,
                    })
                    .collect();
                assert_eq!(choices.len(), 2);
                let mut generated = None;
                for i in choices {
                    let mut h = g.clone();
                    tap(&mut h, x, i, &mut dm);
                    if h.player(A).unwrap().mana_pool.total() == 2 {
                        generated = Some(h);
                    }
                }
                g = generated.expect("granted land ability produces two mana");
            }
            54933..=54936 => {
                place(&mut g, &xprice(1), A, Zone::Hand);
                tap(&mut g, src, 1, &mut dm);
            }
            _ => tap(&mut g, src, 0, &mut dm),
        }
        assert_eq!(g.player(A).unwrap().mana_pool.total(), total);
        let bad = place(&mut g, &dragon(1, false), A, Zone::Hand);
        assert!(
            !ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .iter()
                .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==bad))
        );
        let count = if split { 2 } else { 1 };
        for _ in 0..count {
            let s = cast(&mut g, &xprice((total / count) as u8), &mut dm);
            assert_eq!(g.stack.last().unwrap().x_value.unwrap_or(0), 0);
            assert_eq!(
                g.object(s).unwrap().mana_spent_to_cast.total(),
                total / count
            );
            finish(&mut g, s, &mut dm);
        }
        assert_eq!(g.player(A).unwrap().life, 20 + count as i32);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    }
}
fn counterable(g: &GameState, x: ObjectId) -> bool {
    let mut h = g.clone();
    let s = h.new_object_id();
    h.push_to_stack(StackEntry::ability(
        s,
        B,
        vec![Effect::counter(ChooseSpec::SpecificObject(x))],
    ));
    resolve(&mut h);
    !h.stack.iter().any(|e| e.object_id == x)
}
fn color(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let mut dm = Pick::default();
        match c.id {
            46456 => {
                fund(&mut g, if alt { "3ur" } else { "4r" });
                let s = cast(&mut g, &c.def, &mut dm);
                let x = finish(&mut g, s, &mut dm);
                let mut q = pend(&mut g);
                q.entries.retain(|t| t.source == x);
                assert_eq!(q.entries.len(), usize::from(alt));
                if alt {
                    let k = g.object(x).unwrap().stable_id;
                    stack(&mut g, q);
                    resolve(&mut g);
                    let y = g.find_object_by_stable_id(k).unwrap();
                    assert!(g.player(A).unwrap().hand.contains(&y));
                } else {
                    assert!(g.battlefield.contains(&x));
                }
            }
            45618 | 45619 => {
                let x = place(&mut g, &named("Divination"), B, Zone::Stack);
                if alt {
                    receipt(&mut g, x, &[(ManaSymbol::Blue, 3)])
                }
                let controller = if c.id == 45619 { A } else { B };
                g.set_current_controller(x, controller).unwrap();
                g.push_to_stack(StackEntry::new(x, controller));
                let y = place(&mut g, &c.def, A, Zone::Stack);
                let mut e = StackEntry::new(y, A).with_targets(vec![Target::Object(x)]);
                bind_targets(&g, &c.def, &mut e);
                g.push_to_stack(e);
                resolve(&mut g);
                assert_eq!(g.stack.len(), usize::from(alt));
            }
            8047 | 8048 | 16356 | 16357 => {
                let legendary = matches!(c.id, 16356 | 16357);
                let tax = matches!(c.id, 8048 | 16357);

                if alt {
                    make(&mut g, c, &mut dm);
                } else {
                    fund(&mut g, "1");
                }
                let d = CardDefinitionBuilder::new(CardId::new(), "Counter probe").mana_cost(
                    ManaCost::from_symbols(vec![ManaSymbol::Generic(if tax { 0 } else { 1 })]),
                );
                let mut d = if legendary {
                    d.supertypes(vec![Supertype::Legendary])
                        .card_types(vec![Artifact])
                        .build()
                } else {
                    d.card_types(vec![Instant])
                        .with_spell_effect(vec![Effect::gain_life(1)])
                        .build()
                };
                if tax {
                    d.additional_cost = ironsmith::TotalCost::mana(ManaCost::from_generic(1));
                }
                let x = cast(&mut g, &d, &mut dm);
                assert_eq!(g.object(x).unwrap().mana_spent_to_cast.total(), 1);
                assert_eq!(counterable(&g, x), !alt);
                if !tax {
                    let y = copy(&mut g, x);
                    assert!(counterable(&g, y));
                    assert_eq!(counterable(&g, x), !alt);
                }
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "rider" => rider(c),
        "hybrid" => hybrid(c),
        "snow" => snow(c),
        "x" => variable(c),
        "color" => color(c),
        _ => unreachable!(),
    }
}
