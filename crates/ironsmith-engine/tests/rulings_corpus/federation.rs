//! Check type-sensitive behavior on both sides of a type change.
use super::Case;
use super::myriad::{act, fund};
use super::*;
use Subtype::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerDeclaration, ColorSet, CombatState, DecisionMaker,
    LegalAction, StackEntry, StaticAbility, Step, Subtype, Supertype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
        ViewCardsContext,
    },
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
const BF: Zone = Zone::Battlefield;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Pick(Option<Target>, usize);
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|x| x.legal)
            .take(c.min.max(1))
            .map(|x| x.id)
            .collect()
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        c.options
            .iter()
            .filter(|x| x.legal)
            .take(c.min.max(1))
            .map(|x| x.index)
            .collect()
    }
    fn view_cards(&mut self, _: &GameState, p: PlayerId, cards: &[ObjectId], _: &ViewCardsContext) {
        if p == A {
            self.1 = self.1.max(cards.len())
        }
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.0.take() {
            assert!(c.requirements[0].legal_targets.contains(&t));
            vec![t]
        } else {
            First.decide_targets(g, c)
        }
    }
}
fn fixture(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(' ',"-"),"faces":[n]})).remove(0)
}
fn body(types: &[Subtype]) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .subtypes(types.to_vec())
        .power_toughness(PowerToughness::fixed(2, 6))
}
fn add(g: &mut GameState, p: PlayerId, types: &[Subtype]) -> ObjectId {
    g.create_object_from_definition(&body(types).build(), p, BF)
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn leave(g: &mut GameState, id: ObjectId) {
    g.move_object_by_effect(id, Zone::Graveyard).unwrap();
    g.refresh_continuous_state().unwrap();
}
// Use a real resolution boundary for leave-duration effects and turn history.
// Raw object moves bypass action observation and its immediate returns.
fn destroy(g: &mut GameState, id: ObjectId) {
    let source = creature(g, "Destroyer", 1, 1);
    g.push_to_stack(StackEntry::ability(
        source,
        A,
        vec![ironsmith::Effect::destroy(
            ironsmith::ChooseSpec::SpecificObject(id),
        )],
    ));
    resolve(g);
    assert!(!g.battlefield.contains(&id));
}
fn resolve(g: &mut GameState) -> usize {
    let mut dm = Pick::default();
    resolve_stack_entry_with(g, &mut dm)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
    dm.1
}
fn spell(g: &mut GameState, d: &CardDefinition, t: Vec<Target>) {
    let x = g.create_object_from_definition(d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(x, A).with_targets(t));
    resolve(g);
}
fn program(g: &mut GameState, id: ObjectId, trig: bool, n: usize, t: Vec<Target>) {
    let o = g.object(id).unwrap();
    let (i, p) = o
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(x) if !trig => Some((i, x.effects.clone())),
            AbilityKind::Triggered(x) if trig => Some((i, x.effects.clone())),
            _ => None,
        })
        .nth(n)
        .expect("printed ability");
    let e = StackEntry::ability(id, A, p)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
        .with_source_snapshot(ironsmith::UnifiedObjectSnapshot::from_object(o, g))
        .with_targets(t);
    g.push_to_stack(e);
}
fn enter(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Zone::Hand);
    g.move_object_by_effect(x, BF).unwrap()
}
fn queue(g: &mut GameState, x: ObjectId, t: Option<Target>) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|v| v.source == x);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pick(t, 0)).unwrap();
    assert_eq!(g.stack.last().unwrap().object_id, x);
}
fn assimilate(c: &Case) {
    let mut g = game();
    let d = body(&[Forest, Dryad])
        .card_types(vec![CardType::Land, CardType::Creature])
        .supertypes(vec![Supertype::Snow])
        .build();
    let x = g.create_object_from_definition(&d, B, BF);
    let st = g.object(x).unwrap().stable_id;
    let src = g.create_object_from_definition(
        &c.def,
        A,
        if matches!(c.id, 26787 | 3992) {
            Zone::Stack
        } else {
            BF
        },
    );
    match c.id {
        66559..=66561 => {
            program(&mut g, src, true, 0, vec![Target::Object(x)]);
            resolve(&mut g);
        }
        7946 => {
            program(&mut g, src, true, 0, vec![Target::Object(x)]);
            resolve(&mut g);
            assert!(g.exile.contains(&g.find_object_by_stable_id(st).unwrap()));
            let other = add(&mut g, B, &[Elf]);
            program(&mut g, src, true, 0, vec![Target::Object(other)]);
            resolve(&mut g);
            assert!(g.battlefield.contains(&other));
        }
        26787 | 66600 => {
            g.move_object_by_effect(x, Zone::Library).unwrap();
            if c.id == 26787 {
                g.push_to_stack(StackEntry::new(src, A));
                resolve(&mut g);
            } else {
                program(&mut g, src, true, 0, vec![Target::Player(B)]);
                resolve(&mut g);
            }
        }
        _ => {
            let gy = if c.id == 3992 {
                destroy(&mut g, x);
                g.find_object_by_stable_id(st).unwrap()
            } else {
                g.move_object_by_effect(x, Zone::Graveyard).unwrap()
            };
            if c.id == 3992 {
                use ironsmith::game_loop::{
                    build_target_assignments,
                    extract_target_requirements_from_program_with_modes as requirements,
                };
                let req = requirements(
                    &g,
                    c.def.spell_effect.as_ref().unwrap(),
                    A,
                    Some(src),
                    None,
                );
                let mut e = StackEntry::new(src, A).with_targets(vec![Target::Object(gy)]);
                e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
                g.push_to_stack(e);
                resolve(&mut g);
            } else if c.id == 4000 {
                program(&mut g, src, true, 0, vec![Target::Player(B)]);
                resolve(&mut g);
                assert!(g.exile.contains(&g.find_object_by_stable_id(st).unwrap()));
                program(&mut g, src, true, 1, vec![]);
                resolve(&mut g);
            } else {
                program(&mut g, src, true, 0, vec![Target::Object(gy)]);
                resolve(&mut g);
            }
        }
    }
    let v = g.find_object_by_stable_id(st).unwrap();
    assert!(g.battlefield.contains(&v));
    assert_eq!(g.current_controller(v), Some(A));
    assert_eq!(g.counter_count(v, PLUS), 1);
    for ty in [CardType::Land, CardType::Creature, CardType::Artifact] {
        assert!(g.current_has_card_type(v, ty));
    }
    assert!(g.current_supertypes(v).unwrap().contains(&Supertype::Snow));
    assert!(
        g.current_has_subtype(v, Forest)
            && g.current_has_subtype(v, Borg)
            && !g.current_has_subtype(v, Dryad)
    );
    if matches!(c.id, 66559 | 66561) {
        let mut ids = vec![st];
        if c.id == 66559 {
            let second = add(&mut g, B, &[Human]);
            ids.push(g.object(second).unwrap().stable_id);
            program(&mut g, src, true, 0, vec![Target::Object(second)]);
            resolve(&mut g);
            assert_eq!(g.current_controller(second), Some(A));
        } else {
            change(&mut g, v, Modification::SetSubtypes(vec![Forest]));
            change(&mut g, v, Modification::SetCardTypes(vec![CardType::Land]));
            change(&mut g, v, Modification::ChangeController(B));
            assert!(
                !g.current_has_subtype(v, Borg) && !g.current_has_card_type(v, CardType::Creature)
            );
        }
        program(&mut g, src, true, 2, vec![]);
        resolve(&mut g);
        for s in ids {
            let z = g.find_object_by_stable_id(s).unwrap();
            assert!(g.battlefield.contains(&z));
            assert_eq!(g.current_controller(z), Some(B));
            assert_eq!(g.counter_count(z, PLUS), 0);
            assert!(!g.current_has_subtype(z, Borg));
        }
        assert_ne!(g.find_object_by_stable_id(st).unwrap(), v);
    }
}
fn federation(c: &Case) {
    for n in if c.id == 56112 {
        vec![4, 5, 9, 10, 14, 15]
    } else {
        vec![4, 5]
    } {
        let mut g = game();
        let d = body(&[Borg, Noble, Brushwagg]).build();
        let b = g.create_object_from_definition(&d, A, BF);
        let ally = add(&mut g, A, &[Human, Noble]);
        add(&mut g, B, &[Elf]);
        for _ in 0..18 {
            g.create_object_from_definition(&d, A, Zone::Library);
        }
        let mut types = vec![Human, Noble];
        if matches!(c.id, 9727 | 35071) {
            types.push(Officer);
        }
        if c.id == 31557 {
            types.push(Scientist);
        }
        if matches!(c.id, 55434 | 56111 | 56112) {
            types.extend([Vulcan, Advisor]);
        }
        let extra = [
            Dog, Cat, Zombie, Coward, Sliver, Goat, Merfolk, Goblin, Kithkin, Wizard, Cleric,
        ];
        if types.len() < n {
            add(&mut g, A, &extra[..n - types.len()]);
        }
        let src = if c.id == 55434 {
            g.create_object_from_definition(&c.def, A, Zone::Hand)
        } else if c.id == 33023 {
            g.create_object_from_definition(&c.def, A, Zone::Stack)
        } else {
            g.create_object_from_definition(&c.def, A, BF)
        };
        match c.id {
            9727 => {
                program(&mut g, src, false, 0, vec![Target::Object(ally)]);
                resolve(&mut g);
                assert_eq!(
                    (g.current_power(ally), g.current_toughness(ally)),
                    (Some(2 + n as i32), Some(6 + n as i32))
                );
            }
            31557 => {
                program(&mut g, src, true, 0, vec![]);
                assert_eq!(resolve(&mut g), n);
                assert_eq!(g.players[0].hand.len(), 1);
            }
            33023 => {
                let y = g.create_object_from_definition(&fixture("Divination"), A, Zone::Graveyard);
                g.push_to_stack(StackEntry::new(src, A).with_targets(vec![Target::Object(y)]));
                resolve(&mut g);
                assert_eq!(g.stack.len(), n);
            }
            35071 => {
                let h = g.create_object_from_definition(&body(&[Faerie]).build(), A, Zone::Hand);
                let key = g.object(h).unwrap().stable_id;
                let step = g
                    .move_object_with_etb_processing_with_dm(h, BF, &mut Pick::default())
                    .unwrap();
                assert!(!step.pending && step.programs.is_empty());
                let f = g.find_object_by_stable_id(key).unwrap();
                assert!(g.battlefield.contains(&f));
                assert_eq!(g.counter_count(f, PLUS), n as u32);
            }
            55434 => {
                let foe = add(&mut g, B, &[Elf]);
                g.turn.active_player = B;
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                g.remove_summoning_sickness(foe);
                let mut combat = CombatState::default();
                ironsmith::apply_attacker_declarations(
                    &mut g,
                    &mut combat,
                    &mut TriggerQueue::new(),
                    &[AttackerDeclaration {
                        creature: foe,
                        target: AttackTarget::Player(A),
                    }],
                )
                .unwrap();
                g.combat = Some(combat);
                let entered = g.move_object_by_effect(src, BF).unwrap();
                queue(&mut g, entered, Some(Target::Object(foe)));
                resolve(&mut g);
                assert_eq!(g.damage_on(foe), n as u32);
            }
            56111 | 56112 => {
                program(&mut g, src, true, 0, vec![]);
                resolve(&mut g);
                assert_eq!(g.players[0].hand.len(), n / 5);
                assert_eq!(g.counter_count(b, PLUS), if n >= 15 { 2 } else { 0 });
            }
            62371 => {
                program(&mut g, src, false, 1, vec![]);
                resolve(&mut g);
                assert_eq!(g.players[0].mana_pool.total(), n as u32);
            }
            _ => unreachable!(),
        }
    }
}
fn many(g: &GameState, id: ObjectId) {
    for t in [
        Kithkin,
        Goblin,
        Merfolk,
        Brushwagg,
        Elf,
        Dwarf,
        Sliver,
        Goat,
        Coward,
        Zombie,
        Shapeshifter,
    ] {
        assert!(g.current_has_subtype(id, t), "missing {t:?}");
    }
}
fn changeling(c: &Case) {
    let mut g = game();
    let ordinary = add(&mut g, A, &[Shapeshifter]);
    assert!(!g.current_has_subtype(ordinary, Goat));
    let x = if matches!(
        c.id,
        14024 | 14034 | 23783 | 24853 | 42534 | 44461 | 44462 | 44465
    ) {
        for zone in [
            Zone::Hand,
            Zone::Library,
            Zone::Exile,
            Zone::Graveyard,
            Zone::Stack,
        ] {
            let y = g.create_object_from_definition(&c.def, A, zone);
            many(&g, y);
        }
        if !matches!(c.id, 44461 | 44462) {
            return;
        }
        let y = g.create_object_from_definition(&fixture("Mirror Entity"), A, BF);
        change(&mut g, y, Modification::AddSubtypes(vec![Cat]));
        let other = add(&mut g, B, &[Human]);
        spell(&mut g, &c.def, vec![Target::Object(other)]);
        assert!(g.current_subtypes(other).unwrap().is_empty());
        y
    } else {
        let old = g.battlefield.clone();
        let src = if c.id == 48548 || c.id == 48552 {
            spell(&mut g, &c.def, vec![Target::Object(ordinary)]);
            None
        } else {
            let s = g.create_object_from_definition(&c.def, A, BF);
            program(
                &mut g,
                s,
                matches!(c.id, 62237 | 62240 | 66543 | 66553),
                if c.name == "Abundant Countryside" {
                    2
                } else {
                    0
                },
                vec![],
            );
            resolve(&mut g);
            Some(s)
        };
        let v = *g
            .battlefield
            .iter()
            .find(|&&id| {
                !old.contains(&id)
                    && g.object(id).unwrap().kind == ironsmith::object::ObjectKind::Token
            })
            .expect("Shapeshifter token");
        if let Some(s) = src {
            if c.id == 41143 {
                many(&g, ordinary);
            }
            leave(&mut g, s);
            assert!(!g.current_has_subtype(ordinary, Goat));
        }
        v
    };
    many(&g, x);
    assert!(g.object_has_ability(x, &StaticAbility::changeling()));
    if matches!(c.id, 253 | 44461) {
        change(&mut g, x, Modification::SetSubtypes(vec![Cat]));
        assert_eq!(g.current_subtypes(x).unwrap(), vec![Cat]);
        assert!(g.object_has_ability(x, &StaticAbility::changeling()));
    }
    if matches!(c.id, 254 | 44462) {
        change(&mut g, x, Modification::RemoveAllAbilities);
        many(&g, x);
        assert!(g.current_abilities(x).unwrap().is_empty());
    }
}
fn layers(c: &Case) {
    let mut g = game();
    let d = body(&[Shapeshifter])
        .with_ability(Ability::static_ability(StaticAbility::changeling()))
        .build();
    let x =
        g.create_object_from_definition(&d, B, if c.id == 76443 { Zone::Graveyard } else { BF });
    many(&g, x);
    match c.id {
        76443 => {
            g.create_object_from_definition(&c.def, A, BF);
            many(&g, x);
            assert!(g.current_abilities(x).unwrap().is_empty());
        }
        14698 => {
            spell(&mut g, &c.def, vec![Target::Player(B)]);
            assert!(g.current_subtypes(x).unwrap().is_empty());
            assert!(g.object_has_ability(x, &StaticAbility::changeling()));
        }
        2003 => {
            let s = g.create_object_from_definition(&c.def, A, BF);
            program(&mut g, s, false, 1, vec![Target::Object(x)]);
            resolve(&mut g);
            assert!(g.current_subtypes(x).unwrap().is_empty());
            change(&mut g, x, Modification::AddSubtypes(vec![Dog]));
            assert_eq!(g.current_subtypes(x).unwrap(), vec![Dog]);
        }
        60406 => {
            g.create_object_from_definition(&d, A, Zone::Library);
            spell(&mut g, &c.def, vec![Target::Object(x)]);
            assert_eq!(g.current_subtypes(x).unwrap(), vec![Snake]);
            assert!(!g.object_has_ability(x, &StaticAbility::changeling()));
        }
        _ => {
            let ordinary = add(&mut g, B, &[Shapeshifter]);
            g.tap(x);
            if c.id == 27561 {
                let s = enter(&mut g, &c.def, A);
                queue(&mut g, s, Some(Target::Object(x)));
                resolve(&mut g);
            } else {
                spell(&mut g, &c.def, vec![Target::Object(x)]);
                assert_eq!(g.current_power(x), Some(5));
                spell(&mut g, &c.def, vec![Target::Object(ordinary)]);
                assert_eq!(g.current_power(ordinary), Some(2));
            }
            assert_eq!(g.current_controller(x), Some(A));
            assert!(!g.is_tapped(x));
        }
    }
}
fn constrict(c: &Case) {
    let mut g = game();
    let victim = if c.id == 12956 {
        body(&[Elf]).protection_from(ColorSet::WHITE)
    } else {
        body(&[Elf])
    }
    .build();
    let v = g.create_object_from_definition(&victim, if c.id == 12959 { A } else { B }, BF);
    if c.id == 12959 {
        g.set_current_controller(v, B).unwrap();
    }
    let st = g.object(v).unwrap().stable_id;
    let lord = if c.id == 12960 {
        enter(&mut g, &c.def, A)
    } else {
        g.create_object_from_definition(&c.def, A, BF)
    };
    let d = body(&[Sliver]).color_indicator(ColorSet::BLUE).build();
    let x = if c.id == 12960 {
        lord
    } else {
        enter(&mut g, &d, A)
    };
    queue(&mut g, x, Some(Target::Object(v)));
    if c.id == 12950 {
        destroy(&mut g, x);
        resolve(&mut g);
        assert!(g.battlefield.contains(&v));
        return;
    }
    resolve(&mut g);
    assert!(g.exile.contains(&g.find_object_by_stable_id(st).unwrap()));
    if c.id == 12958 {
        destroy(&mut g, lord);
        assert!(g.exile.contains(&g.find_object_by_stable_id(st).unwrap()));
    }
    let extra = if c.id == 12951 {
        let z = add(&mut g, B, &[Human]);
        let key = g.object(z).unwrap().stable_id;
        let y = enter(&mut g, &d, A);
        queue(&mut g, y, Some(Target::Object(z)));
        resolve(&mut g);
        Some((y, key))
    } else {
        None
    };
    destroy(&mut g, x);
    assert!(g.stack.is_empty());
    let new = g.find_object_by_stable_id(st).unwrap();
    assert!(g.battlefield.contains(&new));
    assert_eq!(
        g.current_controller(new),
        Some(if c.id == 12959 { A } else { B })
    );
    if let Some((s, key)) = extra {
        assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
        destroy(&mut g, s);
        assert!(
            g.battlefield
                .contains(&g.find_object_by_stable_id(key).unwrap())
        );
    }
}
fn legend(c: &Case) {
    let mut g = game();
    let lord = g.create_object_from_definition(&c.def, A, BF);
    let d = body(&[Sliver])
        .supertypes(vec![Supertype::Legendary])
        .build();
    for p in [A, A, A, B, B] {
        g.create_object_from_definition(&d, p, BF);
    }
    let counts = |g: &GameState, p| {
        g.battlefield
            .iter()
            .filter(|&&id| {
                g.current_controller(id) == Some(p)
                    && g.current_name(id).as_deref() == Some("Witness")
            })
            .count()
    };
    for n in [3, 1] {
        use ironsmith::rules::state_based::{apply_legend_rule_choice, get_legend_rule_specs};
        g.refresh_continuous_state().unwrap();
        let choices = get_legend_rule_specs(&g);
        assert_eq!(choices.len(), 1);
        let (player, spec) = &choices[0];
        assert_eq!(*player, if n == 3 { B } else { A });
        assert_eq!(spec.legends.len(), if n == 3 { 2 } else { 3 });
        apply_legend_rule_choice(&mut g, spec.legends[0]).unwrap();
        assert_eq!(counts(&g, A), n);
        assert_eq!(counts(&g, B), 1);
        if n == 3 {
            leave(&mut g, lord);
        }
    }
}
fn arrival(c: &Case) {
    let mut g = game();
    let d = body(&[Sliver]).build();
    for p in [A, B] {
        g.create_object_from_definition(&d, p, Zone::Library);
    }
    let z = g.create_object_from_definition(&fixture("Sol Ring"), A, BF);
    let p = if matches!(c.id, 17954 | 29904) { B } else { A };
    let x = if p == A {
        enter(&mut g, &c.def, p)
    } else {
        g.create_object_from_definition(&c.def, A, BF);
        enter(&mut g, &d, p)
    };
    queue(
        &mut g,
        x,
        match c.id {
            29903 | 29904 => Some(Target::Object(z)),

            _ => None,
        },
    );
    assert_eq!(g.stack.last().unwrap().controller, p);
    resolve(&mut g);
    if matches!(c.id, 17954 | 17955) {
        assert_eq!(g.player(p).unwrap().hand.len(), 1);
        assert_eq!(g.player(if p == A { B } else { A }).unwrap().hand.len(), 0);
    }
    if matches!(c.id, 29903 | 29904) {
        assert!(
            g.players[0]
                .graveyard
                .iter()
                .any(|&id| g.object(id).unwrap().name == "Sol Ring")
        );
    }
}
fn action(g: &GameState, x: ObjectId, p: PlayerId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
}
fn sliver(c: &Case) {
    let mut g = game();
    let d = body(&[Sliver]).build();
    let x = add(&mut g, A, &[Sliver]);
    let y = add(&mut g, B, &[Sliver]);
    if matches!(c.id, 31189 | 31190 | 60144 | 41891) {
        let l = g.create_object_from_definition(&fixture("Predatory Sliver"), A, BF);
        g.create_object_from_definition(&fixture("Predatory Sliver"), A, BF);
        for _ in 0..2 {
            g.create_object_from_definition(&fixture("Galerider Sliver"), A, BF);
        }
        let v = if c.name == "Hive Stirrings" {
            let old = g.battlefield.clone();
            spell(&mut g, &c.def, vec![]);
            let tokens = g
                .battlefield
                .iter()
                .copied()
                .filter(|id| !old.contains(id))
                .collect::<Vec<_>>();
            assert_eq!(tokens.len(), 2);
            tokens[0]
        } else {
            g.create_object_from_definition(&c.def, A, BF)
        };
        let base = if c.id == 60144 { 2 } else { 1 };
        assert_eq!(g.current_power(v), Some(base + 2));
        assert!(g.object_has_ability(v, &StaticAbility::flying()));
        assert_eq!(g.current_power(y), Some(2));
        change(&mut g, v, Modification::SetSubtypes(vec![Elf]));
        assert_eq!(g.current_power(v), Some(base));
        assert!(!g.object_has_ability(v, &StaticAbility::flying()));
        change(&mut g, l, Modification::SetSubtypes(vec![Elf]));
        assert_eq!(g.current_power(l), Some(1));
        assert_eq!(g.current_power(x), Some(4));
        return;
    }
    let src = g.create_object_from_definition(&c.def, A, BF);
    match c.id {
        14463 => {
            assert!(g.object_has_ability(y, &StaticAbility::shroud()));
            leave(&mut g, src);
            assert!(!g.object_has_ability(y, &StaticAbility::shroud()));
        }
        15417 => {
            g.turn.priority_player = Some(B);
            let a = action(&g, y, B).unwrap();
            act(&mut g, B, a, &mut First).unwrap();
            assert!(!g.battlefield.contains(&y));
            resolve(&mut g);
            assert_eq!((g.players[0].life, g.players[1].life), (20, 23));
        }
        18561 => {
            fund(&mut g, "2");
            let gy = g.move_object_by_effect(x, Zone::Graveyard).unwrap();
            assert!(action(&g, gy, A).is_some());
            leave(&mut g, src);
            assert!(action(&g, gy, A).is_none());
        }
        31195 => {
            let other = add(&mut g, A, &[Elf]);
            assert!(g.current_has_subtype(other, Sliver));
            assert_eq!(g.current_subtypes(x).unwrap(), vec![Sliver]);
            leave(&mut g, src);
            assert!(!g.current_has_subtype(other, Sliver));
            assert!(g.current_has_subtype(x, Sliver));
        }
        40069 => {
            change(&mut g, src, Modification::SetSubtypes(vec![Elf]));
            for t in [src, x] {
                let z = add(&mut g, B, &[Elf]);
                g.push_to_stack(StackEntry::ability(
                    z,
                    B,
                    vec![ironsmith::Effect::deal_damage(
                        2,
                        ironsmith::ChooseSpec::SpecificObject(t),
                    )],
                ));
                resolve(&mut g);
            }
            assert_eq!((g.damage_on(src), g.damage_on(x)), (2, 1));
        }
        42900 => {
            fund(&mut g, "1");
            let a = action(&g, x, A).unwrap();
            act(&mut g, A, a, &mut First).unwrap();
            resolve(&mut g);
            assert!(g.current_has_subtype(x, Sliver));
            assert!(g.current_subtypes(x).unwrap().len() > 1);
        }
        49291 => {
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            g.turn.active_player = B;
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::generate_and_queue_step_triggers(&mut g, &mut q);
            assert_eq!(q.entries.len(), 1);
            assert_eq!(q.entries[0].source, y);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            resolve(&mut g);
            assert_eq!((g.players[0].life, g.players[1].life), (20, 19));
        }
        51280 | 51282 => {
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
            fund(&mut g, "1g");
            let me = g.create_object_from_definition(&c.def, A, Zone::Hand);
            let other = g.create_object_from_definition(&fixture("Metallic Sliver"), A, Zone::Hand);
            let offered = |g: &GameState, id| {
                ironsmith::compute_legal_actions(g, A)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
            };
            change(&mut g, src, Modification::SetSubtypes(vec![Human]));
            assert!(offered(&g, other));
            leave(&mut g, src);
            assert!(!offered(&g, other));
            assert!(offered(&g, me));
        }
        54815 | 54817 => {
            change(&mut g, src, Modification::SetSubtypes(vec![Human]));
            for (card, protect) in [(&d, true), (&d, false), (&c.def, true)] {
                let s = g.create_object_from_definition(card, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(s, A));
                let z = g.create_object_from_definition(&fixture("Counterspell"), B, Zone::Stack);
                g.push_to_stack(StackEntry::new(z, B).with_targets(vec![Target::Object(s)]));
                resolve(&mut g);
                assert_eq!(g.stack.len(), usize::from(protect));
                if protect {
                    resolve(&mut g);
                }
                if g.battlefield.contains(&src) {
                    leave(&mut g, src);
                }
            }
        }
        60155 | 41303 => {
            if c.id == 60155 {
                fund(&mut g, "5");
                let a = action(&g, src, A).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                leave(&mut g, x);
            } else {
                g.add_counters(src, CounterType::Charge, 3).unwrap();
                program(&mut g, src, false, 0, vec![]);
                leave(&mut g, src);
            }
            let old = g.battlefield.clone();
            resolve(&mut g);
            let (ty, n) = if c.id == 60155 {
                (Sliver, 1)
            } else {
                (Borg, 3)
            };
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&v| !old.contains(&v) && g.current_has_subtype(v, ty))
                    .count(),
                n
            );
        }
        60163 => {
            assert_eq!(g.current_power(x), Some(4));
            assert_eq!(g.current_power(y), Some(4));
            assert_eq!(g.current_power(src), Some(9));
            leave(&mut g, x);
            assert_eq!(g.current_power(y), Some(3));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "assimilate" => assimilate(c),
        "federation" => federation(c),
        "change" => changeling(c),
        "layers" => layers(c),
        "constrict" => constrict(c),
        "legend" => legend(c),
        "arrival" => arrival(c),
        "sliver" => sliver(c),
        _ => unreachable!(),
    }
}
