//! Creature-type choices, replacement effects and shared-type comparisons.
use super::myriad::{act, fund};
use super::*;
use ironsmith::Subtype::{Cat, Elf, Goblin, Human, Shaman, Vampire, Warrior, Wizard};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::{Artifact, Creature, Land},
    ColorSet, CombatState, DecisionMaker, Effect, LegalAction, ManaCost, ObjectFilter, StackEntry,
    StaticAbility, Step, Subtype, Supertype, Target, TriggerQueue, Until,
    apply_attacker_declarations, compute_legal_actions,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{SelectOptionsContext, TargetsContext},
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
fn pt(g: &GameState, id: ObjectId) -> (i32, i32) {
    (
        g.calculated_power(id).unwrap(),
        g.calculated_toughness(id).unwrap(),
    )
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
fn only(g: &GameState, x: ObjectId, types: &[Subtype]) {
    let found: Vec<_> = g
        .current_subtypes(x)
        .unwrap()
        .into_iter()
        .filter(Subtype::is_creature_type)
        .collect();
    assert_eq!(found.len(), types.len(), "{found:?}");
    for t in types {
        assert!(found.contains(t), "{found:?} lacks {t:?}");
    }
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
fn choice(c: &Case) {
    let mut g = game();
    let owner = if c.id == 49278 { B } else { A };
    let x = g.create_object_from_definition(&card(&[Elf]), owner, Zone::Battlefield);
    let y = g.create_object_from_definition(&card(&[Goblin]), owner, Zone::Battlefield);
    let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let k = key(&g, s);
    g.push_to_stack(StackEntry::new(s, A));
    finish(&mut g, "Elf");
    let s = now(&g, k);
    assert_eq!(g.chosen_creature_type(s), Some(Elf));
    match c.id {
        12927 => only(&g, y, &[Elf]),
        76253 => only(&g, y, &[Goblin, Elf]),
        41882 | 41883 | 68760 => {
            assert!(has(&g, s, Elf));
            if c.id != 68760 {
                let z = enter(&mut g, &card(&[Elf]));
                assert_eq!(g.counter_count(z, CounterType::PlusOnePlusOne), 1);
            }
        }
        53911 => {
            g.update_cant_effects();
            assert!(
                ironsmith::targeting::can_target_object(&g, y, x, A).is_legal(),
                "Goblin does not have protection"
            );
            assert!(
                !ironsmith::targeting::can_target_object(&g, s, x, A).is_legal(),
                "Human Riders do have protection"
            );
        }
        71811 => {
            for (ty, yes) in [(Elf, true), (Goblin, false)] {
                let d = CardDefinitionBuilder::new(CardId::new(), "Spell")
                    .card_types(vec![Creature])
                    .subtypes(vec![ty])
                    .mana_cost(ManaCost::from_generic(2))
                    .power_toughness(PowerToughness::fixed(2, 2))
                    .build();
                let id = g.create_object_from_definition(&d, A, Zone::Hand);
                assert_eq!(
                    compute_legal_actions(&g, A)
                        .unwrap()
                        .iter()
                        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id)),
                    yes
                );
            }
        }
        _ => {
            let delta = match c.id {
                2077 | 11388 | 46191 | 46192 => 2,
                49278 => -1,
                _ => 1,
            };
            assert_eq!(pt(&g, x), (2 + delta, 6 + delta));
            assert_eq!(pt(&g, y), (2, 6));
        }
    }
}
fn entry(c: &Case) {
    for active in [false, true] {
        let mut g = game();
        let naban = c.id == 44305;
        if naban {
            let s = put(&mut g, &fixture("Arcane Adaptation"));
            g.set_chosen_creature_type(s, Wizard);
        } else {
            put(&mut g, &fixture("Bramblewood Paragon"));
        }
        if active {
            let s = put(&mut g, &c.def);
            if !matches!(c.id, 44305 | 41141) {
                g.set_chosen_creature_type(s, Warrior);
            }
        }
        let d = CardDefinitionBuilder::new(CardId::new(), "Bear")
            .card_types(vec![Creature])
            .subtypes(vec![Subtype::Bear])
            .power_toughness(PowerToughness::fixed(2, 2))
            .with_trigger(
                Trigger::this_enters_battlefield(),
                vec![Effect::gain_life(1)],
            )
            .build();
        let x = enter(&mut g, &d);
        if naban {
            assert!(has(&g, x, Wizard));
            assert_eq!(hits(&pending(&mut g), x), 1 + usize::from(active));
        } else {
            assert_eq!(has(&g, x, Warrior), active);
            assert_eq!(
                g.counter_count(x, CounterType::PlusOnePlusOne),
                u32::from(active)
            );
        }
    }
}
fn empty(c: &Case) {
    for chosen in [false, true] {
        let mut g = game();
        let s = put(&mut g, &c.def);
        if chosen {
            g.set_chosen_creature_type(s, Elf);
        }
        let none = enter(&mut g, &card(&[]));
        assert_eq!(hits(&pending(&mut g), s), 0);
        let elf = enter(&mut g, &card(&[Elf]));
        if c.id == 36823 {
            fund(&mut g, "1w");
            g.refresh_continuous_state().unwrap();
            assert_eq!(
                compute_legal_actions(&g, A)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==s)),
                chosen
            );
        } else {
            assert_eq!(hits(&pending(&mut g), s), usize::from(chosen));
            if c.id == 36832 {
                assert_eq!(hits(&attack(&mut g, &[none, elf]), s), usize::from(chosen));
            }
        }
    }
}
fn simultaneous(c: &Case) {
    for ty in [Goblin, Elf] {
        let mut g = game();
        let a = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
        let k = key(&g, a);
        let x = g.create_object_from_definition(&card(&[ty]), A, Zone::Graveyard);
        let t = key(&g, x);
        let s = g.create_object_from_definition(&fixture("Open the Vaults"), A, Zone::Stack);
        g.push_to_stack(StackEntry::new(s, A));
        finish(&mut g, "Elf");
        let a = now(&g, k);
        assert_eq!(zone(&g, k), Zone::Battlefield);
        assert_eq!(zone(&g, t), Zone::Battlefield);
        assert_eq!(g.chosen_creature_type(a), Some(Elf));
        assert_eq!(hits(&pending(&mut g), a), usize::from(ty == Elf));
    }
}
fn conspire(c: &Case) {
    let mut g = game();
    let x = unit(&mut g, &[Goblin, Warrior]);
    let s = put(&mut g, &c.def);
    g.set_chosen_creature_type(s, Subtype::Wall);
    g.refresh_continuous_state().unwrap();
    only(&g, x, &[Subtype::Wall]);
    match c.id {
        12925 => {
            let d = fixture("Goblin King");
            let lord = put(&mut g, &d);
            let y = g.create_object_from_definition(&card(&[Goblin]), B, Zone::Battlefield);
            only(&g, lord, &[Subtype::Wall]);
            assert_eq!(pt(&g, x), (2, 6));
            assert_eq!(pt(&g, y), (3, 7));
        }
        12926 => {
            for ty in [Artifact, Land] {
                let d = CardDefinitionBuilder::new(CardId::new(), "Animate")
                    .card_types(vec![ty])
                    .power_toughness(PowerToughness::fixed(2, 4))
                    .build();
                let z = put(&mut g, &d);
                assert!(!has(&g, z, Subtype::Wall));
                change(&mut g, z, Modification::AddCardTypes(vec![Creature]));
                only(&g, z, &[Subtype::Wall]);
            }
        }
        12928 => {
            assert!(!g.object_has_ability(x, &StaticAbility::defender()));
            attack(&mut g, &[x]);
            assert!(g.is_tapped(x));
        }
        12929 => {
            for z in [
                Zone::Hand,
                Zone::Library,
                Zone::Graveyard,
                Zone::Exile,
                Zone::Stack,
            ] {
                let t = g.create_object_from_definition(&card(&[Elf, Wizard]), A, z);
                if z == Zone::Stack {
                    g.push_to_stack(StackEntry::new(t, A));
                }
                only(&g, t, &[Subtype::Wall]);
                let b = g.create_object_from_definition(&card(&[Elf, Wizard]), B, z);
                only(&g, b, &[Elf, Wizard]);
            }
        }
        _ => panic!(),
    }
}
fn blood(c: &Case) {
    for matched in [false, true] {
        let mut g = game();
        let v = unit(&mut g, &[Vampire]);
        let gob = unit(&mut g, &[Goblin]);
        let h = unit(&mut g, &[Human]);
        let d = match c.id {
            45061 => fixture("Goblin King"),
            45062 if matched => fixture("Hungry Lynx"),
            45062 => {
                put(&mut g, &fixture("Hungry Lynx"));
                card(&[Cat])
            }
            45064 => fixture("Mikaeus, the Unhallowed"),
            _ => card(&[Cat, Warrior]),
        };
        let x = g.create_object_from_definition(&d, B, Zone::Battlefield);
        let s = g.create_object_from_definition(
            &c.def,
            A,
            if c.id == 45065 {
                Zone::Hand
            } else {
                Zone::Stack
            },
        );
        if c.id == 45065 {
            if !matched {
                g.remove_summoning_sickness(v);
            } else {
                g.set_summoning_sick(v);
            }
            fund(&mut g, "2bb");
            struct Aim(ObjectId);
            impl DecisionMaker for Aim {
                fn decide_targets(&mut self, _: &GameState, t: &TargetsContext) -> Vec<Target> {
                    assert!(
                        t.requirements[0]
                            .legal_targets
                            .contains(&Target::Object(self.0))
                    );
                    vec![Target::Object(self.0)]
                }
            }
            let a = compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==s))
                .unwrap();
            act(&mut g, A, a, &mut Aim(x)).unwrap();
            assert!(g.is_tapped(v));
        } else {
            aim(
                &mut g,
                StackEntry::new(s, A),
                c.def.spell_effect.as_ref().unwrap(),
                vec![Target::Object(x)],
            );
        }
        assert_eq!(g.current_controller(x), Some(B));
        let n = match c.id {
            45062 => "Rat",
            45061 if matched => "Goblin",
            45064 if matched => "Human",
            45066 if !matched => "Warrior",
            _ if matched => "Cat",
            _ => "Elf",
        };
        finish(&mut g, n);
        assert_eq!(g.current_controller(x), Some(A));
        match c.id {
            45061 => {
                assert_eq!(g.current_name(x).unwrap(), "Goblin King");
                assert_eq!(has(&g, x, Vampire), matched);
                assert_eq!(pt(&g, v).0, if matched { 3 } else { 2 });
                assert_eq!(pt(&g, gob).0, if matched { 2 } else { 3 });
            }
            45062 => {
                let r = unit(&mut g, &[Subtype::Rat]);
                g.refresh_continuous_state().unwrap();
                g.update_cant_effects();
                assert_eq!(ironsmith::targeting::can_target_object(&g, x, r, A).is_legal(), matched);
                assert_eq!(ironsmith::targeting::can_target_object(&g, x, v, A).is_legal(), !matched);
            }
            45064 => {
                assert_eq!(pt(&g, h).0, if matched { 3 } else { 2 });
                assert_eq!(pt(&g, v).0, if matched { 2 } else { 3 });
            }
            45066 if !matched => only(&g, x, &[Cat, Vampire]),
            _ if matched => only(&g, x, &[Vampire, Warrior]),
            _ => only(&g, x, &[Cat, Warrior]),
        }
    }
}
fn shape(c: &Case) {
    let mut g = game();
    if matches!(c.id, 42903..=42905 | 44469) {
        let x = put(&mut g, &c.def);
        if c.id == 44469 {
            only(&g, x, &[]);
            assert!(g.current_is_creature(x));
        } else {
            for t in [
                Elf,
                Wizard,
                Cat,
                Subtype::Eldrazi,
                Subtype::Illusion,
                Subtype::Wall,
            ] {
                assert!(has(&g, x, t));
            }
            assert!(!has(&g, x, Subtype::Forest));
            if c.id == 42903 {
                change(&mut g, x, Modification::SetSubtypes(vec![Elf]));
                only(&g, x, &[Elf]);
            }
            if c.id == 42904 {
                change(&mut g, x, Modification::RemoveAllAbilities);
                assert!(has(&g, x, Warrior) && has(&g, x, Elf));
            }
        }
    } else {
        let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
            .card_types(vec![Creature, Artifact])
            .supertypes(vec![Supertype::Legendary])
            .color_indicator(ColorSet::BLACK)
            .power_toughness(PowerToughness::fixed(2, 6))
            .subtypes(vec![Elf, Wizard])
            .flying()
            .build();
        let x = put(&mut g, &d);
        let t = Target::Object(x);
        match c.id {
            7631 | 46749 | 71492 => {
                let s = put(&mut g, &c.def);
                use_ability(&mut g, c, s, 0, vec![t]);
                if c.id == 71492 {
                    finish(&mut g, "Cat");
                    only(&g, x, &[Cat]);
                } else {
                    resolve(&mut g);
                    if c.id == 7631 {
                        only(&g, x, &[Subtype::Coward]);
                        use_ability(&mut g, c, s, 1, vec![t]);
                        resolve(&mut g);
                        only(&g, x, &[Warrior]);
                    } else {
                        assert_eq!(pt(&g, x), (3, 3));
                        only(&g, x, &[Subtype::Frog]);
                        assert!(g.object_has_ability(x, &StaticAbility::flying()));
                    }
                }
            }
            19558 | 44460 => {
                spell(
                    &mut g,
                    &c.def,
                    vec![if c.id == 19558 { Target::Player(A) } else { t }],
                );
                only(&g, x, &[]);
                change(&mut g, x, Modification::AddSubtypes(vec![Cat]));
                only(&g, x, &[Cat]);
            }
            _ => {
                spell(&mut g, &c.def, vec![t]);
                let (ts, col) = match c.id {
                    15190 => (vec![Subtype::Dragon, Subtype::Illusion], ColorSet::BLUE),
                    18249 => (vec![Subtype::Dragon], ColorSet::RED.union(ColorSet::BLUE)),
                    26792 => (vec![Subtype::Elephant], ColorSet::GREEN),
                    70116 => (vec![Subtype::Weird], ColorSet::RED),
                    70168 => (vec![Subtype::Frog], ColorSet::BLUE),
                    _ => panic!(),
                };
                only(&g, x, &ts);
                assert_eq!(g.current_colors(x), Some(col));
            }
        }
        assert!(g.current_has_supertype(x, Supertype::Legendary));
        assert!(g.current_has_card_type(x, Artifact));
    }
}
fn bidding(c: &Case) {
    for same in [true, false] {
        let mut g = game();
        let mut keys = vec![];
        for p in [A, B] {
            for t in [Elf, Goblin, Cat] {
                if c.id == 48208 && p == B && t == Goblin {
                    continue;
                }
                let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
                    .card_types(vec![Creature])
                    .subtypes(vec![t])
                    .power_toughness(PowerToughness::fixed(1, 3))
                    .with_trigger(
                        Trigger::enters_battlefield(ObjectFilter::creature(), None),
                        vec![Effect::gain_life(1)],
                    )
                    .build();
                let id = g.create_object_from_definition(&d, p, Zone::Graveyard);
                keys.push((
                    key(&g, id),
                    if c.id == 7272 {
                        p == A && t == Elf
                    } else {
                        t == Elf || (!same && t == Goblin)
                    },
                ));
            }
        }
        let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(s, A));
        let mut dm = Pick("Elf", if same { "Elf" } else { "Goblin" }, vec![]);
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert_eq!(dm.2, if c.id == 7272 { vec![A] } else { vec![A, B] });
        let n = keys.iter().filter(|e| e.1).count();
        let q = pending(&mut g);
        for (k, yes) in keys {
            assert_eq!(
                zone(&g, k),
                if yes {
                    Zone::Battlefield
                } else {
                    Zone::Graveyard
                }
            );
            if yes && c.id == 48209 {
                assert_eq!(hits(&q, now(&g, k)), n);
            }
        }
    }
}
fn counts(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            12108 | 58233 => {
                let s = put(&mut g, &c.def);
                let x = unit(&mut g, &[Elf, Shaman]);
                let y = unit(&mut g, &[Elf, Warrior]);
                let z = unit(&mut g, &[Goblin, Shaman]);
                let w = unit(&mut g, &[Subtype::Elemental]);
                let a = unit(
                    &mut g,
                    if yes {
                        &[Elf, Shaman, Warrior, Goblin, Subtype::Elemental]
                    } else {
                        &[]
                    },
                );
                let ids = [x, y, z, w, a];
                if c.id == 58233 {
                    let mut q = attack(&mut g, &ids);
                    assert_eq!(hits(&q, s), 5);
                    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                    for _ in 0..5 {
                        resolve(&mut g);
                    }
                }
                for (x, b) in ids.into_iter().zip(if yes {
                    [3, 2, 2, 1, 4]
                } else {
                    [2, 1, 1, 0, 0]
                }) {
                    assert_eq!(pt(&g, x), (2 + b, if c.id == 12108 { 6 + b } else { 6 }));
                }
            }
            39175 => {
                unit(&mut g, &[Elf, Warrior]);
                unit(
                    &mut g,
                    if yes {
                        &[Elf, Wizard]
                    } else {
                        &[Goblin, Wizard]
                    },
                );
                let x = enter(&mut g, &c.def);
                trigger(&mut g);
                assert_eq!(g.stack.len(), usize::from(yes));
                if yes {
                    resolve(&mut g);
                }
                assert_eq!(
                    g.counter_count(x, CounterType::PlusOnePlusOne),
                    u32::from(yes)
                );
            }
            40608 => {
                put(&mut g, &c.def);
                unit(&mut g, &[Goblin]);
                enter(&mut g, &card(if yes { &[Wizard, Warrior] } else { &[] }));
                trigger(&mut g);
                assert_eq!(g.stack.len(), 1);
                resolve(&mut g);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), u32::from(yes));
            }
            74750 => {
                let d = card(&[Elf]);
                let x = g.create_object_from_definition(&d, A, Zone::Graveyard);
                for _ in 0..2 {
                    g.create_object_from_definition(&d, A, Zone::Graveyard);
                }
                let mut short = g.clone();
                short.move_object_by_effect(x, Zone::Exile).unwrap();
                enter(&mut short, &c.def);
                assert!(pending(&mut short).entries.is_empty());
                enter(&mut g, &c.def);
                trigger(&mut g);
                assert_eq!(g.stack.len(), 1);
                g.move_object_by_effect(x, Zone::Exile).unwrap();
                if yes {
                    g.create_object_from_definition(&d, A, Zone::Graveyard);
                }
                resolve(&mut g);
                assert_eq!(g.player(A).unwrap().life, if yes { 25 } else { 20 });
            }
            5377 | 59555 => {
                let x = enter(&mut g, &c.def);
                let mut q = pending(&mut g);
                assert_eq!(hits(&q, x), 1);
                struct Opp;
                impl DecisionMaker for Opp {
                    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
                        vec![Target::Player(B)]
                    }
                }
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Opp).unwrap();
                if !yes {
                    g.move_object_by_effect(x, Zone::Exile).unwrap();
                }
                let ty = if c.id == 5377 { Wizard } else { Elf };
                unit(&mut g, &[ty, Warrior]);
                unit(&mut g, &[ty, Shaman]);
                unit(&mut g, &[Goblin, Warrior]);
                resolve(&mut g);
                assert_eq!(g.player(B).unwrap().life, if yes { 17 } else { 18 });
            }
            _ => panic!(),
        }
    }
}
fn typemagic(c: &Case) {
    for elf in [false, true] {
        let mut g = game();
        let e = unit(&mut g, &[Elf]);
        let gob = unit(&mut g, &[Goblin]);
        let victim = unit(&mut g, &[Wizard]);
        if c.id == 13220 {
            attack(&mut g, &[victim]);
        }
        let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let entry = StackEntry::new(s, A);
        if matches!(c.id, 14079 | 36836) {
            g.push_to_stack(entry);
        } else {
            aim(
                &mut g,
                entry,
                c.def.spell_effect.as_ref().unwrap(),
                vec![Target::Object(victim)],
            );
        }
        unit(&mut g, &[Elf, Warrior]);
        finish(&mut g, if elf { "Elf" } else { "Goblin" });
        let n = if elf { 2 } else { 1 };
        match c.id {
            14079 => {
                assert_eq!(pt(&g, e).0, if elf { 2 } else { -1 });
                assert_eq!(pt(&g, gob).0, if elf { -1 } else { 2 });
                let z = enter(&mut g, &card(&[Wizard]));
                assert_eq!(pt(&g, z), (2, 6));
            }
            36836 => {
                assert_eq!(g.battlefield.contains(&e), elf);
                assert_eq!(g.battlefield.contains(&gob), !elf);
                assert!(!g.battlefield.contains(&victim));
            }
            47690 => assert_eq!(pt(&g, victim), (2 - n, 6 - n)),
            _ => assert_eq!(g.damage_on(victim), n as u32),
        }
    }
}
fn matches_type(c: &Case) {
    for matched in [false, true] {
        let mut g = game();
        let src = put(&mut g, &c.def);
        let host = unit(
            &mut g,
            if c.id == 30405 && !matched {
                &[]
            } else if c.id == 30403 {
                &[Goblin]
            } else {
                &[Cat, Wizard]
            },
        );
        if c.id == 30403 {
            change(&mut g, host, Modification::SetSubtypes(vec![Cat, Wizard]));
        }
        if c.id != 16661 {
            assert!(g.attach_object_to_target(src, Object(host)));
        }
        let next = g.create_object_from_definition(
            &card(if matched || c.id == 16661 {
                &[Elf, Wizard]
            } else {
                &[Elf, Warrior]
            }),
            A,
            Zone::Library,
        );
        let k = key(&g, next);
        let skip = g.create_object_from_definition(&card(&[Goblin]), A, Zone::Library);
        match c.id {
            9449 | 16661 => {
                if c.id == 16661 {
                    g.player_mut(A).unwrap().library.reverse();
                }
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(Step::Upkeep);
                let mut q = TriggerQueue::new();
                ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
                assert_eq!(hits(&q, src), 1);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            }
            12834 | 12835 => {
                let mut q = attack(&mut g, &[host]);
                assert_eq!(hits(&q, src), 1);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                if c.id == 12835 {
                    g.move_object_by_effect(host, Zone::Exile).unwrap();
                }
            }
            _ => {
                g.move_object_by_effect(host, Zone::Graveyard).unwrap();
                trigger(&mut g);
                assert_eq!(g.stack.len(), 1);
            }
        }
        if c.id == 16661 {
            struct Decline;
            impl DecisionMaker for Decline {}
            resolve_stack_entry_with(&mut g, &mut Decline)
                .unwrap()
                .expect_complete();
            assert_eq!(g.player(A).unwrap().library, vec![next, skip]);
            assert!(g.stack.is_empty());
        } else {
            if c.id == 9449 {
                struct Recruit(ObjectId);
                impl DecisionMaker for Recruit {
                    fn decide_boolean(
                        &mut self,
                        _: &GameState,
                        c: &ironsmith::decisions::context::BooleanContext,
                    ) -> bool {
                        c.can_accept
                    }
                    fn decide_objects(
                        &mut self,
                        g: &GameState,
                        c: &ironsmith::decisions::context::SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        if c.candidates.iter().any(|o| o.id == self.0 && o.legal) {
                            vec![self.0]
                        } else {
                            First.decide_objects(g, c)
                        }
                    }
                }
                resolve_stack_entry_with(&mut g, &mut Recruit(next))
                    .unwrap()
                    .expect_complete();
            } else {
                resolve(&mut g);
            }
            assert_eq!(
                zone(&g, k),
                if !matched {
                    Zone::Library
                } else if c.id == 9449 {
                    Zone::Battlefield
                } else {
                    Zone::Hand
                }
            );
            assert!(g.player(A).unwrap().library.contains(&skip));
            assert_eq!(
                g.player(A).unwrap().library.len(),
                if matched { 1 } else { 2 }
            );
        }
    }
}
fn pair(c: &Case) {
    for shared in [false, true] {
        let mut g = game();
        let x = unit(&mut g, &[Elf, Wizard]);
        let y = unit(
            &mut g,
            if c.id != 14357 && c.id != 54330 && shared {
                &[Elf, Warrior]
            } else {
                &[Goblin, Warrior]
            },
        );
        match c.id {
            14357 => {
                let s = put(&mut g, &c.def);
                let id = g.create_object_from_definition(
                    &card(if shared { &[Elf, Warrior] } else { &[Elf, Cat] }),
                    A,
                    Zone::Hand,
                );
                let k = key(&g, id);
                let a = compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==s))
                    .unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                assert!(g.is_tapped(x) && g.is_tapped(y));
                resolve(&mut g);
                assert_eq!(
                    zone(&g, k),
                    if shared {
                        Zone::Battlefield
                    } else {
                        Zone::Hand
                    }
                );
            }
            54330 => {
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                aim(
                    &mut g,
                    StackEntry::new(s, A),
                    c.def.spell_effect.as_ref().unwrap(),
                    vec![Target::Object(x), Target::Object(y)],
                );
                if shared {
                    change(&mut g, y, Modification::AddSubtypes(vec![Wizard]));
                    assert!(has(&g, x, Wizard) && has(&g, y, Wizard));
                }
                assert_eq!(
                    validate_stack_entry_targets(&g, &g.stack[0]).unwrap().2,
                    shared
                );
                resolve(&mut g);
                for z in [x, y] {
                    assert_eq!(g.damage_on(z), if shared { 0 } else { 2 });
                }
            }
            _ => {
                let s = put(&mut g, &c.def);
                fund(&mut g, "4");
                let a = compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==s));
                assert_eq!(a.is_some(), shared);
                if let Some(a) = a {
                    act(&mut g, A, a, &mut First).unwrap();
                    assert_eq!(g.stack[0].targets.len(), 2);
                    if c.id == 57268 {
                        g.move_object_by_effect(y, Zone::Exile).unwrap();
                    }
                    let blocker =
                        g.create_object_from_definition(&card(&[Goblin]), B, Zone::Battlefield);
                    let mut ctrl = g.clone();
                    ctrl.stack.clear();
                    resolve(&mut g);
                    for (mut state, allowed) in [(ctrl, true), (g, false)] {
                        attack(&mut state, &[x]);
                        state.turn.step = Some(Step::DeclareBlockers);
                        let mut combat = state.combat.clone().unwrap();
                        assert_eq!(
                            ironsmith::combat_state::declare_blockers(
                                &state,
                                &mut combat,
                                vec![(blocker, x)]
                            )
                            .is_ok(),
                            allowed
                        );
                    }
                }
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "choice" => choice(c),
        "entry" => entry(c),
        "empty" => empty(c),
        "simultaneous" => simultaneous(c),
        "conspire" => conspire(c),
        "blood" => blood(c),
        "shape" => shape(c),
        "bidding" => bidding(c),
        "counts" => counts(c),
        "match" => matches_type(c),
        "pair" => pair(c),
        "typemagic" => typemagic(c),
        _ => panic!(),
    }
}
