//! Exchange resolution, duration boundaries and spell ownership.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    ChooseSpec, CombatState, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, StackEntry,
    StaticAbility, Step, Subtype, Supertype, Target, TriggerQueue, Until,
    combat_state::declare_blockers,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, TargetsContext},
    events::SpellCastEvent,
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::TriggerEvent,
    turn::{execute_cleanup_step, execute_untap_step},
};
const C: PlayerId = PlayerId(2);
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
    g
}
fn real(name: &str) -> CardDefinition {
    subject(&json!({"route":name.to_lowercase().replace(' ',"-"),"faces":[name]})).remove(0)
}
fn piece(types: &[CardType]) -> CardDefinition {
    let b = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(types.to_vec())
        .mana_cost(ManaCost::from_generic(1));
    if types.contains(&Creature) {
        b.power_toughness(PowerToughness::fixed(1, 4)).build()
    } else {
        b.build()
    }
}
fn add(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, p, Zone::Battlefield)
}
fn unit(g: &mut GameState, p: PlayerId) -> ObjectId {
    add(g, p, &piece(&[Creature]))
}
fn control(g: &GameState, x: ObjectId, p: PlayerId) {
    assert_eq!(g.current_controller(x), Some(p), "controller of {x:?}");
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn take(g: &mut GameState, p: PlayerId, x: ObjectId) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        src,
        p,
        vec![Effect::gain_control_with_duration(
            ChooseSpec::SpecificObject(x),
            Until::Forever,
        )],
    ));
    resolve(g);
    control(g, x, p);
}
fn remove(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Exile).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(id, A, EffectTarget::Specific(x), m).until(Until::Forever),
    );
    g.refresh_continuous_state().unwrap();
}
fn pump(g: &mut GameState, x: ObjectId) {
    g.add_counters(x, CounterType::PlusOnePlusOne, 6);
    g.refresh_continuous_state().unwrap();
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn cast(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    let mut e = StackEntry::new(id, p).with_targets(ts);
    if !e.targets.is_empty() {
        let req = requirements(g, d.spell_effect.as_ref().unwrap(), p, Some(id), None);
        e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
    }
    g.push_to_stack(e);
    id
}
// Start after costs are paid and choices are announced. Keep target
// assignments, including spells with two different kinds of targets.
fn ability(g: &mut GameState, x: ObjectId, act: bool, index: usize, ts: Vec<Target>) {
    let (i, p) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) if act => Some((i, t.effects)),
            AbilityKind::Triggered(t) if !act => Some((i, t.effects)),
            _ => None,
        })
        .nth(index)
        .unwrap();
    let mut e = StackEntry::ability(x, A, p.clone()).with_ability_index(i);
    if !ts.is_empty() {
        let req = requirements(g, &p, A, Some(x), None);
        e.target_assignments = build_target_assignments(&req, &ts, 0).unwrap();
        e.targets = ts;
    }
    g.push_to_stack(e);
}
struct Choice {
    accept: bool,
    player: PlayerId,
    target: Option<Target>,
    changed: bool,
}
impl DecisionMaker for Choice {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.accept && c.can_accept
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        assert_eq!(c.player, self.player);
        let Some(t) = self.target else {
            return vec![];
        };
        assert!(c.requirements.iter().any(|r| r.legal_targets.contains(&t)));
        self.changed = true;
        vec![t]
    }
}
fn choose(g: &mut GameState, yes: bool) {
    let mut dm = Choice {
        accept: yes,
        player: A,
        target: None,
        changed: false,
    };
    resolve_stack_entry_with(g, &mut dm)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn spell(c: &Case) {
    let chimera = c.name == "Perplexing Chimera";
    let sudden = c.name == "Sudden Substitution";
    let cases: &[&str] = match c.id {
        48512 | 63637 => &["ok", "gone", "counter", "same"],
        48516 => &["decline", "ok"],
        48511 => &["heroic"],
        48514 => &["third"],
        48510 | 12484 => &["retarget", "relative"],
        942 | 12489 | 48517 => &["retarget", "stay"],
        63636 => &["failed"],
        63635 => &["permanent"],
        63639 => &["after", "reverse"],
        938 => &["ok", "permanent", "creature"],
        48518 => &["ok", "creature"],
        48513 => &["ok", "reverse", "fizzle"],
        _ => &["ok"],
    };
    for &mode in cases {
        let mut g = if mode == "third" { three() } else { game() };
        let host = if chimera {
            add(&mut g, A, &c.def)
        } else {
            unit(&mut g, A)
        };
        let other = unit(&mut g, B);
        let mut new_target = None;
        let mut ts = vec![];
        let d = match mode {
            "permanent" => piece(&[Artifact]),
            "creature" => piece(&[Creature]),
            "retarget" | "third" | "failed" | "heroic" | "stay" | "fizzle" => {
                ts.push(Target::Object(other));
                if !matches!(mode, "stay" | "fizzle") {
                    let x = if mode == "heroic" {
                        add(&mut g, A, &real("Favored Hoplite"))
                    } else {
                        unit(&mut g, A)
                    };
                    new_target = Some(Target::Object(x));
                }
                real("Giant Growth")
            }
            "relative" => {
                ts.push(Target::Player(A));
                new_target = Some(Target::Player(B));
                real("Bump in the Night")
            }
            _ => CardDefinitionBuilder::new(CardId::new(), "Gift")
                .card_types(vec![Instant])
                .mana_cost(ManaCost::from_generic(1))
                .with_spell_effect(vec![Effect::gain_life(4)])
                .build(),
        };
        let id = cast(&mut g, &d, B, ts.clone());
        let key = g.object(id).unwrap().stable_id;
        if chimera {
            let ev = TriggerEvent::new(
                SpellCastEvent::from_completed_cast(id, B, Zone::Hand, &g),
                Default::default(),
            );
            let mut q = TriggerQueue::new();
            for e in ironsmith::check_triggers(&g, &ev)
                .into_iter()
                .filter(|e| e.source == host)
            {
                q.add(e);
            }
            assert_eq!(q.entries.len(), 1);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        } else {
            let mut targets = vec![Target::Object(id)];
            if sudden {
                targets.push(Target::Object(host));
            }
            cast(&mut g, &c.def, A, targets);
        }
        match mode {
            "counter" => {
                g.move_object_by_effect(id, Zone::Graveyard).unwrap();
                g.stack.retain(|e| e.object_id != id);
            }
            "gone" | "failed" => remove(&mut g, host),
            "same" => take(&mut g, B, host),
            "third" => take(&mut g, C, host),
            _ => {}
        }
        let controller = match mode {
            "same" | "gone" | "failed" | "decline" => B,
            "third" => C,
            _ => A,
        };
        let mut dm = Choice {
            accept: !matches!(mode, "decline" | "stay" | "fizzle"),
            player: if mode == "failed" { B } else { A },
            target: new_target,
            changed: false,
        };
        if mode == "stay" || mode == "fizzle" {
            // Exchange is optional, but changing targets is independent.
            struct Keep(bool);
            impl DecisionMaker for Keep {
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    let yes = self.0;
                    self.0 = false;
                    yes && c.can_accept
                }
            }
            resolve_stack_entry_with(&mut g, &mut Keep(chimera))
                .unwrap()
                .expect_complete();
        } else {
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
        }
        g.refresh_continuous_state().unwrap();
        if mode == "counter" {
            control(&g, host, A);
            assert!(g.stack.is_empty());
            continue;
        }
        if (chimera || sudden) && !matches!(mode, "gone" | "failed") {
            assert!(g.battlefield.contains(&host));
            control(&g, host, if mode == "decline" { A } else { B });
        }
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].object_id, id);
        assert_eq!(g.stack[0].controller, controller);
        assert_eq!(g.object(id).unwrap().owner, B);
        if let Some(t) = new_target {
            assert!(dm.changed);
            assert_eq!(g.stack[0].targets, vec![t]);
        } else {
            assert_eq!(g.stack[0].targets, ts);
        }
        if mode == "heroic" {
            assert!(
                drain(&mut g).entries.is_empty(),
                "changing a target is not casting"
            );
        }
        if mode == "after" {
            remove(&mut g, host);
        }
        if mode == "fizzle" {
            remove(&mut g, other);
        }
        if mode == "reverse" {
            let src = g.new_object_id();
            g.push_to_stack(StackEntry::ability(
                src,
                A,
                vec![Effect::counter(ChooseSpec::SpecificObject(id))],
            ));
        }
        resolve(&mut g);
        let after = g.find_object_by_stable_id(key).unwrap();
        if matches!(mode, "permanent" | "creature") {
            assert!(g.battlefield.contains(&after));
            control(&g, after, A);
        } else {
            assert!(g.player(B).unwrap().graveyard.contains(&after));
            if matches!(mode, "ok" | "same" | "after" | "decline" | "gone") {
                assert_eq!(g.player(controller).unwrap().life, 24);
            }
            if mode == "relative" {
                assert_eq!(g.player(B).unwrap().life, 17);
            }
            if mode == "reverse" {
                control(&g, host, B);
            }
            if let Some(Target::Object(x)) = new_target {
                assert_eq!(g.current_power(x), Some(4));
            }
        }
    }
}
fn swap(c: &Case) {
    let n = c.name.as_str();
    let scenarios: &[&str] = match c.id {
        4473 | 48906 => &["twice"],
        48907 => &["same"],
        11374 | 26070 | 58499 => &["ok", "left", "right"],
        11375 => &["ok", "mine", "theirs"],
        11377 => &["ok", "decline"],
        22282 => &["ok", "source", "right"],
        26069 => &["both", "wrong"],
        67552 => &["second"],
        67553 => &["neither", "second"],
        67557 => &["same", "same2"],
        _ => &["ok"],
    };
    for &k in scenarios {
        let mut g = three();
        let src = if n == "Shifting Borders" {
            None
        } else {
            Some(add(&mut g, A, &c.def))
        };
        let chapter2 = matches!(k, "second" | "same2");
        let p = if matches!(k, "neither" | "second") {
            C
        } else {
            A
        };
        let x = if n == "Eyes Everywhere" {
            src.unwrap()
        } else if chapter2 {
            add(&mut g, p, &piece(&[Artifact, Land]))
        } else if n == "Shifting Borders" {
            add(&mut g, p, &piece(&[Land]))
        } else {
            unit(&mut g, p)
        };
        let y = if chapter2 {
            add(&mut g, B, &piece(&[Artifact, Enchantment]))
        } else if n == "Shifting Borders" {
            add(&mut g, B, &piece(&[Land]))
        } else if n == "Gauntlets of Chaos" {
            add(&mut g, B, &piece(&[Creature, Artifact]))
        } else {
            unit(&mut g, B)
        };
        let gear = if c.id == 67554 {
            let eq = add(&mut g, B, &real("Short Sword"));
            assert!(g.attach_object_to_target(eq, AttachmentTarget::Object(y)));
            let aura = add(&mut g, B, &real("Pacifism"));
            assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(y)));
            vec![eq, aura]
        } else {
            vec![]
        };
        if matches!(n, "Phyrexian Infiltrator" | "Avarice Totem") {
            let s = src.unwrap();
            ability(&mut g, s, true, 0, vec![Target::Object(x)]);
            if k == "twice" {
                ability(&mut g, s, true, 0, vec![Target::Object(y)]);
                resolve(&mut g);
                control(&g, s, B);
                control(&g, y, A);
            }
            resolve(&mut g);
            control(&g, s, A);
            control(&g, x, if k == "twice" { B } else { A });
            control(&g, y, if k == "twice" { A } else { B });
            continue;
        }
        let ts = vec![Target::Object(x), Target::Object(y)];
        match n {
            "Shifting Borders" => {
                cast(&mut g, &c.def, A, ts);
            }
            "Eyes Everywhere" => ability(&mut g, x, true, 0, vec![Target::Object(y)]),
            "Gauntlets of Chaos" => {
                let s = src.unwrap();
                ability(&mut g, s, true, 0, ts);
                remove(&mut g, s);
            }
            _ => ability(&mut g, src.unwrap(), false, usize::from(chapter2), ts),
        }
        match k {
            "source" | "left" => remove(&mut g, x),
            "right" => remove(&mut g, y),
            "mine" => take(&mut g, B, x),
            "theirs" | "same" | "same2" => take(&mut g, A, y),
            "both" | "wrong" => change(
                &mut g,
                x,
                Modification::SetCardTypes(vec![if k == "both" { Artifact } else { Enchantment }]),
            ),
            _ => {}
        }
        let before = (g.current_controller(x), g.current_controller(y));
        choose(&mut g, k != "decline");
        if matches!(k, "ok" | "both" | "neither" | "second") {
            control(&g, x, B);
            control(&g, y, p);
            for id in gear {
                control(&g, id, B);
            }
            if c.id == 11373 {
                for id in [x, y] {
                    assert!(g.is_summoning_sick(id));
                }
            }
        } else {
            assert_eq!((g.current_controller(x), g.current_controller(y)), before);
        }
    }
}
fn tap_stealer(g: &mut GameState, src: ObjectId, x: ObjectId) {
    g.remove_summoning_sickness(src);
    g.refresh_continuous_state().unwrap();
    let action = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|e| matches!(e,LegalAction::ActivateAbility{source,..}if *source==src))
        .expect("legal tap activation");
    let mut choose = Choice {
        accept: true,
        player: A,
        target: Some(Target::Object(x)),
        changed: false,
    };
    super::myriad::act(g, A, action, &mut choose).unwrap();
    assert!(g.is_tapped(src));
    assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(x)]);
}
fn untap_effect(g: &mut GameState, src: ObjectId) {
    let effect = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        effect,
        A,
        vec![Effect::untap(ChooseSpec::SpecificObject(src))],
    ));
    resolve(g);
    assert!(!g.is_tapped(src));
}
fn while_tapped(c: &Case) {
    let cases: &[&str] = match c.id {
        46620 => &["ok", "retap", "power"],
        55083 | 75367 | 57142 => &["ok", "retap", "reclaim"],
        57141 => &["island", "return"],
        72391 => &["ok", "untap"],
        72393 => &["post", "power", "island"],
        46622 => &["transfer"],
        46621 | 55084 | 75368 | 57140 => &["post"],
        _ => &["gone"],
    };
    for &k in cases {
        let mut g = game();
        let src = add(&mut g, A, &c.def);
        let d = CardDefinitionBuilder::new(CardId::new(), "Island")
            .card_types(vec![Land])
            .subtypes(vec![Subtype::Island])
            .build();
        let owner = if c.name == "Vedalken Shackles" { A } else { B };
        let island = add(&mut g, owner, &d);
        if c.name == "Seasinger" {
            add(&mut g, A, &d);
        }
        let mut d = piece(&[Creature]);
        d.card.supertypes.push(Supertype::Legendary);
        let x = add(&mut g, B, &d);
        if matches!(c.id, 46620 | 46621 | 55083 | 75367 | 57142) {
            tap_stealer(&mut g, src, x);
        } else {
            g.tap(src);
            ability(&mut g, src, true, 0, vec![Target::Object(x)]);
        }
        match k {
            "retap" => {
                untap_effect(&mut g, src);
                g.tap(src);
            }
            "reclaim" => {
                take(&mut g, B, src);
                take(&mut g, A, src);
            }
            "power" => pump(&mut g, x),
            "untap" => {
                g.untap(src);
            }
            "island" | "return" => {
                remove(&mut g, island);
                if k == "return" {
                    add(
                        &mut g,
                        B,
                        &CardDefinitionBuilder::new(CardId::new(), "New island")
                            .card_types(vec![Land])
                            .subtypes(vec![Subtype::Island])
                            .build(),
                    );
                }
            }
            _ => {}
        }
        resolve(&mut g);
        if matches!(k, "retap" | "reclaim" | "island" | "power" | "untap") {
            assert_eq!(
                g.current_controller(x),
                Some(B),
                "duration condition interrupted: {k}"
            );
            continue;
        }
        control(&g, x, A);
        if k == "gone" {
            remove(&mut g, src);
        } else {
            if k == "transfer" {
                take(&mut g, B, src);
                control(&g, x, A);
            }
            if k == "post" {
                if c.name == "Vedalken Shackles" {
                    remove(&mut g, island);
                    pump(&mut g, x);
                    control(&g, x, A);
                }
                change(&mut g, x, Modification::AddAbility(StaticAbility::shroud()));
                control(&g, x, A);
                change(&mut g, x, Modification::SetCardTypes(vec![Artifact]));
                control(&g, x, A);
            }
            g.untap(src);
            g.refresh_continuous_state().unwrap();
        }
        control(&g, x, B);
    }
}
fn merieke(c: &Case) {
    let mut g = game();
    let src = add(&mut g, A, &c.def);
    let x = unit(&mut g, B);
    g.tap(src);
    ability(&mut g, src, true, 0, vec![Target::Object(x)]);
    resolve(&mut g);
    control(&g, x, A);
    let _ = drain(&mut g);
    match c.id {
        41811 => {
            // A direct flag change does not emit the untap event.
            untap_effect(&mut g, src);
        }
        41812 => remove(&mut g, src),
        _ => take(&mut g, B, src),
    }
    g.refresh_continuous_state().unwrap();
    control(&g, x, if c.id == 41811 { A } else { B });
    let mut q = drain(&mut g);
    assert_eq!(q.entries.len(), usize::from(c.id != 41813));
    if c.id != 41813 {
        let key = g.object(x).unwrap().stable_id;
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        resolve(&mut g);
        assert!(
            g.player(B)
                .unwrap()
                .graveyard
                .contains(&g.find_object_by_stable_id(key).unwrap())
        );
    }
}
fn freeze(c: &Case) {
    for interrupted in [false, true] {
        let mut g = three();
        let src = add(&mut g, A, &c.def);
        let mut d = piece(&[Creature]);
        d.card.mana_cost = Some(ManaCost::from_symbols(vec![ManaSymbol::Red]));
        let x = add(&mut g, B, &d);
        ability(&mut g, src, false, 0, vec![Target::Object(x)]);
        if interrupted && c.id == 18937 {
            remove(&mut g, src);
        }
        resolve(&mut g);
        assert!(g.is_tapped(x));
        let target = matches!(c.id, 32120 | 41679);
        if interrupted && c.id != 18937 {
            if target {
                take(&mut g, C, x);
            } else {
                take(&mut g, C, src);
                take(&mut g, A, src);
            }
        }
        g.turn.active_player = if target && interrupted { C } else { B };
        execute_untap_step(&mut g);
        assert_eq!(g.is_tapped(x), !interrupted || target);
    }
}
fn grant(c: &Case) {
    let mut g = game();
    let src = add(&mut g, A, &c.def);
    let x = add(&mut g, A, &piece(&[Artifact]));
    let active = |g: &GameState| {
        if c.name == "Aegis Angel" {
            g.object_has_ability(x, &StaticAbility::indestructible())
        } else {
            g.current_abilities(x)
                .unwrap()
                .iter()
                .any(|a| matches!(a.kind, AbilityKind::Activated(_)))
        }
    };
    assert!(!active(&g));
    ability(&mut g, src, false, 0, vec![Target::Object(x)]);
    resolve(&mut g);
    assert!(active(&g));
    if matches!(c.id, 661 | 51316 | 51320) {
        remove(&mut g, src);
    } else {
        take(&mut g, B, src);
        assert!(!active(&g));
        take(&mut g, A, src);
    }
    assert!(!active(&g));
}
fn once(c: &Case) {
    for used in [false, true] {
        let mut g = game();
        let src = add(&mut g, A, &c.def);
        for p in [A, B] {
            add(&mut g, p, &piece(&[Land]));
            let pool = &mut g.player_mut(p).unwrap().mana_pool;
            pool.add(ManaSymbol::Green, 4);
            pool.add(ManaSymbol::Blue, 1);
        }
        let op = |g: &GameState, p| {
            ironsmith::compute_legal_actions(g, p)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==src))
        };
        let a = op(&g, A).unwrap();
        if used {
            super::myriad::act(&mut g, A, a, &mut First).unwrap();
            resolve(&mut g);
        }
        take(&mut g, B, src);
        g.turn.priority_player = Some(B);
        assert_eq!(op(&g, B).is_some(), !used);
        g.turn.turn_number += 1;
        g.turn_store.turn_history.clear_for_new_turn();
        assert!(op(&g, B).is_some());
    }
}
fn duration(c: &Case) {
    let n = c.name.as_str();
    let permanent = c.scenario == "forever";
    for early in [false, true] {
        let mut g = game();
        let src = add(&mut g, A, &c.def);
        if n == "Beguiler of Wills" {
            // Its power-one target must stay legal if the source leaves
            // before resolution. Pump only after gaining control.
            unit(&mut g, A);
        }
        let mut d = piece(if matches!(n, "Aladdin" | "Pyreswipe Hawk") {
            &[Artifact]
        } else {
            &[Creature]
        });
        if n == "Thrull Champion" {
            d.card.subtypes.push(Subtype::Thrull);
        }
        let x = add(&mut g, if n == "Sky Swallower" { A } else { B }, &d);
        if n == "Cytoplast Manipulator" {
            g.add_counters(x, CounterType::PlusOnePlusOne, 1);
        }
        let act = !matches!(
            n,
            "Sower of Temptation" | "The Akroan War" | "Pyreswipe Hawk" | "Sky Swallower"
        );
        let idx = usize::from(matches!(
            n,
            "Pyreswipe Hawk" | "Nicol Bolas, Planeswalker" | "Piper of the Swarm"
        ));
        if matches!(
            n,
            "Thrull Champion" | "Aladdin" | "Cytoplast Manipulator" | "Beguiler of Wills"
        ) {
            g.tap(src);
        }
        ability(
            &mut g,
            src,
            act,
            idx,
            if matches!(n, "Jinxed Idol" | "Sky Swallower") {
                vec![Target::Player(B)]
            } else {
                vec![Target::Object(x)]
            },
        );
        if n == "Jinxed Idol" {
            resolve(&mut g);
            control(&g, src, B);
            execute_cleanup_step(&mut g);
            control(&g, src, B);
            continue;
        }
        if early {
            if n == "Kellogg, Dangerous Mind" {
                take(&mut g, B, src);
            } else {
                remove(&mut g, src);
            }
        }
        resolve(&mut g);
        if n == "Sky Swallower" {
            control(&g, x, B);
            if !early {
                remove(&mut g, src);
            }
            control(&g, x, B);
            continue;
        }
        if early && !permanent {
            control(&g, x, B);
            continue;
        }
        control(&g, x, A);
        if permanent {
            if n == "Captivating Vampire" {
                assert!(g.current_has_subtype(x, Subtype::Vampire));
            }
            pump(&mut g, x);
            if !early {
                remove(&mut g, src);
            }
            execute_cleanup_step(&mut g);
            control(&g, x, A);
            let old = g.move_object_by_effect(x, Zone::Exile).unwrap();
            let fresh = g.move_object_by_effect(old, Zone::Battlefield).unwrap();
            control(&g, fresh, B);
        } else {
            if n == "Aladdin" {
                change(&mut g, x, Modification::SetCardTypes(vec![Enchantment]));
                control(&g, x, A);
                g.untap(src);
                g.tap(src);
                let y = add(&mut g, B, &d);
                ability(&mut g, src, true, 0, vec![Target::Object(y)]);
                resolve(&mut g);
                control(&g, y, A);
                control(&g, x, A);
            }
            if n == "Cytoplast Manipulator" {
                g.remove_counters(x, CounterType::PlusOnePlusOne, 1, None, None)
                    .unwrap();
                control(&g, x, A);
            }
            if matches!(n, "Sower of Temptation" | "Cytoplast Manipulator") {
                take(&mut g, B, src);
                control(&g, x, A);
            }
            if n == "Thrull Champion" {
                execute_untap_step(&mut g);
                assert!(!g.is_tapped(src));
                control(&g, x, A);
            }
            remove(&mut g, src);
            control(&g, x, B);
        }
    }
}
fn crown(c: &Case) {
    for active in [false, true] {
        let mut g = game();
        let src = add(&mut g, A, &c.def);
        let x = unit(&mut g, B);
        add(&mut g, A, &real("Scepter of Empires"));
        let throne = real("Throne of Empires");
        let old = (!active).then(|| add(&mut g, A, &throne));
        g.tap(src);
        ability(&mut g, src, true, 0, vec![Target::Object(x)]);
        if let Some(y) = old {
            remove(&mut g, y);
        } else {
            add(&mut g, A, &throne);
        }
        resolve(&mut g);
        control(&g, x, if active { A } else { B });
        assert_eq!(g.is_tapped(x), !active);
    }
}
fn all(c: &Case) {
    let exchange = c.name == "Reins of Power";
    for (ours, theirs) in [(true, true), (false, true), (true, false), (false, false)] {
        let mut g = three();
        let permanent = add(&mut g, A, &piece(&[Artifact]));
        let mut bodies = vec![];
        for (p, present) in [(A, ours), (B, theirs), (C, true)] {
            if present {
                let x = unit(&mut g, p);
                g.tap(x);
                bodies.push((p, x));
            }
        }
        if c.name.starts_with("Tibalt") {
            let s = add(&mut g, A, &c.def);
            ability(&mut g, s, true, 2, vec![]);
        } else {
            cast(
                &mut g,
                &c.def,
                A,
                if exchange {
                    vec![Target::Player(B)]
                } else {
                    vec![]
                },
            );
        }
        resolve(&mut g);
        control(&g, permanent, A);
        for &(p, x) in &bodies {
            let other = exchange && p == C;
            control(
                &g,
                x,
                if other {
                    C
                } else if exchange && p == A {
                    B
                } else {
                    A
                },
            );
            assert_eq!(g.is_tapped(x), other);
            assert_eq!(g.object_has_ability(x, &StaticAbility::haste()), !other);
        }
        execute_cleanup_step(&mut g);
        for (p, x) in bodies {
            control(&g, x, p);
        }
    }
}
fn ultimate(c: &Case) {
    let mut g = game();
    let src = add(&mut g, A, &c.def);
    let x = unit(&mut g, A);
    let y = add(&mut g, B, &piece(&[Artifact]));
    let land = add(&mut g, B, &piece(&[Land]));
    if c.id == 1989 {
        let key = g.object(x).unwrap().stable_id;
        take(&mut g, B, x);
        ability(&mut g, src, true, 1, vec![Target::Object(x)]);
        resolve(&mut g);
        let z = g.find_object_by_stable_id(key).unwrap();
        assert_ne!(x, z);
        control(&g, z, A);
    } else {
        ability(&mut g, src, true, 2, vec![]);
        resolve(&mut g);
        control(&g, src, A);
        control(&g, x, B);
        control(&g, y, A);
        control(&g, land, B);
        remove(&mut g, src);
        execute_cleanup_step(&mut g);
        control(&g, x, B);
        control(&g, y, A);
    }
}
fn combat(c: &Case) {
    let mut g = game();
    let shield = c.id == 58464;
    let (active, defender) = if shield || c.id == 17333 {
        (A, B)
    } else {
        (B, A)
    };
    let x = unit(&mut g, if shield { B } else { active });
    if shield {
        let src = add(&mut g, A, &c.def);
        ability(&mut g, src, false, 0, vec![Target::Object(x)]);
        resolve(&mut g);
        control(&g, x, A);
    }
    let y = unit(&mut g, active);
    g.turn.active_player = active;
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut q = TriggerQueue::new();
    let mut combat = CombatState::default();
    let ds = [x, y]
        .into_iter()
        .map(|id| {
            g.remove_summoning_sickness(id);
            AttackerDeclaration {
                creature: id,
                target: AttackTarget::Player(defender),
            }
        })
        .collect::<Vec<_>>();
    ironsmith::apply_attacker_declarations(&mut g, &mut combat, &mut q, &ds).unwrap();
    g.combat = Some(combat);
    assert!(g.is_tapped(x));
    if shield {
        g.remove_counters(x, CounterType::Shield, 1, None, None)
            .unwrap();
        g.refresh_continuous_state().unwrap();
        control(&g, x, B);
    } else {
        cast(&mut g, &c.def, A, vec![Target::Object(x)]);
        resolve(&mut g);
        assert!(!g.is_tapped(x));
        control(&g, x, A);
    }
    let mut now = g.combat.clone().unwrap();
    assert_eq!(now.attackers.len(), 1);
    assert_eq!(now.attackers[0].creature, y);
    if c.id == 17335 {
        g.turn.step = Some(Step::DeclareBlockers);
        declare_blockers(&mut g, &mut now, vec![(x, y)]).unwrap();
    }
    if shield {
        ironsmith::execute_combat_damage_step(&mut g, &now, false);
        assert_eq!(g.player(B).unwrap().life, 19);
    }
}
fn temporary(c: &Case) {
    let n = c.name.as_str();
    let own = matches!(
        c.id,
        1428 | 2438
            | 12173
            | 17814
            | 27559
            | 32941
            | 35095
            | 36423
            | 53246
            | 56140
            | 60248
            | 60744
            | 71666
            | 76678
    );
    let variants = if c.id == 17814 {
        vec!["mine", "no"]
    } else if matches!(c.id, 27557 | 27560) {
        vec!["goat", "other"]
    } else if c.id == 1427 {
        vec!["legend"]
    } else if c.id == 53246 {
        vec!["mine", "high", "lizard"]
    } else if matches!(c.id, 12173 | 32941) {
        vec!["untapped", "mine", "self"]
    } else if own {
        vec!["mine", "untapped"]
    } else {
        vec!["untapped", "tapped"]
    };
    for k in variants {
        let mut g = three();
        let p = if matches!(k, "mine" | "no" | "self") {
            A
        } else {
            B
        };
        let is_spell = matches!(
            n,
            "Goatnap"
                | "Mass Mutiny"
                | "Song-Mad Treachery // Song-Mad Ruins"
                | "Wrangle"
                | "Unwilling Recruit"
        );
        let src = (!is_spell).then(|| add(&mut g, A, &c.def));
        let mut d = piece(if n == "Magus of the Unseen" {
            &[Artifact]
        } else {
            &[Creature]
        });
        if k == "legend" {
            d.card.supertypes.push(Supertype::Legendary);
            add(&mut g, A, &d);
        }
        if k == "goat" {
            d.card.subtypes.push(Subtype::Goat);
        }
        let x = if k == "self" {
            src.unwrap()
        } else {
            add(&mut g, p, &d)
        };
        if k == "mine" || k == "tapped" || k == "self" || k == "no" {
            g.tap(x);
        }
        if c.id == 76044 {
            g.add_counters(x, CounterType::PlusOnePlusOne, 3);
            add(&mut g, A, &real("Glorious Anthem"));
            assert_eq!(g.current_power(x), Some(4));
        }
        let mut targets = vec![Target::Object(x)];
        let extra = if c.id == 43291 && k == "tapped" {
            let y = unit(&mut g, C);
            targets.push(Target::Object(y));
            Some(y)
        } else {
            None
        };
        if let Some(src) = src {
            let act = matches!(
                n,
                "Angrath, the Flame-Chained"
                    | "Sarkhan Vol"
                    | "Captivating Crew"
                    | "Magus of the Unseen"
                    | "Smelt-Ward Ignus"
            );
            let index = usize::from(matches!(
                n,
                "Angrath, the Flame-Chained" | "Sarkhan Vol" | "Infernal Captor"
            ));
            if n == "Magus of the Unseen" {
                g.tap(src);
            }
            ability(&mut g, src, act, index, targets);
            if n == "Smelt-Ward Ignus" {
                remove(&mut g, src);
            }
        } else {
            let spell = cast(&mut g, &c.def, A, targets);
            if c.id == 71666 {
                g.object_mut(spell).unwrap().x_value = Some(3);
                g.stack.last_mut().unwrap().x_value = Some(3);
            }
        }
        if matches!(k, "high" | "lizard") {
            pump(&mut g, x);
            if k == "lizard" {
                let mut d = piece(&[Creature]);
                d.card.subtypes.push(Subtype::Lizard);
                add(&mut g, A, &d);
            }
        }
        if k == "no" {
            choose(&mut g, false);
            assert!(g.is_tapped(x));
            assert!(!g.object_has_ability(x, &StaticAbility::haste()));
            continue;
        }
        resolve(&mut g);
        if k == "high" {
            assert_eq!(g.current_power(x), Some(7));
            assert_eq!(
                g.current_controller(x),
                Some(B),
                "high power with no other Lizard"
            );
            continue;
        }
        control(&g, x, A);
        assert!(!g.is_tapped(x));
        assert!(g.object_has_ability(x, &StaticAbility::haste()));
        if let Some(y) = extra {
            control(&g, y, A);
        }
        if c.id == 71666 {
            assert_eq!(g.current_power(x), Some(4));
        }
        if k == "legend" {
            let specs = ironsmith::rules::state_based::get_legend_rule_specs(&g);
            assert_eq!(specs.len(), 1);
            assert_eq!(specs[0].0, A);
            assert!(specs[0].1.legends.contains(&x));
            ironsmith::rules::state_based::apply_legend_rule_choice(&mut g, x).unwrap();
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&i| g.object(i).unwrap().name == "Witness")
                    .count(),
                1
            );
            assert_eq!(
                g.player(A).unwrap().graveyard.len() + g.player(B).unwrap().graveyard.len(),
                1
            );
            continue;
        }
        if matches!(k, "goat" | "other") {
            let power = if k == "goat" { 4 } else { 1 };
            assert_eq!(g.current_power(x), Some(power));
            change(
                &mut g,
                x,
                Modification::SetSubtypes(vec![if k == "goat" {
                    Subtype::Elf
                } else {
                    Subtype::Goat
                }]),
            );
            assert_eq!(g.current_power(x), Some(power));
        }
        if c.id == 76044 {
            assert_eq!(g.current_power(x), Some(5));
        }
        if c.id == 20965 || c.id == 60247 {
            pump(&mut g, x);
            if c.id == 20965 {
                remove(&mut g, src.unwrap());
            }
            control(&g, x, A);
        }
        execute_cleanup_step(&mut g);
        control(&g, x, p);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "spell" => spell(c),
        "swap" => swap(c),
        "while" => while_tapped(c),
        "forever" | "source" => duration(c),
        "freeze" => freeze(c),
        "once" => once(c),
        "grant" => grant(c),
        "temporary" => temporary(c),
        "destroy" => merieke(c),
        "crown" => crown(c),
        "all" => all(c),
        "combat" => combat(c),
        "ultimate" => ultimate(c),
        _ => unreachable!(),
    }
}
