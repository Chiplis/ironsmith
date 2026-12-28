//! Compare type, actual card name, control and zone across rules checkpoints.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, AttackerInfo,
    CardType::*,
    CastingMethod, ChooseSpec, Color, ColorSet, CombatState, DecisionMaker, Effect, LegalAction,
    ManaCost, ObjectKind, PlayerFilter, StackEntry, Step, Subtype, Supertype, Target, TriggerQueue,
    Until, apply_attacker_declarations, compute_legal_actions,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{SelectOptionsContext, TargetsContext},
    game_loop::{
        build_target_assignments, execute_combat_damage_step,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, queue_combat_damage_triggers, resolve_stack_entry_with,
        try_drain_pending_trigger_events, validate_stack_entry_targets,
    },
    ids::StableId,
    object::AttachmentTarget::{Object, Player},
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
    fn decide_objects(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        let _ = g;
        c.candidates
            .iter()
            .filter(|t| t.legal)
            .take(c.max.unwrap_or(usize::MAX))
            .map(|t| t.id)
            .collect()
    }
    fn decide_boolean(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::BooleanContext,
    ) -> bool {
        let _ = g;
        c.can_accept
    }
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
fn sba(g: &mut GameState) {
    ironsmith::game_loop::check_and_apply_sbas_with(g, &mut TriggerQueue::new(), &mut First)
        .unwrap();
    g.refresh_continuous_state().unwrap();
}
fn cast(g: &mut GameState, d: &CardDefinition, target: Target, bestow: bool) -> ObjectId {
    let spell = g.create_object_from_definition(d, A, Zone::Stack);
    let mut e = StackEntry::new(spell, A);
    if bestow {
        g.object_mut(spell).unwrap().apply_bestow_cast_overlay();
        e = e.with_casting_method(CastingMethod::Alternative(0));
    }
    g.object_mut(spell).unwrap().ensure_aura_cast_spell_effect();
    let p = g
        .object(spell)
        .unwrap()
        .spell_effect
        .as_deref()
        .unwrap()
        .clone();
    aim(g, e, &p, vec![target]);
    spell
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
fn enchant(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let x = put(g, d);
    assert!(g.attach_object_to_target(x, Player(p)));
    g.refresh_continuous_state().unwrap();
    x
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
fn curse(c: &Case) {
    let mut g = game();
    let t = cast(&mut g, &c.def, Target::Player(A), false);
    let k = key(&g, t);
    resolve(&mut g);
    let x = now(&g, k);
    assert_eq!(g.object(x).unwrap().attached_to, Some(Player(A)));
    assert!(
        has(&g, x, Subtype::Curse)
            && Subtype::Curse.is_enchantment_subtype()
            && !Subtype::Curse.is_creature_type()
    );
    let y = enchant(&mut g, &c.def, B);
    let other = enchant(&mut g, &fixture("Paradox Haze"), A);
    // Only actual Curses attached to the Orb's controller are destroyed.
    enter(&mut g, &fixture("Witchbane Orb"));
    trigger(&mut g);
    assert_eq!(g.stack.len(), 1);
    resolve(&mut g);
    assert_eq!(zone(&g, k), Zone::Graveyard);
    assert!(g.battlefield.contains(&y) && g.battlefield.contains(&other));
}
fn cartouche(c: &Case) {
    for yes in [true, false] {
        let mut g = game();
        let t = put(&mut g, &fixture("Trial of Strength"));
        let k = key(&g, t);
        let x = unit(&mut g, &[]);
        let y = unit(&mut g, &[]);
        let d = if yes || c.id == 9932 {
            c.def.clone()
        } else {
            fixture("Holy Strength")
        };
        let a = cast(&mut g, &d, Target::Object(x), false);
        let ak = key(&g, a);
        resolve(&mut g);
        let a = now(&g, ak);
        assert_eq!(g.object(a).unwrap().attached_to, Some(Object(x)));
        let mut q = pending(&mut g);
        if c.id == 9932 {
            let z = if yes { y } else { x };
            q.entries.retain(|e| e.source == a);
            struct Aim(ObjectId);
            impl DecisionMaker for Aim {
                fn decide_targets(&mut self, _: &GameState, r: &TargetsContext) -> Vec<Target> {
                    assert!(
                        r.requirements[0]
                            .legal_targets
                            .contains(&Target::Object(self.0))
                    );
                    vec![Target::Object(self.0)]
                }
            }
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Aim(z)).unwrap();
            resolve(&mut g);
            assert_eq!(g.counter_count(z, CounterType::MinusOneMinusOne), 1);
            assert_eq!(
                g.counter_count(if yes { x } else { y }, CounterType::MinusOneMinusOne),
                0
            );
        } else {
            assert_eq!(has(&g, a, Subtype::Cartouche), yes);
            from(&mut g, q, t, usize::from(yes));
            if yes {
                resolve(&mut g);
            }
            assert_eq!(
                zone(&g, k),
                if yes { Zone::Hand } else { Zone::Battlefield }
            );
        }
    }
}
fn combat_damage(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    let mut co = CombatState::default();
    for &x in ids {
        co.attackers.push(AttackerInfo {
            creature: x,
            target: AttackTarget::Player(B),
        });
    }
    g.combat = Some(co.clone());
    let ev = execute_combat_damage_step(g, &co, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn combat(c: &Case) {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.turn_number = 2;
    let s = enchant(&mut g, &c.def, B);
    let a = unit(&mut g, &[]);
    let b = unit(&mut g, &[]);
    if c.id == 14760 {
        change(&mut g, s, Modification::ChangeController(PlayerId(2)));
        assert_eq!(g.current_controller(s), Some(PlayerId(2)));
    }
    let q = combat_damage(&mut g, &[a, b]);
    from(&mut g, q, s, 2);
    if c.id == 14760 {
        resolve(&mut g);
        resolve(&mut g);
        for x in [a, b] {
            assert_eq!(g.counter_count(x, CounterType::PlusOnePlusOne), 1);
        }
    }
}
fn blood(c: &Case) {
    for copies in 0..=2 {
        for p in [A, B] {
            let mut g = game();
            for _ in 0..copies {
                enchant(&mut g, &c.def, B);
            }
            let d = CardDefinitionBuilder::new(CardId::new(), "Source")
                .card_types(vec![Creature])
                .power_toughness(PowerToughness::fixed(2, 6));
            let d = if p == A {
                d.lifelink().build()
            } else {
                d.build()
            };
            let x = g.create_object_from_definition(&d, p, Zone::Battlefield);
            g.push_to_stack(StackEntry::ability(
                x,
                p,
                vec![Effect::deal_damage(2, ChooseSpec::SpecificPlayer(B))],
            ));
            resolve(&mut g);
            let n = 2 << copies;
            if p == A {
                assert_eq!(g.player(B).unwrap().life, 20 - n);
                assert_eq!(g.player(A).unwrap().life, 20 + n);
                combat_damage(&mut g, &[x]);
                assert_eq!(g.player(B).unwrap().life, 20 - 2 * n);
            } else {
                assert_eq!(g.player(B).unwrap().life, 20 - n);
                assert_eq!(g.player(A).unwrap().life, 20);
            }
        }
    }
}
fn triggered(c: &Case) {
    for yes in [true, false] {
        let mut g = game();
        let s = if c.id == 40073 {
            put(&mut g, &c.def)
        } else {
            enchant(&mut g, &c.def, if c.id == 14711 { A } else { B })
        };
        let d = card(&[]);
        match c.id {
            14696 | 14697 | 14801 => {
                let land = c.id == 14801;
                let z = if land { fixture("Forest") } else { d };
                let x = g.create_object_from_definition(
                    &z,
                    B,
                    if land { Zone::Hand } else { Zone::Battlefield },
                );
                let k = key(&g, x);
                g.move_object_by_effect(
                    x,
                    if land {
                        Zone::Battlefield
                    } else {
                        Zone::Graveyard
                    },
                )
                .unwrap();
                trigger(&mut g);
                assert_eq!(g.stack.len(), 1);
                if !yes {
                    let y = now(&g, k);
                    g.move_object_by_effect(y, Zone::Exile).unwrap();
                }
                resolve(&mut g);
                let tokens: Vec<_> = g
                    .battlefield
                    .iter()
                    .copied()
                    .filter(|&t| g.object(t).unwrap().kind == ObjectKind::Token)
                    .collect();
                assert_eq!(tokens.len(), 1);
                assert_eq!(g.current_controller(tokens[0]), Some(A));
                assert!(has(
                    &g,
                    tokens[0],
                    if land {
                        Subtype::Zombie
                    } else {
                        Subtype::Spider
                    }
                ));
                if !land {
                    assert_eq!(zone(&g, k), Zone::Exile);
                }
            }
            14711 | 14712 => {
                let p = if c.id == 14711 { A } else { B };
                if p == A {
                    g.lose_life(A, 19);
                }
                for _ in 0..2 {
                    g.create_object_from_definition(&d, p, Zone::Library);
                }
                g.push_to_stack(StackEntry::ability(s, p, vec![Effect::draw(2)]));
                resolve(&mut g);
                trigger(&mut g);
                assert_eq!(g.stack.len(), 2);
                if !yes {
                    g.move_object_by_effect(s, Zone::Exile).unwrap();
                }
                for _ in 0..2 {
                    resolve(&mut g);
                    sba(&mut g);
                }
                assert_eq!(g.player(A).unwrap().life, if p == A { 1 } else { 24 });
                assert_eq!(g.player(B).unwrap().life, if p == A { 20 } else { 16 });
            }
            14742 => {
                let other = enchant(&mut g, &c.def, B);
                let bad = g.create_object_from_definition(&c.def, A, Zone::Library);
                let badk = key(&g, bad);
                let d = fixture("Curse of Thirst");
                for _ in 0..2 {
                    g.create_object_from_definition(&d, A, Zone::Library);
                }
                if yes {
                    g.create_object_from_definition(
                        &fixture("Curse of Predation"),
                        A,
                        Zone::Library,
                    );
                }
                let mut q = upkeep(&mut g, A);
                assert_eq!(hits(&q, s) + hits(&q, other), 2);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                resolve(&mut g);
                resolve(&mut g);
                assert_eq!(zone(&g, badk), Zone::Library);
                let mut names = std::collections::HashSet::new();
                for &x in &g.battlefield {
                    if x != s && x != other {
                        assert_eq!(g.object(x).unwrap().attached_to, Some(Player(B)));
                        assert!(names.insert(g.current_name(x).unwrap()));
                    }
                }
                assert_eq!(names.len(), 1 + usize::from(yes));
            }
            14743 | 14776 | 14763 => {
                let origin = if c.id == 14743 {
                    Zone::Graveyard
                } else {
                    Zone::Library
                };
                let x = g.create_object_from_definition(&d, B, origin);
                let k = key(&g, x);
                let q = upkeep(&mut g, if yes { B } else { A });
                from(&mut g, q, s, usize::from(yes));
                if yes {
                    resolve(&mut g);
                }
                assert_eq!(
                    zone(&g, k),
                    if !yes {
                        origin
                    } else if c.id == 14743 {
                        Zone::Exile
                    } else if c.id == 14776 {
                        Zone::Graveyard
                    } else {
                        Zone::Battlefield
                    }
                );
                if yes && c.id == 14763 {
                    assert_eq!(g.current_controller(now(&g, k)), Some(A));
                }
            }
            14761 | 14762 => {
                for _ in 0..2 {
                    g.create_object_from_definition(&d, A, Zone::Library);
                }
                let q = upkeep(&mut g, B);
                if c.id == 14761 {
                    struct PickPlayer;
                    impl DecisionMaker for PickPlayer {
                        fn decide_targets(
                            &mut self,
                            _: &GameState,
                            r: &TargetsContext,
                        ) -> Vec<Target> {
                            assert_eq!(r.player, A);
                            assert!(!r.requirements[0].legal_targets.contains(&Target::Player(B)));
                            vec![Target::Player(A)]
                        }
                    }
                    let mut q = q;
                    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut PickPlayer).unwrap();
                    assert_eq!(g.stack[0].targets, vec![Target::Player(A)]);
                } else {
                    from(&mut g, q, s, 1);
                }
                enchant(
                    &mut g,
                    &fixture("Curse of Predation"),
                    if yes { B } else { A },
                );
                resolve(&mut g);
                if c.id == 14761 {
                    assert_eq!(g.player(A).unwrap().hand.len(), 1 + usize::from(yes));
                } else {
                    assert_eq!(g.player(B).unwrap().life, if yes { 18 } else { 19 });
                }
            }
            40073 => {
                let a = enchant(&mut g, &fixture("Curse of Predation"), A);
                if yes {
                    g.create_object_from_definition(
                        &fixture("Leyline of Sanctity"),
                        B,
                        Zone::Battlefield,
                    );
                }
                for _ in 0..2 {
                    g.create_object_from_definition(&d, A, Zone::Library);
                }
                let q = upkeep(&mut g, A);
                from(&mut g, q, s, 1);
                assert!(g.stack[0].targets.is_empty());
                resolve(&mut g);
                assert_eq!(g.object(a).unwrap().attached_to, Some(Player(B)));
                assert_eq!(g.player(A).unwrap().hand.len(), 2);
            }
            _ => panic!(),
        }
    }
}
fn activated(g: &GameState, s: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==s))
}
fn casting(c: &Case) {
    for yes in [true, false] {
        for ty in [Creature, Artifact, Enchantment] {
            let mut g = game();
            let p = if c.id == 14774 && !yes { B } else { A };
            g.turn.active_player = p;
            g.turn.priority_player = Some(p);
            let d = CardDefinitionBuilder::new(CardId::new(), "Probe")
                .card_types(vec![ty])
                .mana_cost(ManaCost::from_generic(1))
                .power_toughness(PowerToughness::fixed(2, 3))
                .color_indicator(ColorSet::RED)
                .supertypes(if yes {
                    vec![Supertype::Legendary]
                } else {
                    vec![]
                })
                .build();
            let cast_one = |g: &mut GameState| {
                let x = g.create_object_from_definition(&d, p, Zone::Hand);
                g.player_mut(p).unwrap().mana_pool.colorless = 1;
                g.turn.priority_player = Some(p);
                let a = compute_legal_actions(g, p)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
                    .unwrap();
                act(g, p, a, &mut First).unwrap();
                trigger(g);
            };
            if c.id == 14754 && yes {
                cast_one(&mut g);
                resolve(&mut g);
            }
            let s = if c.id == 14754 {
                enchant(&mut g, &c.def, p)
            } else {
                put(&mut g, &c.def)
            };
            if c.id == 14774 {
                g.set_chosen_color(s, Color::Red);
            }
            g.create_object_from_definition(&d, p, Zone::Library);
            cast_one(&mut g);
            let n = yes || c.id == 14774;
            assert_eq!(g.stack.len(), 1 + usize::from(n));
            if n {
                assert_eq!(g.stack.last().unwrap().object_id, s);
                resolve(&mut g);
            }
            match c.id {
                14754 => assert_eq!(g.player(A).unwrap().life, if yes { 18 } else { 20 }),
                14774 => assert_eq!(g.player(p).unwrap().life, 19),
                _ => assert_eq!(g.player(p).unwrap().hand.len(), usize::from(yes)),
            }
        }
    }
}
fn names(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    if c.id == 70056 {
        g.move_object_by_effect(x, Zone::Graveyard).unwrap();
        trigger(&mut g);
        resolve(&mut g);
        put(&mut g, &c.def);
        assert_eq!(g.battlefield.len(), 2);
    } else {
        let other = fixture(match c.id {
            5049 => "Balthor the Defiled",
            21271 => "Ertai, the Corrupted",
            21272 => "Ertai, Wizard Adept",
            35859 => "Kamahl, Fist of Krosa",
            46100 => "Oath of Gideon",
            46113 | 46117 | 46132 => "Oath of Chandra",
            48985 => "Pia and Kiran Nalaar",
            77009 => "Zurgo Helmsmasher",
            68955 => "Tolsimir Wolfblood",
            _ => panic!(),
        });
        let y = put(&mut g, &other);
        assert_ne!(g.current_name(x), g.current_name(y));
        if c.id == 68955 {
            use_ability(&mut g, c, x, 0, vec![]);
            resolve(&mut g);
            g.push_to_stack(StackEntry::ability(y, A, ability(&other, 0)));
            resolve(&mut g);
            assert_eq!(g.battlefield.len(), 4);
        }
    }
    for &x in &g.battlefield {
        assert!(g.current_has_supertype(x, Supertype::Legendary));
    }
    assert!(specs(&g).is_empty());
    put(&mut g, &c.def);
    assert_eq!(specs(&g).len(), 1);
}
fn legend(c: &Case) {
    let mut g = game();
    match c.id {
        35747 | 45214 => {
            let x = put(&mut g, &c.def);
            let y = creature(&mut g, "Small", 2, 2);
            let z = creature(&mut g, "Big", 3, 3);
            assert_eq!(g.current_toughness(y), Some(1));
            put(&mut g, &c.def);
            assert_eq!(g.current_toughness(y), Some(0));
            assert_eq!(specs(&g).len(), 1);
            sba(&mut g);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
            assert!(!g.battlefield.contains(&y));
            assert!(g.battlefield.contains(&z));
            assert_eq!(g.current_toughness(z), Some(2));
            let _ = x;
        }
        38586 => {
            let d = card(&[]);
            let a = g.create_token_object_from_definition(&d, A, Zone::Battlefield);
            let b = g.create_token_object_from_definition(&d, A, Zone::Battlefield);
            assert!(specs(&g).is_empty());
            put(&mut g, &c.def);
            assert_eq!(specs(&g).len(), 1);
            sba(&mut g);
            assert_ne!(g.battlefield.contains(&a), g.battlefield.contains(&b));
        }
        42530..=42532 => {
            let s = put(&mut g, &c.def);
            let d = legend_body();
            let ids = [put(&mut g, &d), put(&mut g, &d), put(&mut g, &d)];
            sba(&mut g);
            assert!(ids.iter().all(|x| g.battlefield.contains(x)));
            g.move_object_by_effect(s, Zone::Exile).unwrap();
            assert_eq!(specs(&g).len(), 1);
            keep(&mut g, ids[1]).unwrap();
            assert_eq!(g.battlefield.len(), 1);
            assert!(g.battlefield.contains(&ids[1]));
            assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
        }
        46763 | 46764 => {
            let x = unit(&mut g, &[]);
            let y = unit(&mut g, &[]);
            let a = put(&mut g, &c.def);
            assert!(g.attach_object_to_target(a, Object(x)));
            assert!(specs(&g).is_empty());
            if c.id == 46764 {
                sba(&mut g);
                assert!(g.battlefield.contains(&x) && g.battlefield.contains(&y));
                assert!(g.battlefield.contains(&a));
                return;
            }
            let b = put(&mut g, &c.def);
            assert!(g.attach_object_to_target(b, Object(y)));
            assert_eq!(specs(&g).len(), 2);
            sba(&mut g);
            assert_eq!(g.battlefield.len(), 2);
            let (host, aura) = if g.battlefield.contains(&x) {
                (x, a)
            } else {
                (y, b)
            };
            assert_eq!(g.object(aura).unwrap().attached_to, Some(Object(host)));
        }
        61593 | 61594 => {
            let s = put(&mut g, &c.def);
            let d = legend_body();
            let x = put(&mut g, &d);
            let y = put(
                &mut g,
                &make("Legend", &[Creature], &[Subtype::Spider], true),
            );
            assert!(specs(&g).is_empty());
            let z = put(&mut g, &d);
            let list = specs(&g);
            assert_eq!(list.len(), 1);
            let group = &list[0].1.legends;
            assert!(group.contains(&x) && group.contains(&z) && !group.contains(&y));
            keep(&mut g, x).unwrap();
            assert!(g.battlefield.contains(&y));
            g.move_object_by_effect(s, Zone::Exile).unwrap();
            assert_eq!(specs(&g).len(), 1);
        }
        _ => panic!(),
    }
}
fn sac(c: &Case) {
    let mut g = game();
    let s = put(&mut g, &c.def);
    if c.id == 26309 {
        g.remove_summoning_sickness(s);
        fund(&mut g, "u");
        let other = put(&mut g, &c.def);
        let mut q = TriggerQueue::new();
        ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut q).unwrap();
        assert_eq!(g.battlefield.len(), 1);
        let remaining = g.battlefield[0];
        assert!(remaining == s || remaining == other);
        g.remove_summoning_sickness(remaining);
        assert!(activated(&g, remaining).is_none());
        unit(&mut g, &[]);
        assert!(activated(&g, remaining).is_some());
    } else {
        let d = legend_body();
        let x = put(&mut g, &d);
        let y = put(&mut g, &d);
        keep(&mut g, x).unwrap();
        assert!(!g.battlefield.contains(&y));
        assert_eq!(hits(&pending(&mut g), s), 0);
        if matches!(c.id, 59024 | 65129 | 65256) {
            let a = creature(&mut g, "One", 1, 2);
            let b = creature(&mut g, "Two", 2, 0);
            g.mark_damage(a, 2);
            sba(&mut g);
            assert!(!g.battlefield.contains(&a) && !g.battlefield.contains(&b));
            g.push_to_stack(StackEntry::ability(
                x,
                B,
                vec![Effect::sacrifice_player(
                    ironsmith::ObjectFilter::creature(),
                    1,
                    PlayerFilter::Specific(A),
                )],
            ));
            resolve(&mut g);
            assert!(g.battlefield.contains(&x) && g.battlefield.contains(&s));
        } else {
            g.push_to_stack(StackEntry::ability(x, A, vec![Effect::sacrifice_source()]));
            resolve(&mut g);
            assert_eq!(hits(&pending(&mut g), s), 1);
        }
    }
}
fn special(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let s = put(&mut g, &c.def);
        match c.id {
            4686 => {
                g.create_object_from_definition(
                    &make("Legend", if yes { &[Land] } else { &[Artifact] }, &[], true),
                    B,
                    Zone::Battlefield,
                );
                let b = g.create_object_from_definition(&card(&[]), B, Zone::Battlefield);
                attack(&mut g, &[s]);
                g.turn.step = Some(Step::DeclareBlockers);
                let mut co = g.combat.clone().unwrap();
                assert_eq!(
                    ironsmith::combat_state::declare_blockers(&g, &mut co, vec![(b, s)]).is_ok(),
                    !yes
                );
            }
            5233 => {
                if yes {
                    put(&mut g, &c.def);
                }
                let x = enter(&mut g, &legend_body());
                let y = enter(&mut g, &card(&[]));
                assert_eq!(
                    g.counter_count(x, CounterType::PlusOnePlusOne),
                    1 + u32::from(yes)
                );
                assert_eq!(g.counter_count(y, CounterType::PlusOnePlusOne), 0);
            }
            30765 => {
                let x = unit(&mut g, &[]);
                assert!(g.attach_object_to_target(s, Object(x)));
                let y = enter(&mut g, &legend_body());
                trigger(&mut g);
                assert_eq!(g.stack.len(), 1);
                if !yes {
                    g.move_object_by_effect(y, Zone::Exile).unwrap();
                }
                resolve(&mut g);
                assert_eq!(
                    g.object(s).unwrap().attached_to,
                    Some(Object(if yes { y } else { x }))
                );
            }
            36451 => {
                for n in ["One", "Two"] {
                    g.create_object_from_definition(
                        &make(n, &[Creature], &[], yes),
                        A,
                        Zone::Graveyard,
                    );
                }
                spell(&mut g, &fixture("Living Death"), vec![]);
                assert_eq!(hits(&pending(&mut g), s), if yes { 2 } else { 0 });
            }
            43082 => {
                // The District itself can tap for the missing generic mana.
                g.tap(s);
                for n in ["One", "Two"] {
                    put(&mut g, &make(n, &[Creature], &[], true));
                }
                put(&mut g, &make("Both", &[Creature, Planeswalker], &[], true));
                // Keep the three-permanent branch at exactly three. An extra
                // nonlegendary planeswalker also receives a reduction.
                if yes {
                    put(&mut g, &make("Last", &[Planeswalker], &[], true));
                }
                assert_eq!(activated(&g, s).is_some(), yes);
                if !yes {
                    fund(&mut g, "1");
                    assert!(activated(&g, s).is_some());
                }
            }
            70035 => {
                let x = put(
                    &mut g,
                    &make(
                        "Other",
                        if yes { &[Creature] } else { &[Artifact] },
                        &[],
                        true,
                    ),
                );
                let p = ability(&c.def, 0);
                let r = requirements(&g, &p, A, Some(s), None);
                assert_eq!(r[0].legal_targets.contains(&Target::Object(x)), yes);
                if yes {
                    use_ability(&mut g, c, s, 0, vec![Target::Object(x)]);
                    resolve(&mut g);
                    assert!(!g.battlefield.contains(&x));
                }
            }
            70558 => {
                let x = put(
                    &mut g,
                    &make(
                        "Legend",
                        &[Creature],
                        if yes {
                            &[Subtype::God]
                        } else {
                            &[Subtype::Elf]
                        },
                        true,
                    ),
                );
                use_ability(&mut g, c, s, 1, vec![Target::Object(x)]);
                resolve(&mut g);
                assert!(has(&g, x, Subtype::God));
                assert_eq!(g.counter_count(x, CounterType::PlusOnePlusOne), 1);
            }
            76451 => {
                let x = put(&mut g, &make("Other", &[Artifact], &[], yes));
                let k = key(&g, x);
                g.move_object_by_effect(x, Zone::Graveyard).unwrap();
                trigger(&mut g);
                assert_eq!(g.stack.len(), usize::from(yes));
                if yes {
                    resolve(&mut g);
                }
                assert_eq!(zone(&g, k), if yes { Zone::Hand } else { Zone::Graveyard });
            }
            _ => panic!(),
        }
    }
}
fn shrine(c: &Case) {
    for n in 1..=2 {
        let mut g = game();
        let x = put(&mut g, &c.def);
        put(&mut g, &fixture("Shrine of Burning Rage"));
        if n == 2 {
            put(
                &mut g,
                &make("Temple", &[Enchantment], &[Subtype::Shrine], false),
            );
        }
        let victim = unit(&mut g, &[]);
        if c.id == 55954 {
            fund(&mut g, if n == 1 { "3w" } else { "2w" });
            assert!(activated(&g, x).is_none());
            fund(&mut g, "1");
            assert!(activated(&g, x).is_some());
        } else {
            for _ in 0..4 {
                g.create_object_from_definition(&card(&[]), A, Zone::Library);
            }
            let targets = if c.id == 55948 {
                vec![Target::Object(victim)]
            } else {
                vec![]
            };
            use_ability(&mut g, c, x, 0, targets);
            resolve(&mut g);
            match c.id {
                55941 => {
                    assert_eq!(g.player(A).unwrap().library.len(), 4 - n);
                    assert_eq!(g.player(A).unwrap().hand.len(), n - 1);
                }
                55946 => assert_eq!(g.player(A).unwrap().mana_pool.total(), n as u32),
                55948 => assert_eq!(g.damage_on(victim), n as u32),
                55952 => {
                    assert_eq!(g.player(A).unwrap().life, 20 + n as i32);
                    assert_eq!(g.player(B).unwrap().life, 20 - n as i32);
                }
                _ => panic!(),
            }
        }
    }
}
fn typed(c: &Case) {
    for yes in [true, false] {
        let mut g = game();
        match c.id {
            10770 => {
                let s = put(&mut g, &c.def);
                fund(&mut g, "1");
                g.create_object_from_definition(
                    &fixture(if yes { "Mountain" } else { "Shivan Reef" }),
                    A,
                    Zone::Hand,
                );
                assert_eq!(activated(&g, s).is_some(), yes);
            }
            12114 => {
                let d = make(
                    "Eldrazi Charm",
                    if yes { &[Kindred, Instant] } else { &[Instant] },
                    if yes { &[Subtype::Eldrazi] } else { &[] },
                    false,
                );
                let x = g.create_object_from_definition(&d, A, Zone::Exile);
                let k = key(&g, x);
                spell(&mut g, &c.def, vec![]);
                assert_eq!(zone(&g, k), if yes { Zone::Hand } else { Zone::Exile });
            }
            20157 => {
                let s = put(&mut g, &c.def);
                g.create_object_from_definition(
                    &make(
                        "Elf Society",
                        &[Creature],
                        if yes {
                            &[Subtype::Elf]
                        } else {
                            &[Subtype::Human]
                        },
                        false,
                    ),
                    A,
                    Zone::Hand,
                );
                let x = g.create_object_from_definition(&fixture("Forest"), A, Zone::Library);
                let k = key(&g, x);
                let a = activated(&g, s).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                resolve(&mut g);
                assert_eq!(zone(&g, k), Zone::Battlefield);
                assert_eq!(g.is_tapped(now(&g, k)), !yes);
            }
            57491 => {
                let x = g.create_object_from_definition(
                    &make(
                        "Worker",
                        &[Artifact, Creature],
                        if yes {
                            &[Subtype::AssemblyWorker]
                        } else {
                            &[Subtype::Construct]
                        },
                        false,
                    ),
                    A,
                    Zone::Library,
                );
                let k = key(&g, x);
                enter(&mut g, &c.def);
                trigger(&mut g);
                resolve(&mut g);
                assert_eq!(zone(&g, k), if yes { Zone::Hand } else { Zone::Library });
            }
            28428 | 30062 => {
                let mut ks = vec![];
                for p in [A, B] {
                    for t in [Subtype::Elf, Subtype::Goblin] {
                        let x = g.create_object_from_definition(&card(&[t]), p, Zone::Graveyard);
                        ks.push((p, t, key(&g, x)));
                        if c.id == 30062 && p == A {
                            for _ in 0..2 {
                                let more = g.create_object_from_definition(
                                    &card(&[t]),
                                    p,
                                    Zone::Graveyard,
                                );
                                ks.push((p, t, key(&g, more)));
                            }
                        }
                    }
                }
                if c.id == 28428 {
                    enter(&mut g, &c.def);
                    trigger(&mut g);
                } else {
                    let x = g.create_object_from_definition(&c.def, A, Zone::Hand);
                    let id = if yes {
                        fund(&mut g, "2");
                        ironsmith::special_actions::perform(
                            ironsmith::SpecialAction::Foretell { card_id: x },
                            &mut g,
                            A,
                            &mut First,
                        )
                        .unwrap();
                        g.turn.turn_number += 2;
                        fund(&mut g, "5bb");
                        g.exile[0]
                    } else {
                        fund(&mut g, "4bb");
                        x
                    };
                    let action = compute_legal_actions(&g, A)
                        .unwrap()
                        .into_iter()
                        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
                        .unwrap();
                    act(&mut g, A, action, &mut First).unwrap();
                }
                assert!(g.stack[0].targets.is_empty());
                let mut dm = Pick(if yes { "Elf" } else { "Goblin" }, "Goblin", vec![]);
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert_eq!(dm.2, if c.id == 28428 { vec![A, B] } else { vec![A] });
                let mut returned = 0;
                for (p, t, k) in ks {
                    let chosen = if p == A && yes {
                        Subtype::Elf
                    } else {
                        Subtype::Goblin
                    };
                    if c.id == 30062 && p == A && chosen == t {
                        assert!(matches!(zone(&g, k), Zone::Battlefield | Zone::Graveyard));
                        returned += usize::from(zone(&g, k) == Zone::Battlefield);
                        continue;
                    }
                    assert_eq!(
                        zone(&g, k),
                        if chosen != t {
                            Zone::Graveyard
                        } else if c.id == 28428 {
                            Zone::Hand
                        } else {
                            Zone::Graveyard
                        },
                        "player {p:?} card type {t:?} chose {chosen:?}, hand counts {:?}",
                        [A, B].map(|who| g.player(who).unwrap().hand.len())
                    );
                }
                if c.id == 30062 {
                    assert_eq!(returned, if yes { 3 } else { 2 });
                }
            }
            _ => panic!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "cartouche" => cartouche(c),
        "curse" => curse(c),
        "blood" => blood(c),
        "triggered" => triggered(c),
        "combat" => combat(c),
        "cast" => casting(c),
        "names" => names(c),
        "legend" => legend(c),
        "sac" => sac(c),
        "special" => special(c),
        "shrine" => shrine(c),
        "typed" => typed(c),
        _ => panic!(),
    }
}
