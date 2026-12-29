//! A matching name is insufficient. A typed card need not be a creature.
use super::myriad::{act, fund};
use super::*;
use ironsmith::Subtype::{Beast, Dragon, Elemental, Elf, Goblin, Merfolk, Wizard};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    ChooseSpec, ColorSet, CombatState, DecisionMaker, Effect, LegalAction, ManaCost, ObjectFilter,
    PlayerFilter, StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    apply_attacker_declarations, compute_legal_actions,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    cost::TotalCost,
    costs::Cost,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, NumberContext, SelectOptionsContext, TargetsContext},
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
        validate_stack_entry_targets,
    },
    ids::StableId,
    object::AttachmentTarget::Object,
    resolution::ResolutionProgram as Program,
    triggers::Trigger,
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
fn hits(q: &TriggerQueue, x: ObjectId) -> usize {
    q.entries.iter().filter(|e| e.source == x).count()
}
fn key(g: &GameState, id: ObjectId) -> StableId {
    g.object(id).unwrap().stable_id
}
fn now(g: &GameState, s: StableId) -> ObjectId {
    g.find_object_by_stable_id(s).unwrap()
}
fn zone(g: &GameState, s: StableId) -> Zone {
    g.object(now(g, s)).unwrap().zone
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
struct Pick(&'static str, &'static str, Vec<PlayerId>);
impl DecisionMaker for Pick {
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if !c.options.iter().any(|o| o.description == "Elf") {
            return First.decide_options(g, c);
        }
        assert_eq!((c.min, c.max), (1, 1));
        assert!(!c.options.iter().any(|o| o.legal
            && matches!(
                o.description.as_str(),
                "Artifact" | "Legendary" | "Legend" | "Vehicle" | "Cat Warrior"
            )));
        self.2.push(c.player);
        let name = if c.player == A { self.0 } else { self.1 };
        vec![
            c.options
                .iter()
                .find(|o| o.legal && o.description == name)
                .expect("existing creature type")
                .index,
        ]
    }
}
fn finish(g: &mut GameState, n: &'static str) {
    let mut dm = Pick(n, n, vec![]);
    resolve_stack_entry_with(g, &mut dm)
        .unwrap()
        .expect_complete();
    assert_eq!(dm.2, vec![A]);
    g.refresh_continuous_state().unwrap();
}
fn sba(g: &mut GameState) {
    for _ in 0..6 {
        if !ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut First).unwrap() {
            return;
        }
    }
    panic!("attachments not stable")
}
fn watch(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Shuffle observer")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(
            Trigger::player_shuffles_library(PlayerFilter::Specific(p), false, false),
            vec![Effect::gain_life(1)],
        )
        .build();
    g.create_object_from_definition(&d, A, Zone::Battlefield)
}
fn shuffled(g: &mut GameState, x: ObjectId, n: usize) {
    assert_eq!(hits(&pending(g), x), n, "shuffle count");
}
fn cast(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}
fn witness(t: Subtype, yes: bool) -> CardDefinition {
    CardDefinitionBuilder::new(
        CardId::new(),
        if yes {
            "Witness".to_string()
        } else {
            format!("{t} Society")
        },
    )
    .card_types(vec![Creature])
    .mana_cost(ManaCost::from_generic(1))
    .subtypes(vec![if yes { t } else { Subtype::Bear }])
    .power_toughness(PowerToughness::fixed(5, 6))
    .build()
}
fn noncreature(t: Subtype) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Kindred, Enchantment])
        .subtypes(vec![t])
        .mana_cost(ManaCost::from_generic(1))
        .build()
}
fn wizard(c: &Case) {
    for mode in 0..3 {
        let mut g = game();
        let src = put(&mut g, &c.def);
        let d = if mode == 2 {
            noncreature(Wizard)
        } else {
            witness(Wizard, mode == 1)
        };
        let id = g.create_object_from_definition(&d, A, Zone::Hand);
        fund(&mut g, "1");
        let action = cast(&g, id).unwrap();
        act(&mut g, A, action, &mut First).unwrap();
        trigger(&mut g);
        assert_eq!(
            g.stack.iter().filter(|e| e.object_id == src).count(),
            usize::from(mode != 0),
            "cast mode {mode}"
        );
    }
}
// Take a single optional card when there is a legal candidate. A
// minimum-only picker is permitted to take zero when searching "up to".
struct Take;
impl DecisionMaker for Take {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|v| v.legal)
            .take(c.min.max(1).min(c.max.unwrap_or(usize::MAX)))
            .map(|v| v.id)
            .collect()
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if c.min == 0 && c.max > 0 {
            c.options
                .iter()
                .filter(|o| o.legal)
                .take(1)
                .map(|o| o.index)
                .collect()
        } else {
            First.decide_options(g, c)
        }
    }
}
fn take_card(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Take)
        .unwrap()
        .expect_complete();
}
fn search(c: &Case) {
    for yes in [true, false] {
        let mut g = game();
        let t = match c.id {
            68464 => Dragon,
            25201 => Subtype::Eldrazi,
            _ => Subtype::Doctor,
        };
        let d = if c.id == 25201 && yes {
            noncreature(t)
        } else {
            witness(t, yes)
        };
        let x = g.create_object_from_definition(&d, A, Zone::Library);
        let k = key(&g, x);
        match c.id {
            66939 => spell(&mut g, &c.def, vec![]),
            68464 => {
                // Tiamat has an intervening "if you cast it".
                let spell = g.create_object_from_definition(&c.def, A, Zone::Hand);
                fund(&mut g, "2wubrg");
                let a = cast(&g, spell).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                resolve(&mut g);
                trigger(&mut g);
                assert_eq!(g.stack.len(), 1);
                take_card(&mut g);
            }
            _ => {
                let s = put(&mut g, &c.def);
                if c.id == 25365 {
                    unit(&mut g, &[Subtype::Human]);
                    unit(&mut g, &[Wizard]);
                }
                let idx = if c.id == 66820 {
                    0
                } else {
                    c.def
                        .abilities
                        .iter()
                        .filter(|a| {
                            matches!(
                                a.kind,
                                AbilityKind::Triggered(_) | AbilityKind::Activated(_)
                            )
                        })
                        .count()
                        - 1
                };
                use_ability(&mut g, c, s, idx, vec![]);
                resolve(&mut g);
            }
        }
        assert_eq!(
            zone(&g, k),
            if !yes {
                Zone::Library
            } else if c.id == 25365 {
                Zone::Battlefield
            } else {
                Zone::Hand
            }
        );
    }
}
fn count(c: &Case) {
    for yes in [true, false] {
        let mut g = game();
        let w = watch(&mut g, A);
        unit(&mut g, &[Elf]);
        unit(&mut g, &[Elf]);
        put(&mut g, &noncreature(if yes { Elf } else { Goblin }));
        for _ in 0..3 {
            g.create_object_from_definition(&card(&[Goblin]), A, Zone::Library);
        }
        let one = g.create_object_from_definition(
            &card(if yes { &[Elf] } else { &[Goblin] }),
            A,
            Zone::Library,
        );
        let k = key(&g, one);
        let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let e = StackEntry::new(s, A);
        if c.id == 54469 {
            aim(
                &mut g,
                e,
                c.def.spell_effect.as_ref().unwrap(),
                vec![Target::Player(B)],
            );
        } else {
            g.push_to_stack(e);
        }
        finish(&mut g, "Elf");
        let n = if yes { 3 } else { 2 };
        match c.id {
            17467 => assert_eq!(g.player(A).unwrap().hand.len(), n),
            39924 => assert_eq!(g.player(A).unwrap().life, 20 + 2 * n as i32),
            54469 => assert_eq!(g.player(B).unwrap().life, 20 - n as i32),
            36839 => {
                assert_eq!(
                    zone(&g, k),
                    if yes {
                        Zone::Battlefield
                    } else {
                        Zone::Library
                    }
                );
                assert_eq!(g.player(A).unwrap().library.len(), 4 - usize::from(yes));
                shuffled(&mut g, w, 1);
            }
            _ => panic!(),
        }
    }
}
fn boon(c: &Case) {
    for remove in [true, false] {
        let mut g = game();
        let s = put(&mut g, &c.def);
        g.set_chosen_creature_type(s, Elf);
        let x = unit(&mut g, &[Goblin]);
        let k = key(&g, x);
        g.add_counters(x, CounterType::Divinity, 1).unwrap();
        g.refresh_continuous_state().unwrap();
        assert!(g.object_has_ability(x, &StaticAbility::indestructible()));
        g.mark_damage(x, 6);
        sba(&mut g);
        assert!(g.battlefield.contains(&x));
        if remove {
            g.remove_counters(x, CounterType::Divinity, 1, None, None)
                .unwrap();
        } else {
            g.move_object_by_effect(s, Zone::Exile).unwrap();
        }
        sba(&mut g);
        assert_eq!(zone(&g, k), Zone::Graveyard);
    }
}
fn slinza(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            60093 | 60094 => {
                let src = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
                let k = key(&g, src);
                let mut keys = vec![];
                for _ in 0..2 {
                    let x =
                        g.create_object_from_definition(&witness(Beast, true), A, Zone::Graveyard);
                    keys.push(key(&g, x));
                }
                if !yes {
                    g.move_object_by_effect(src, Zone::Battlefield).unwrap();
                    pending(&mut g);
                }
                spell(&mut g, &fixture("Living Death"), vec![]);
                if !yes {
                    assert_eq!(zone(&g, k), Zone::Graveyard);
                } else {
                    let s = now(&g, k);
                    assert_eq!(zone(&g, k), Zone::Battlefield);
                    assert_eq!(hits(&pending(&mut g), s), 3);
                }
                for k in keys {
                    assert_eq!(zone(&g, k), Zone::Battlefield);
                    assert_eq!(g.counter_count(now(&g, k), CounterType::PlusOnePlusOne), 0);
                }
            }
            60095 | 60098 | 60099 => {
                let src = put(&mut g, &c.def);
                let p = if c.id == 60098 && !yes { B } else { A };
                let beast = c.id == 60099 && yes || c.id == 60095 && !yes;
                if c.id == 60095 && yes {
                    put(&mut g, &fixture("Glorious Anthem"));
                }
                let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
                    .card_types(vec![Creature])
                    .subtypes(vec![if beast { Beast } else { Goblin }])
                    .power_toughness(PowerToughness::fixed(if c.id == 60098 { 4 } else { 3 }, 6))
                    .build();
                let x = g.create_object_from_definition(&d, p, Zone::Stack);
                let k = key(&g, x);
                g.push_to_stack(StackEntry::new(x, p));
                resolve(&mut g);
                let x = now(&g, k);
                assert_eq!(
                    g.counter_count(x, CounterType::PlusOnePlusOne),
                    u32::from(beast)
                );
                let high = c.id != 60099 || yes;
                assert_eq!(g.current_power(x), Some(if high { 4 } else { 3 }));
                assert_eq!(hits(&pending(&mut g), src), usize::from(high));
            }
            60100 => {
                let src = put(&mut g, &c.def);
                let target =
                    g.create_object_from_definition(&card(&[Goblin]), B, Zone::Battlefield);
                enter(&mut g, &witness(Elf, true));
                trigger(&mut g);
                assert_eq!(g.stack.len(), 1);
                assert!(g.stack[0].targets.is_empty());
                // Current Oracle has one generic and one hybrid pip.
                fund(&mut g, "1r");
                resolve(&mut g);
                trigger(&mut g);
                assert_eq!(g.stack.len(), 1);
                assert_eq!(g.stack[0].targets, vec![Target::Object(target)]);
                assert_eq!(g.damage_on(src), 0);
                if !yes {
                    g.move_object_by_effect(target, Zone::Exile).unwrap();
                }
                resolve(&mut g);
                assert_eq!(g.damage_on(src), if yes { 2 } else { 0 });
            }
            _ => panic!(),
        }
    }
}
fn mace(c: &Case) {
    for yes in [true, false] {
        let mut g = game();
        let host = unit(&mut g, &[Wizard]);
        let s = put(&mut g, &c.def);
        assert!(g.attach_object_to_target(s, Object(host)));
        if c.id == 44665 && yes {
            put(&mut g, &fixture("Rest in Peace"));
        }
        let mut recipient = None;
        let d = if c.id == 44669 {
            let y = g.create_object_from_definition(&card(&[Elf]), B, Zone::Battlefield);
            let z = g.create_object_from_definition(&card(&[Goblin]), B, Zone::Battlefield);
            recipient = Some(z);
            for x in [host, y] {
                change(
                    &mut g,
                    x,
                    Modification::AddAbility(StaticAbility::protection(
                        ironsmith::ability::ProtectionFrom::Color(ColorSet::WHITE),
                    )),
                );
            }
            change(
                &mut g,
                z,
                Modification::AddAbility(StaticAbility::hexproof()),
            );
            fixture("Holy Strength")
        } else {
            CardDefinitionBuilder::new(CardId::new(), "Witness")
                .card_types(vec![Artifact])
                .with_activated(
                    TotalCost::from_cost(Cost::sacrifice_self()),
                    vec![Effect::gain_life(1)],
                )
                .build()
        };
        let x = g.create_object_from_definition(
            &d,
            if c.id == 44666 && yes { A } else { B },
            Zone::Battlefield,
        );
        if c.id == 44666 && yes {
            g.push_to_stack(StackEntry::ability(
                x,
                B,
                vec![Effect::gain_control_with_duration(
                    ChooseSpec::SpecificObject(x),
                    Until::Forever,
                )],
            ));
            resolve(&mut g);
        }
        if c.id == 44669 {
            assert!(g.attach_object_to_target(x, Object(recipient.unwrap())));
        }
        let k = key(&g, x);
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_controller(x), Some(B));
        if c.id == 44667 {
            g.turn.priority_player = Some(B);
            let a = compute_legal_actions(&g, B)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
                .unwrap();
            act(&mut g, B, a, &mut First).unwrap();
        } else {
            g.push_to_stack(StackEntry::ability(x, B, vec![Effect::sacrifice_source()]));
            resolve(&mut g);
        }
        trigger(&mut g);
        assert_eq!(g.stack.len(), if c.id == 44667 { 2 } else { 1 });
        assert_eq!(g.stack.last().unwrap().object_id, host);
        assert_eq!(
            zone(&g, k),
            if c.id == 44665 && yes {
                Zone::Exile
            } else {
                Zone::Graveyard
            }
        );
        if c.id == 44668 {
            let id = now(&g, k);
            let e = g.move_object_by_effect(id, Zone::Exile).unwrap();
            g.move_object_by_effect(e, Zone::Graveyard).unwrap();
        }
        if c.id == 44669 && !yes {
            change(
                &mut g,
                recipient.unwrap(),
                Modification::AddAbility(StaticAbility::protection(
                    ironsmith::ability::ProtectionFrom::Color(ColorSet::WHITE),
                )),
            );
        }
        struct Pay(bool, usize);
        impl DecisionMaker for Pay {
            fn decide_boolean(&mut self, _: &GameState, ctx: &BooleanContext) -> bool {
                if ctx.player == B {
                    self.1 += 1;
                    self.0 && ctx.can_accept
                } else {
                    ctx.can_accept
                }
            }
        }
        let pay = c.id == 44668 && yes || c.id == 44667 && !yes;
        let mut dm = Pay(pay, 0);
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert_eq!(g.player(B).unwrap().life, if pay { 17 } else { 20 });
        if c.id == 44668 {
            assert_eq!(zone(&g, k), Zone::Graveyard);
            assert!(dm.1 > 0);
        } else if pay || c.id == 44669 && !yes {
            assert_eq!(zone(&g, k), Zone::Graveyard);
        } else {
            assert_eq!(zone(&g, k), Zone::Battlefield);
            assert_eq!(g.current_controller(now(&g, k)), Some(A));
            if let Some(z) = recipient {
                assert_eq!(g.object(now(&g, k)).unwrap().attached_to, Some(Object(z)));
            }
        }
        if c.id == 44667 {
            resolve(&mut g);
            assert_eq!(g.player(B).unwrap().life, if pay { 18 } else { 21 });
        }
    }
}
fn kindred(c: &Case) {
    for yes in [true, false] {
        let mut g = game();
        let t = match c.id {
            10693 => Elemental,
            18696 => Merfolk,
            28785 => Subtype::Pirate,
            _ => Goblin,
        };
        let d = noncreature(if yes { t } else { Elf });
        match c.id {
            10693 => {
                let s = put(&mut g, &c.def);
                enter(&mut g, &d);
                let mut q = pending(&mut g);
                assert_eq!(hits(&q, s), usize::from(yes));
                if yes {
                    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                    resolve(&mut g);
                    assert_eq!(g.player(B).unwrap().life, 20);
                }
            }
            18696 => {
                let s = put(&mut g, &c.def);
                g.tap(s);
                let x = put(&mut g, &d);
                let a = compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==s));
                assert_eq!(a.is_some(), yes);
                if let Some(a) = a {
                    act(&mut g, A, a, &mut First).unwrap();
                    assert!(g.is_tapped(x));
                }
            }
            27658 => {
                let x = put(&mut g, &d);
                let k = key(&g, x);
                let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
                fund(&mut g, "r");
                let a = cast(&g, s);
                assert_eq!(a.is_some(), yes);
                if let Some(a) = a {
                    act(&mut g, A, a, &mut First).unwrap();
                    assert_eq!(zone(&g, k), Zone::Graveyard);
                }
            }
            27671 => {
                let s = put(&mut g, &c.def);
                let x = g.create_object_from_definition(&d, A, Zone::Hand);
                let k = key(&g, x);
                use_ability(&mut g, c, s, 0, vec![]);
                resolve(&mut g);
                assert_eq!(
                    zone(&g, k),
                    if yes { Zone::Battlefield } else { Zone::Hand }
                );
            }
            28785 => {
                let x = g.create_object_from_definition(&witness(t, yes), A, Zone::Graveyard);
                let k = key(&g, x);
                spell(&mut g, &c.def, vec![]);
                assert_eq!(zone(&g, k), if yes { Zone::Hand } else { Zone::Graveyard });
            }
            _ => panic!(),
        }
    }
}
fn cost(c: &Case) {
    let (t, m) = match c.id {
        10291 => (Dragon, "b"),
        10702 => (Goblin, "3b"),
        10722 => (Merfolk, "3u"),
        43843 => (Goblin, "b"),
        61038 => (Elemental, "r"),
        64348 => (Subtype::Giant, "5uu"),
        43268 => (Dragon, "1r"),
        _ => panic!(),
    };
    for yes in [true, false] {
        let mut g = game();
        let x = g.create_object_from_definition(&witness(t, yes), A, Zone::Hand);
        let k = key(&g, x);
        let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
        fund(&mut g, m);
        if matches!(c.id, 10291 | 43268) {
            unit(&mut g, &[Elf]);
        }
        if c.id == 43268 {
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
        }
        let a = cast(&g, s);
        if c.id == 64348 && !yes {
            if let Some(a) = a {
                let result = act(&mut g, A, a, &mut First);
                assert!(
                    result.is_err() || g.stack.is_empty(),
                    "cast completed without a Giant or two extra mana"
                );
            }
            continue;
        }
        assert_eq!(a.is_some(), yes);
        if let Some(a) = a {
            act(&mut g, A, a, &mut First).unwrap();
            assert_eq!(
                zone(&g, k),
                if matches!(c.id, 10702 | 10722) {
                    Zone::Exile
                } else {
                    Zone::Hand
                }
            );
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
    }
}
struct Aim(Vec<Target>);
impl DecisionMaker for Aim {
    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
        self.0.clone()
    }
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        First.decide_boolean(g, c)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && (c.description.starts_with("Choose optional costs")
                    || o.description.to_lowercase().contains("behold")))
        {
            return vec![o.index];
        }
        First.decide_options(g, c)
    }
    fn decide_objects(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        First.decide_objects(g, c)
    }
}
fn dragon(c: &Case) {
    for yes in [true, false] {
        let mut g = game();
        let d = witness(Dragon, yes);
        let x = g.create_object_from_definition(&d, A, Zone::Hand);
        let k = key(&g, x);
        match c.id {
            18171 => {
                let s = enter(&mut g, &c.def);
                assert_eq!(
                    g.counter_count(s, CounterType::PlusOnePlusOne),
                    u32::from(yes)
                );
            }
            65840 => {
                let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
                let key = key(&g, s);
                let src = g.new_object_id();
                g.push_to_stack(StackEntry::ability(
                    src,
                    A,
                    vec![Effect::new(ironsmith::effects::MoveToZoneEffect::new(
                        ChooseSpec::SpecificObject(s),
                        Zone::Battlefield,
                        false,
                    ))],
                ));
                resolve(&mut g);
                assert_eq!(zone(&g, key), Zone::Battlefield);
                assert_eq!(g.is_tapped(now(&g, key)), !yes);
            }
            56159 => {
                enter(&mut g, &c.def);
                trigger(&mut g);
                resolve(&mut g);
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&x| has(&g, x, Subtype::Treasure))
                        .count(),
                    usize::from(yes)
                );
            }
            42407 => {
                let s = put(&mut g, &c.def);
                let b = creature(&mut g, "Support", 7, 8);
                let mut q = attack(&mut g, &[s, b]);
                assert_eq!(hits(&q, s), 1);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                resolve(&mut g);
                assert_eq!(
                    zone(&g, k),
                    if yes { Zone::Battlefield } else { Zone::Hand }
                );
            }
            18185 | 17366 | 47319 | 49044 => {
                let y = g.create_object_from_definition(&card(&[Elf]), B, Zone::Battlefield);
                let z = unit(&mut g, &[Goblin]);
                let (m, ts) = match c.id {
                    18185 => ("1r", vec![Target::Object(y)]),
                    17366 => {
                        let a = g.create_object_from_definition(&card(&[Elf]), B, Zone::Stack);
                        g.push_to_stack(StackEntry::new(a, B));
                        g.player_mut(B).unwrap().mana_pool.colorless = 2;
                        ("1u", vec![Target::Object(a)])
                    }
                    47319 => {
                        attack(&mut g, &[z]);
                        ("1w", vec![Target::Object(z)])
                    }
                    _ => {
                        for _ in 0..2 {
                            g.create_object_from_definition(&d, A, Zone::Library);
                        }
                        ("1g", vec![Target::Object(z), Target::Object(y)])
                    }
                };
                let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
                fund(&mut g, m);
                let a = cast(&g, id).unwrap();
                act(&mut g, A, a, &mut Aim(ts)).unwrap();
                if c.id == 49044 {
                    struct Mill;
                    impl DecisionMaker for Mill {
                        fn decide_partition(
                            &mut self,
                            _: &GameState,
                            c: &ironsmith::decisions::context::PartitionContext,
                        ) -> Vec<ObjectId> {
                            c.cards.iter().map(|t| t.0).collect()
                        }
                    }
                    resolve_stack_entry_with(&mut g, &mut Mill)
                        .unwrap()
                        .expect_complete();
                    assert_eq!(g.player(A).unwrap().library.len(), if yes { 0 } else { 2 });
                } else {
                    resolve(&mut g);
                    match c.id {
                        18185 => assert_eq!(g.damage_on(y), if yes { 5 } else { 3 }),
                        17366 => assert_eq!(g.stack.len(), usize::from(!yes)),
                        _ => assert_eq!(g.player(A).unwrap().life, if yes { 22 } else { 20 }),
                    }
                }
            }
            _ => panic!(),
        }
    }
}
fn zones(c: &Case) {
    for yes in [true, false] {
        let mut g = game();
        match c.id {
            3814 => {
                let s = put(&mut g, &c.def);
                g.set_chosen_creature_type(s, if yes { Subtype::Spirit } else { Elf });
                let thief = put(&mut g, &fixture("Thief of Hope"));
                let key_src = key(&g, thief);
                let x = unit(&mut g, &[Goblin]);
                let k = key(&g, x);
                let src = g.new_object_id();
                g.push_to_stack(StackEntry::ability(
                    src,
                    A,
                    vec![Effect::destroy_all(ObjectFilter::creature())],
                ));
                resolve(&mut g);
                let mut q = pending(&mut g);
                q.entries.retain(|e| e.source_stable_id == key_src);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                assert_eq!(g.stack.len(), usize::from(yes));
                if yes {
                    assert_eq!(g.stack[0].targets, vec![Target::Object(now(&g, k))]);
                    resolve(&mut g);
                    assert_eq!(zone(&g, k), Zone::Hand);
                }
            }
            48854 => {
                put(&mut g, &c.def);
                fund(&mut g, "2");
                let d = witness(Subtype::Phyrexian, false);
                let x = g.create_object_from_definition(&d, A, Zone::Hand);
                let a = cast(&g, x).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                resolve(&mut g);
                g.turn.priority_player = Some(A);
                let y = g.create_object_from_definition(
                    &witness(Subtype::Phyrexian, yes),
                    A,
                    Zone::Hand,
                );
                assert_eq!(cast(&g, y).is_some(), yes);
            }
            49791 => {
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                for t in [Subtype::Angel, Subtype::Demon, Subtype::Devil, Dragon] {
                    let x = if yes {
                        unit(&mut g, &[t, Subtype::Rogue])
                    } else {
                        unit(&mut g, &[Subtype::Rogue])
                    };
                    let req =
                        requirements(&g, c.def.spell_effect.as_ref().unwrap(), A, Some(s), None);
                    assert_eq!(req[0].legal_targets.contains(&Target::Object(x)), !yes);
                }
            }
            62392 => {
                put(&mut g, &c.def);
                let x =
                    g.create_object_from_definition(&witness(Subtype::Angel, yes), A, Zone::Hand);
                assert_eq!(cast(&g, x).is_some(), yes);
            }
            65120 => {
                let control = card(&[Elf]);
                let d = if yes { &c.def } else { &control };
                for z in [
                    Zone::Hand,
                    Zone::Library,
                    Zone::Exile,
                    Zone::Graveyard,
                    Zone::Battlefield,
                    Zone::Stack,
                ] {
                    let x = g.create_object_from_definition(d, A, z);
                    if z == Zone::Stack {
                        g.push_to_stack(StackEntry::new(x, A));
                    }
                    for t in [Subtype::Warrior, Subtype::Rogue, Subtype::Cleric, Wizard] {
                        assert_eq!(has(&g, x, t), yes, "{z:?} {t:?}");
                    }
                }
            }
            65119 => {
                let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
                let k = key(&g, x);
                let mut paid = ironsmith::OptionalCostsPaid::from_costs(&c.def.optional_costs);
                paid.pay_times(0, 1);
                g.object_mut(x).unwrap().optional_costs_paid = paid.clone();
                g.push_to_stack(StackEntry::new(x, A).with_optional_costs_paid(paid));
                resolve(&mut g);
                trigger(&mut g);
                let x = now(&g, k);
                if yes {
                    change(&mut g, x, Modification::AddSubtypes(vec![Goblin]));
                }
                let y = g.create_object_from_definition(&card(&[Goblin]), A, Zone::Library);
                let t = key(&g, y);
                let mut control = g.clone();
                take_card(&mut control);
                let expected = if yes { Zone::Hand } else { Zone::Library };
                assert_eq!(zone(&control, t), expected, "source still present");
                g.move_object_by_effect(x, Zone::Exile).unwrap();
                take_card(&mut g);
                assert_eq!(zone(&g, t), expected, "source gone");
            }
            _ => panic!(),
        }
    }
}
fn reunion(c: &Case) {
    struct Behold(bool);
    impl DecisionMaker for Behold {
        fn decide_number(&mut self, _: &GameState, ctx: &NumberContext) -> u32 {
            1u32.clamp(ctx.min, ctx.max)
        }
        fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
            self.0 && c.can_accept
        }
        fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
            if let Some(o) = c.options.iter().find(|o| o.legal && o.description == "Elf") {
                return vec![o.index];
            }
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description.to_lowercase().contains("behold"))
            {
                return if self.0 {
                    vec![o.index]
                } else if c.min == 0 {
                    vec![]
                } else {
                    First.decide_options(g, c)
                };
            }
            First.decide_options(g, c)
        }
        fn decide_objects(
            &mut self,
            g: &GameState,
            c: &ironsmith::decisions::context::SelectObjectsContext,
        ) -> Vec<ObjectId> {
            if self.0 && c.max == Some(2) {
                return c
                    .candidates
                    .iter()
                    .filter(|v| v.legal)
                    .take(2)
                    .map(|v| v.id)
                    .collect();
            }
            First.decide_objects(g, c)
        }
    }
    for count in 0..=2 {
        for matching in [true, false] {
            let mut g = game();
            let chosen = witness(Elf, true);
            for i in 0..2 {
                let d = if matching || i == 0 || c.id == 10452 {
                    chosen.clone()
                } else if c.id == 10453 {
                    noncreature(Elf)
                } else {
                    witness(Elf, false)
                };
                g.create_object_from_definition(
                    &d,
                    A,
                    if i < count {
                        Zone::Hand
                    } else {
                        Zone::Battlefield
                    },
                );
            }
            let candidate = if c.id == 10452 && !matching {
                witness(Elf, false)
            } else {
                chosen.clone()
            };
            let x = g.create_object_from_definition(&candidate, A, Zone::Library);
            let k = key(&g, x);
            let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, "1g");
            let a = cast(&g, s).unwrap();
            let result = act(&mut g, A, a, &mut Behold(true));
            if !matching && c.id != 10452 && result.is_err() {
                // No legal pair for the optional payment. The unenhanced
                // spell must still be castable and put a card into hand.
                let mut game2 = game();
                let target = game2.create_object_from_definition(&chosen, A, Zone::Library);
                let key2 = key(&game2, target);
                let src = game2.create_object_from_definition(&c.def, A, Zone::Hand);
                fund(&mut game2, "1g");
                let normal = cast(&game2, src).unwrap();
                act(&mut game2, A, normal, &mut Behold(false)).unwrap();
                take_card(&mut game2);
                assert_eq!(zone(&game2, key2), Zone::Hand);
                continue;
            }
            result.unwrap();
            take_card(&mut g);
            assert_eq!(
                zone(&g, k),
                if matching {
                    Zone::Battlefield
                } else {
                    Zone::Hand
                },
                "{count} from hand, match={matching}"
            );
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "slinza" => slinza(c),
        "mace" => mace(c),
        "wizard" => wizard(c),
        "search" => search(c),
        "count" => count(c),
        "boon" => boon(c),
        "kindred" => kindred(c),
        "cost" => cost(c),
        "dragon" | "exhale" => dragon(c),
        "zones" => zones(c),
        "reunion" => reunion(c),
        _ => panic!(),
    }
}
