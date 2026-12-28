//! Copies created on resolution. Track ownership independently from control,
//! entry replacement effects independently from the subsequent ETB triggers.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerDeclaration, AttackerInfo,
    CardType::*,
    CastingMethod, ChooseSpec, CombatState, DecisionMaker, Effect, LegalAction, ManaCost,
    ManaSymbol, ObjectFilter, ObjectKind, PlayerFilter, StackEntry, StaticAbility, Step, Target,
    TriggerQueue, Until, apply_attacker_declarations,
    continuous::{EffectTarget, Modification},
    decisions::context::{BooleanContext, SelectObjectsContext, TargetsContext},
    effect::ChoiceCount,
    effects::{ApplyContinuousEffect, RuntimeModification},
    game_loop::{
        execute_combat_damage_step, put_triggers_on_stack_with_dm, queue_combat_damage_triggers,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::Trigger,
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Pick {
    targets: Vec<Target>,
    choice: Option<ObjectId>,
    offered: Vec<ObjectId>,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.targets.is_empty() {
            return c
                .requirements
                .iter()
                .flat_map(|r| r.legal_targets.iter().copied().take(r.min_targets))
                .collect();
        }
        for t in &self.targets {
            assert!(c.requirements.iter().any(|r| r.legal_targets.contains(t)));
        }
        self.targets.clone()
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.offered = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect();
        if let Some(x) = self.choice {
            assert!(self.offered.contains(&x));
            return vec![x];
        }
        self.offered.iter().copied().take(c.min).collect()
    }
}
fn resolve(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn play(g: &mut GameState, src: ObjectId, p: PlayerId, e: Effect) {
    g.push_to_stack(StackEntry::ability(src, p, vec![e]));
    resolve(g, &mut Pick::default());
}
fn put(g: &mut GameState, q: &mut TriggerQueue, dm: &mut Pick) {
    try_drain_pending_trigger_events(g, q).unwrap();
    put_triggers_on_stack_with_dm(g, q, dm).unwrap();
}
fn cast(g: &mut GameState, d: &CardDefinition, dm: &mut Pick) {
    let id = g.create_object_from_definition(d, A, Zone::Hand);
    act(
        g,
        A,
        LegalAction::CastSpell {
            spell_id: id,
            casting_method: CastingMethod::Normal,
            from_zone: Zone::Hand,
        },
        dm,
    )
    .unwrap();
}
fn physical(name: &str) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![Artifact, Creature])
        .mana_cost(ManaCost::from_symbols(vec![
            ManaSymbol::X,
            ManaSymbol::Blue,
        ]))
        .power_toughness(PowerToughness::fixed(3, 5))
        .build()
}
fn copy(g: &mut GameState, src: ObjectId, donor: ObjectId) {
    play(
        g,
        src,
        A,
        Effect::new(ApplyContinuousEffect::new_runtime(
            EffectTarget::Specific(src),
            RuntimeModification::CopyOf {
                source: ChooseSpec::SpecificObject(donor),
                preserve_source_abilities: false,
                name_override: None,
                name_override_surface: None,
                add_supertypes: vec![],
                copy_exception_surface: None,
            },
            Until::EndOfTurn,
        )),
    );
    assert_eq!(g.current_name(src), g.current_name(donor));
}
fn modify(g: &mut GameState, id: ObjectId, m: Modification) {
    play(
        g,
        id,
        A,
        Effect::new(ApplyContinuousEffect::new(
            EffectTarget::Specific(id),
            m,
            Until::EndOfTurn,
        )),
    );
    g.refresh_continuous_state().unwrap();
}
fn fresh(g: &GameState, old: &[ObjectId], p: PlayerId) -> ObjectId {
    let new: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|id| !old.contains(id) && g.object(*id).unwrap().kind == ObjectKind::Token)
        .collect();
    assert_eq!(new.len(), 1);
    let x = new[0];
    assert_eq!(g.current_controller(x), Some(p));
    assert_eq!(g.object(x).unwrap().owner, p);
    x
}
fn schedule(g: &mut GameState, q: &mut TriggerQueue, upkeep: bool) {
    g.turn.phase = if upkeep {
        Phase::Beginning
    } else {
        Phase::Ending
    };
    g.turn.step = Some(if upkeep { Step::Upkeep } else { Step::End });
    ironsmith::generate_and_queue_step_triggers(g, q);
}
fn activate(g: &mut GameState, id: ObjectId) {
    g.remove_summoning_sickness(id);
    let index = g
        .current_abilities(id)
        .unwrap()
        .iter()
        .position(|a| matches!(&a.kind, AbilityKind::Activated(_)))
        .unwrap();
    act(
        g,
        A,
        LegalAction::ActivateAbility {
            source: id,
            ability_index: index,
        },
        &mut Pick::default(),
    )
    .unwrap();
}
fn start(g: &mut GameState, c: &Case, src: ObjectId) {
    let mut q = TriggerQueue::new();
    let mut dm = Pick::default();
    let n = c.name.as_str();
    let land = CardDefinitionBuilder::new(CardId::new(), "Field")
        .card_types(vec![Land])
        .build();
    match n {
        "Stormsplitter"
        | "Leitmotif Composer"
        | "Colorstorm Stallion"
        | "Mishra's Self-Replicator" => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
                .card_types(vec![if n.starts_with("Mishra") {
                    Artifact
                } else {
                    Instant
                }])
                .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(5)]]))
                .build();
            fund(g, "5");
            cast(g, &d, &mut dm);
            if n.starts_with("Mishra") {
                fund(g, "1");
            }
        }
        "Scouring Swarm" | "Sorcerer's Broom" | "Phoenix Fleet Airship" => {
            if n == "Scouring Swarm" {
                for _ in 0..6 {
                    g.create_object_from_definition(&land, A, Zone::Graveyard);
                }
            }
            let fuel = g.create_object_from_definition(&land, A, Zone::Battlefield);
            play(g, src, A, Effect::sacrifice(ObjectFilter::land(), 1));
            assert!(!g.battlefield.contains(&fuel));
            if n == "Phoenix Fleet Airship" {
                schedule(g, &mut q, false);
            }
            if n == "Sorcerer's Broom" {
                fund(g, "3");
            }
        }
        "Giant Space Amoeba" => {
            let witness =
                g.create_object_from_definition(&physical("Defender"), B, Zone::Battlefield);
            dm.targets.push(Target::Object(witness));
            g.remove_summoning_sickness(src);
            g.untap(src);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            let mut combat = CombatState::default();
            apply_attacker_declarations(
                g,
                &mut combat,
                &mut q,
                &[AttackerDeclaration {
                    creature: src,
                    target: AttackTarget::Player(B),
                }],
            )
            .unwrap();
            g.combat = Some(combat);
        }
        "Giant Adephage" | "Mist-Syndicate Naga" | "Spawnwrithe" => {
            let mut combat = CombatState::default();
            combat.attackers.push(AttackerInfo {
                creature: src,
                target: AttackTarget::Player(B),
            });
            let events = execute_combat_damage_step(g, &combat, false);
            queue_combat_damage_triggers(g, &events, &mut q);
        }
        "Compy Swarm" => {
            let x = creature(g, "Dead", 1, 1);
            g.move_object_by_effect(x, Zone::Graveyard).unwrap();
            schedule(g, &mut q, false);
        }
        "Copy Catchers" | "Homunculus Horde" => {
            for _ in 0..2 {
                g.create_object_from_definition(&land, A, Zone::Library);
            }
            if n == "Copy Catchers" {
                play(g, src, A, Effect::surveil(1));
                fund(g, "1u");
            } else {
                play(g, src, A, Effect::draw(2));
            }
        }
        "Myr Propagator" | "Pack Rat" | "Improvised Arsenal" => {
            if n == "Pack Rat" {
                g.create_object_from_definition(&land, A, Zone::Hand);
            }
            fund(
                g,
                match n {
                    "Pack Rat" => "2b",
                    "Myr Propagator" => "3",
                    _ => "4r",
                },
            );
            activate(g, src);
        }
        "Polyraptor" | "Sprouting Phytohydra" => {
            play(
                g,
                src,
                A,
                Effect::deal_damage(
                    if c.scenario == "leave" { 12 } else { 1 },
                    ChooseSpec::SpecificObject(src),
                ),
            );
            if c.scenario == "leave" {
                ironsmith::apply_state_based_actions(g).unwrap();
                assert!(!g.battlefield.contains(&src));
            }
        }
        "Scute Swarm" => {
            for _ in 0..5 {
                g.create_object_from_definition(&land, A, Zone::Battlefield);
            }
            let i = g.create_object_from_definition(&land, A, Zone::Hand);
            g.move_object_by_effect(i, Zone::Battlefield).unwrap();
        }
        "Watchful Radstag" => {
            let i = g.create_object_from_definition(&physical("Bigger"), A, Zone::Hand);
            g.move_object_by_effect(i, Zone::Battlefield).unwrap();
            put(g, &mut q, &mut dm);
            resolve(g, &mut dm);
            assert_eq!(g.counter_count(src, PLUS), 1);
        }
        "Mirror-Sigil Sergeant" | "Biowaste Blob" | "Troubling Tribbles" => {
            let cmd = g.create_object_from_definition(&physical("Commander"), A, Zone::Battlefield);
            g.player_mut(A).unwrap().add_commander(cmd);
            g.set_commander(cmd);
            schedule(g, &mut q, true);
        }
        _ => unreachable!(),
    }
    put(g, &mut q, &mut dm);
    let e = g.stack.last().expect("copy ability");
    assert!(
        e.is_ability && e.object_id == src,
        "expected source's own copy ability"
    );
}
fn change_traits(g: &mut GameState, src: ObjectId) {
    g.tap(src);
    g.add_counters(src, PLUS, 3).unwrap();
    if g.current_is_creature(src) {
        g.mark_damage(src, 1);
    }
    modify(g, src, Modification::AddAbility(StaticAbility::shroud()));
    let d = CardDefinitionBuilder::new(CardId::new(), "Attachment")
        .card_types(vec![Artifact])
        .subtypes(vec![ironsmith::Subtype::Equipment])
        .build();
    if g.current_is_creature(src) {
        let equipment = g.create_object_from_definition(&d, A, Zone::Battlefield);
        assert!(g.attach_object_to_target(equipment, AttachmentTarget::Object(src)));
    }
    assert!(g.object_has_ability(src, &StaticAbility::shroud()));
}
fn clean(g: &GameState, token: ObjectId, tapped: bool) {
    assert_eq!(g.counter_count(token, PLUS), 0);
    assert_eq!(g.damage_on(token), 0);
    assert_eq!(g.is_tapped(token), tapped);
    assert!(g.object(token).unwrap().attachments.is_empty());
    assert!(!g.object_has_ability(token, &StaticAbility::shroud()));
}
fn selfcopy(c: &Case) {
    let mut g = game();
    let n = c.name.as_str();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let src = if c.scenario == "inherit" {
        let other = creature(&mut g, "Borrower", 1, 2);
        copy(&mut g, other, src);
        g.move_object_by_effect(src, Zone::Exile).unwrap();
        other
    } else {
        src
    };
    start(&mut g, c, src);
    let mut control = g.clone();
    let before = control.battlefield.to_vec();
    resolve(&mut control, &mut Pick::default());
    let token = fresh(&control, &before, A);
    assert_eq!(control.current_name(token).unwrap(), n);
    let tapped = matches!(n, "Compy Swarm" | "Scouring Swarm");
    assert_eq!(control.is_tapped(token), tapped);
    match c.scenario.as_str() {
        "again" if c.id == 42643 => {
            for count in [2, 4] {
                control.next_turn();
                control.next_turn();
                control.turn.active_player = A;
                let mut q = TriggerQueue::new();
                schedule(&mut control, &mut q, true);
                put(&mut control, &mut q, &mut Pick::default());
                assert_eq!(control.stack.len(), count);
                for _ in 0..count {
                    resolve(&mut control, &mut Pick::default());
                }
                assert_eq!(
                    control
                        .battlefield
                        .iter()
                        .filter(|&&i| control.current_name(i).as_deref() == Some(n))
                        .count(),
                    count * 2
                );
            }
        }
        "again" => {
            if c.id == 42772 {
                // Finish the first historic spell before casting another artifact.
                assert_eq!(control.stack.len(), 1);
                resolve(&mut control, &mut Pick::default());
                assert!(control.stack.is_empty());
            }
            if n == "Pack Rat" {
                assert_eq!(control.current_power(token), Some(2));
            }
            control.move_object_by_effect(src, Zone::Exile).unwrap();
            if n == "Pack Rat" {
                assert_eq!(control.current_power(token), Some(1));
            }
            if matches!(
                n,
                "Homunculus Horde"
                    | "Giant Space Amoeba"
                    | "Compy Swarm"
                    | "Phoenix Fleet Airship"
                    | "Mirror-Sigil Sergeant"
                    | "Biowaste Blob"
                    | "Troubling Tribbles"
            ) {
                control.next_turn();
                control.next_turn();
                control.turn.active_player = A;
            }
            start(&mut control, c, token);
            let prior = control.battlefield.to_vec();
            resolve(&mut control, &mut Pick::default());
            let next = fresh(&control, &prior, A);
            assert_eq!(control.current_name(next).unwrap(), n);
            if n == "Pack Rat" {
                assert_eq!(control.current_power(next), Some(2));
            }
        }
        "inherit" => {
            ironsmith::turn::execute_cleanup_step(&mut control);
            assert_eq!(control.current_name(src).unwrap(), "Borrower");
            assert_eq!(control.current_name(token).unwrap(), n);
        }
        "leave" => {
            if g.battlefield.contains(&src) {
                g.move_object_by_effect(src, Zone::Exile).unwrap();
            }
            let before = g.battlefield.to_vec();
            resolve(&mut g, &mut Pick::default());
            let result = fresh(&g, &before, A);
            assert_eq!(g.current_name(result).unwrap(), n);
            assert_eq!(g.is_tapped(result), tapped);
        }
        "change" | "traits" => {
            if c.scenario == "traits" {
                change_traits(&mut g, src);
                let mut h = g.clone();
                let prior = h.battlefield.to_vec();
                resolve(&mut h, &mut Pick::default());
                let unmodified = fresh(&h, &prior, A);
                clean(&h, unmodified, tapped);
                assert_eq!(h.current_name(unmodified).unwrap(), n);
                assert_eq!(h.current_power(unmodified), control.current_power(token));
            }
            if c.scenario == "change" || c.comment.to_lowercase().contains("copy effects") {
                let donor =
                    g.create_object_from_definition(&physical("Substitute"), A, Zone::Battlefield);
                copy(&mut g, src, donor);
                let before = g.battlefield.to_vec();
                resolve(&mut g, &mut Pick::default());
                let result = fresh(&g, &before, A);
                assert_eq!(g.current_name(result).unwrap(), "Substitute");
                clean(&g, result, tapped);
                ironsmith::turn::execute_cleanup_step(&mut g);
                assert_eq!(g.current_name(result).unwrap(), "Substitute");
            }
        }
        _ => unreachable!(),
    }
}
fn production(c: &Case) {
    for count in [6, 7, 8] {
        let mut g = game();
        let mut d = physical("Factory");
        if matches!(c.id, 41445 | 41446) {
            d.abilities.push(Ability::static_ability(
                StaticAbility::enters_with_counters(PLUS, 2),
            ));
            d.abilities.push(Ability::triggered(
                Trigger::this_enters_battlefield(),
                vec![Effect::gain_life(3)],
            ));
        }
        let host = g.create_object_from_definition(&d, A, Zone::Battlefield);
        let aura = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(host)));
        let unrelated = matches!(c.id, 41451 | 41453);
        let label = if unrelated { "Other" } else { "Factory" };
        for _ in usize::from(!unrelated)..count {
            g.create_object_from_definition(&physical(label), A, Zone::Battlefield);
        }
        if c.id == 41444 {
            creature(&mut g, label, 1, 1);
        }
        if c.id == 41450 {
            let donor =
                g.create_object_from_definition(&physical("Substitute"), A, Zone::Battlefield);
            copy(&mut g, host, donor);
        }
        let mut q = TriggerQueue::new();
        schedule(&mut g, &mut q, true);
        put(&mut g, &mut q, &mut Pick::default());
        assert_eq!(g.stack.len(), 1);
        assert!(!g.players[1].has_lost);
        if c.id == 41451 {
            g.move_object_by_effect(host, Zone::Exile).unwrap();
            ironsmith::apply_state_based_actions(&mut g).unwrap();
            assert!(!g.battlefield.contains(&aura));
        } else if c.id == 41447 {
            let wipe = g.create_object_from_definition(&physical("Board wipe"), A, Zone::Exile);
            play(
                &mut g,
                wipe,
                A,
                Effect::exile_all(ObjectFilter::permanent()),
            );
            assert!(!g.battlefield.contains(&host) && !g.battlefield.contains(&aura));
            assert_eq!(g.stack.len(), 1);
        }
        let old = g.battlefield.to_vec();
        resolve(&mut g, &mut Pick::default());
        assert_eq!(
            g.players[0].life, 20,
            "ETB ability cannot interrupt win check"
        );
        if c.id == 41451 {
            assert_eq!(g.battlefield.as_slice(), old.as_slice());
        } else {
            let token = fresh(&g, &old, A);
            assert_eq!(
                g.current_name(token).unwrap(),
                if c.id == 41450 {
                    "Substitute"
                } else {
                    "Factory"
                }
            );
            assert_eq!(
                ironsmith::UnifiedObjectSnapshot::from_object(g.object(token).unwrap(), &g)
                    .mana_value(),
                1
            );
            if matches!(c.id, 41445 | 41446) {
                assert_eq!(g.counter_count(token, PLUS), 2);
                if count == 6 {
                    put(&mut g, &mut q, &mut Pick::default());
                    assert_eq!(g.stack.len(), 1);
                    resolve(&mut g, &mut Pick::default());
                    assert_eq!(g.players[0].life, 23);
                }
            }
        }
        let won = match c.id {
            41447 | 41450 => false,
            41451 | 41453 => count == 8,
            _ => count >= 7,
        };
        assert_eq!(g.players[1].has_lost, won, "starting count {count}");
    }
}
fn orvar(c: &Case) {
    let modes: &[u8] = match c.id {
        47268 => &[0, 4, 3],
        47270 | 47279 => &[0, 2],
        47278 => &[0, 1],
        _ => unreachable!(),
    };
    for &mode in modes {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let one = creature(&mut g, "Alpha", 2, 2);
        let two = creature(&mut g, "Beta", 3, 3);
        let enemy = g.create_object_from_definition(&physical("Foe"), B, Zone::Battlefield);
        let targets = if mode == 0 {
            vec![Target::Object(enemy)]
        } else {
            vec![
                Target::Object(one),
                Target::Object(two),
                Target::Object(enemy),
            ]
        };
        let d = CardDefinitionBuilder::new(CardId::new(), "Tap witnesses")
            .card_types(vec![Instant])
            .mana_cost(ManaCost::new())
            .with_spell_effect(vec![Effect::tap(ChooseSpec::WithCount(
                Box::new(ChooseSpec::target(ChooseSpec::creature())),
                ChoiceCount::exactly(targets.len()),
            ))])
            .build();
        cast(
            &mut g,
            &d,
            &mut Pick {
                targets: targets.clone(),
                ..Default::default()
            },
        );
        assert_eq!(g.stack.len(), if mode == 0 { 1 } else { 2 });
        for target in targets {
            assert!(g.stack[0].targets.contains(&target));
        }
        if mode == 0 {
            continue;
        }
        assert_eq!(g.stack[1].object_id, src);
        let spell = g.stack[0].object_id;
        if mode == 1 {
            play(
                &mut g,
                src,
                A,
                Effect::counter(ChooseSpec::SpecificObject(spell)),
            );
            assert_eq!(g.stack.len(), 1);
            assert_ne!(g.stack[0].object_id, spell);
        }
        if mode >= 3 {
            g.move_object_by_effect(one, Zone::Exile).unwrap();
        }
        if mode == 3 {
            modify(
                &mut g,
                two,
                Modification::AddAbility(StaticAbility::shroud()),
            );
        }
        if mode == 4 {
            g.move_object_by_effect(two, Zone::Exile).unwrap();
        }
        let before = g.battlefield.to_vec();
        let mut dm = Pick {
            choice: Some(two),
            ..Default::default()
        };
        resolve(&mut g, &mut dm);
        if mode == 4 {
            assert_eq!(before, g.battlefield.to_vec());
            continue;
        }
        if mode <= 2 {
            assert!(
                dm.offered.contains(&one) && dm.offered.contains(&two),
                "Orvar mode {mode} offered {:?}",
                dm.offered
            );
            assert!(!dm.offered.contains(&enemy) && !dm.offered.contains(&src));
        }
        let token = fresh(&g, &before, A);
        assert_eq!(g.current_name(token).unwrap(), "Beta");
        assert!(!g.is_tapped(two));
        if mode != 1 {
            resolve(&mut g, &mut Pick::default());
            assert_eq!(g.is_tapped(two), mode != 3);
            assert!(g.is_tapped(enemy));
        }
        assert!(!g.is_tapped(token));
    }
}
fn discard(c: &Case) {
    for (cause, p) in [(A, A), (B, A), (B, B)] {
        let mut g = game();
        let base = g.create_object_from_definition(&physical("Pattern"), p, Zone::Battlefield);
        let mut target = base;
        if c.id == 47276 {
            target = g.create_object_from_definition(&physical("Other"), p, Zone::Battlefield);
            copy(&mut g, target, base);
        }
        if c.id == 47277 {
            let before = g.battlefield.to_vec();
            play(
                &mut g,
                base,
                p,
                Effect::create_token_copy(ChooseSpec::SpecificObject(base)),
            );
            target = fresh(&g, &before, p);
        }
        g.tap(target);
        g.add_counters(target, PLUS, 2).unwrap();
        if c.id == 47281 {
            let equipment = CardDefinitionBuilder::new(CardId::new(), "Kit")
                .card_types(vec![Artifact])
                .subtypes(vec![ironsmith::Subtype::Equipment])
                .build();
            let item = g.create_object_from_definition(&equipment, p, Zone::Battlefield);
            assert!(g.attach_object_to_target(item, AttachmentTarget::Object(target)));
            modify(
                &mut g,
                target,
                Modification::AddAbility(StaticAbility::trample()),
            );
        }
        let source =
            g.create_object_from_definition(&physical("Discarder"), cause, Zone::Battlefield);
        g.create_object_from_definition(&c.def, A, Zone::Hand);
        play(
            &mut g,
            source,
            cause,
            Effect::discard_player(1, PlayerFilter::Specific(A), false),
        );
        assert_eq!(g.players[0].graveyard.len(), 1);
        let mut dm = Pick {
            targets: vec![Target::Object(target)],
            ..Default::default()
        };
        put(&mut g, &mut TriggerQueue::new(), &mut dm);
        assert_eq!(g.stack.len(), usize::from(cause == B));
        if cause == A {
            continue;
        }
        assert_eq!(g.stack[0].targets, dm.targets);
        let before = g.battlefield.to_vec();
        resolve(&mut g, &mut dm);
        let token = fresh(&g, &before, A);
        assert_eq!(g.current_name(token).unwrap(), "Pattern");
        clean(&g, token, false);
        assert!(!g.object_has_ability(token, &StaticAbility::trample()));
        assert_eq!(g.current_power(token), Some(3));
        assert_eq!(
            ironsmith::UnifiedObjectSnapshot::from_object(g.object(token).unwrap(), &g)
                .mana_value(),
            1
        );
    }
}
fn owner(c: &Case) {
    for copy_spell in [true, false] {
        let mut g = game();
        let src = g.create_object_from_definition(&physical("Template"), A, Zone::Battlefield);
        let before = g.battlefield.to_vec();
        if copy_spell {
            let spell = g.create_object_from_definition(&physical("Spell"), A, Zone::Stack);
            g.push_to_stack(StackEntry::new(spell, A));
            play(
                &mut g,
                src,
                B,
                Effect::copy_spell_n(ChooseSpec::SpecificObject(spell), 1),
            );
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[1].controller, B);
            resolve(&mut g, &mut Pick::default());
            resolve(&mut g, &mut Pick::default());
        } else {
            play(
                &mut g,
                src,
                B,
                Effect::create_token_copy(ChooseSpec::SpecificObject(src)),
            );
        }
        let token = fresh(&g, &before, B);
        modify(&mut g, token, Modification::ChangeController(A));
        assert_eq!(g.current_controller(token), Some(A));
        assert_eq!(g.object(token).unwrap().owner, B);
        if c.id == 52395 {
            let i = g.create_object_from_definition(&c.def, B, Zone::Stack);
            let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                &g,
                c.def.spell_effect.as_ref().unwrap(),
                B,
                Some(i),
                None,
            );
            assert!(req[0].legal_targets.contains(&Target::Object(token)));
            assert!(!req[0].legal_targets.contains(&Target::Object(src)));
        } else {
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            if c.id == 25936 {
                g.refresh_continuous_state().unwrap();
                assert_eq!(g.current_power(token), Some(5));
                assert!(!g.can_be_sacrificed(token));
                assert_eq!(g.current_power(src), Some(3));
                assert!(g.can_be_sacrificed(src));
            } else {
                for _ in 0..2 {
                    g.create_object_from_definition(&physical("Draw"), A, Zone::Library);
                }
                activate(&mut g, id);
                resolve(&mut g, &mut Pick::default());
                assert_eq!(g.players[0].hand.len(), 1);
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "production" => production(c),
        "owner" => owner(c),
        "discard" => discard(c),
        "orvar" => orvar(c),
        _ => selfcopy(c),
    }
}
