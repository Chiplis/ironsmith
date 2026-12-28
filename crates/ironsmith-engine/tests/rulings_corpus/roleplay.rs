//! Use token templates from the card's actual program. The template checks
//! intentionally isolate the resulting Aura from outer costs and modes.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    ChooseSpec, CombatState, DecisionMaker, Effect, ManaCost, ManaSymbol, ObjectFilter,
    SelectObjectsContext, StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue,
    cards::tokens::{
        monster_role_token_definition, squirrel_token_definition, treasure_token_definition,
    },
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectOptionsContext},
    effects::{CreateTokenCopyEffect, CreateTokenEffect, MoveToZoneEffect},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::{AttachmentTarget, ObjectKind},
};
fn resolve(g: &mut GameState, dm: &mut impl DecisionMaker) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, targets: Vec<Target>) {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, p).with_targets(targets));
    resolve(g, &mut First);
}
fn create(g: &mut GameState, p: PlayerId, d: CardDefinition, n: i32, dm: &mut impl DecisionMaker) {
    let id = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        id,
        p,
        vec![Effect::create_tokens(d, n)],
    ));
    resolve(g, dm);
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&i| g.object(i).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn events(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|a| a.source == id);
    q
}
fn visit(e: &Effect, f: &mut dyn FnMut(&Effect)) {
    f(e);
    e.visit_child_effects(&mut |inner| visit(inner, f));
}
fn scan(d: &CardDefinition, f: &mut dyn FnMut(&Effect)) {
    for program in d
        .spell_effect
        .iter()
        .chain(d.abilities.iter().filter_map(|a| match &a.kind {
            AbilityKind::Activated(a) => Some(&a.effects),
            AbilityKind::Triggered(t) => Some(&t.effects),
            _ => None,
        }))
    {
        for e in program.flattened_default_effects() {
            visit(e, f);
        }
    }
}
fn roles(c: &Case, names: &str) {
    for name in names.split(',') {
        let mut found = None;
        for face in &c.faces {
            scan(face, &mut |e| {
                if let Some(t) = e.downcast_ref::<CreateTokenEffect>() {
                    if t.token.card.name.eq_ignore_ascii_case(name) {
                        found = Some(t.token.clone());
                    }
                }
            });
        }
        let mut g = game();
        let host = creature(&mut g, "Host", 2, 3);
        if c.name == "Giant Inheritance" {
            // The attack trigger belongs to the enchanted creature.
            let aura = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(host)));
            g.refresh_continuous_state().unwrap();
            for ability in g.current_abilities(host).unwrap() {
                if let AbilityKind::Triggered(t) = ability.kind {
                    for e in t.effects.flattened_default_effects() {
                        visit(e, &mut |child| {
                            if let Some(template) = child.downcast_ref::<CreateTokenEffect>() {
                                if template.token.card.name.eq_ignore_ascii_case(name) {
                                    found = Some(template.token.clone());
                                }
                            }
                        });
                    }
                }
            }
            g.move_object_by_effect(aura, Zone::Exile).unwrap();
            g.refresh_continuous_state().unwrap();
        }
        create(
            &mut g,
            A,
            found.unwrap_or_else(|| panic!("missing {name} Role template")),
            1,
            &mut First,
        );
        let ts = tokens(&g);
        assert_eq!(ts.len(), 1);
        let role = ts[0];
        assert!(
            g.current_has_subtype(role, Subtype::Role)
                && g.current_has_subtype(role, Subtype::Aura)
        );
        assert_eq!(
            g.object(role).unwrap().attached_to,
            Some(AttachmentTarget::Object(host))
        );
        assert!(g.object(role).unwrap().name.eq_ignore_ascii_case(name));
        let (p, t) = match name {
            "cursed" => (1, 1),
            "young hero" => (2, 3),
            _ => (3, 4),
        };
        assert_eq!(g.calculated_power(host), Some(p));
        assert_eq!(g.calculated_toughness(host), Some(t));
        match name {
            "monster" => assert!(g.object_has_ability(host, &StaticAbility::trample())),
            "royal" => assert_eq!(ironsmith::targeting::get_ward_costs(&g, host, B).len(), 1),
            "wicked" => {
                g.move_object_by_effect(role, Zone::Graveyard).unwrap();
                let mut q = events(&mut g, role);
                assert_eq!(q.entries.len(), 1);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                resolve(&mut g, &mut First);
                assert_eq!(g.player(B).unwrap().life, 19);
            }
            "young hero" | "sorcerer" => {
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                g.remove_summoning_sickness(host);
                let mut combat = CombatState::default();
                let mut q = TriggerQueue::new();
                ironsmith::apply_attacker_declarations(
                    &mut g,
                    &mut combat,
                    &mut q,
                    &[AttackerDeclaration {
                        creature: host,
                        target: AttackTarget::Player(B),
                    }],
                )
                .unwrap();
                g.combat = Some(combat);
                assert_eq!(q.entries.len(), 1);
                if name == "young hero" {
                    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                    resolve(&mut g, &mut First);
                    assert_eq!(g.counter_count(host, CounterType::PlusOnePlusOne), 1);
                }
            }
            "virtuous" => {
                g.create_object_from_definition(
                    &CardDefinitionBuilder::new(CardId::new(), "Extra")
                        .card_types(vec![Enchantment])
                        .build(),
                    A,
                    Zone::Battlefield,
                );
                assert_eq!(g.calculated_power(host), Some(4));
            }
            _ => {}
        }
    }
}

fn depart(c: &Case) {
    for owner in [A, B] {
        let mut g = game();
        let host = creature(&mut g, "Creature", 3, 3);
        create(
            &mut g,
            owner,
            monster_role_token_definition(),
            1,
            &mut First,
        );
        let role = tokens(&g)[0];
        assert_eq!(
            g.object(role).unwrap().attached_to,
            Some(AttachmentTarget::Object(host))
        );
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let grave = g.move_object_by_effect(role, Zone::Graveyard).unwrap();
        assert!(g.player(owner).unwrap().graveyard.contains(&grave));
        let q = events(&mut g, id);
        assert_eq!(q.entries.len(), usize::from(owner == A));
        ironsmith::apply_state_based_actions(&mut g).unwrap();
        assert!(!g.player(owner).unwrap().graveyard.contains(&grave));
    }
}

struct Pick {
    desired: Option<ObjectId>,
    last: bool,
    accept: bool,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.accept && c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(id) = self.desired.filter(|_| self.accept) {
            if c.candidates.iter().any(|a| a.id == id && a.legal) {
                return vec![id];
            }
        }
        c.candidates
            .iter()
            .filter(|a| a.legal)
            .take(if self.accept { c.min.max(1) } else { c.min })
            .map(|a| a.id)
            .collect()
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if !self.accept {
            if let Some(opt) = c
                .options
                .iter()
                .find(|o| o.legal && o.description.starts_with("Do not apply"))
            {
                return vec![opt.index];
            }
        }
        let mut options: Vec<_> = c
            .options
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.index)
            .collect();
        if self.last {
            options.reverse();
        }
        options.truncate(if self.accept { c.min.max(1) } else { c.min });
        options
    }
}
fn simultaneous(c: &Case, ty: CardType) {
    struct Select(ObjectId);
    impl DecisionMaker for Select {
        fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
            if c.description == "Choose what to copy as this permanent enters" {
                assert!(
                    !c.options.iter().any(|o| o.legal
                        && o.object_id
                            .and_then(|id| g.object(id))
                            .is_some_and(|obj| obj.name == "Concurrent")),
                    "simultaneous entrant offered as a copy option"
                );
                let prior = c
                    .options
                    .iter()
                    .find(|o| o.legal && o.object_id == Some(self.0))
                    .expect("preexisting copy candidate");
                return vec![prior.index];
            }
            First.decide_options(g, c)
        }
        fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
            c.can_accept
        }
        fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
            let choices: Vec<_> = c
                .candidates
                .iter()
                .filter(|o| o.legal)
                .map(|o| o.id)
                .collect();
            assert!(
                !choices
                    .iter()
                    .any(|&i| g.object(i).is_some_and(|o| o.name == "Concurrent")),
                "simultaneous entrant offered"
            );
            choices.into_iter().take(1).collect()
        }
    }
    for reverse in [false, true] {
        let mut g = game();
        let candidate = |name| {
            let mut b = CardDefinitionBuilder::new(CardId::new(), name).card_types(vec![ty]);
            if ty == Creature {
                b = b.power_toughness(PowerToughness::fixed(4, 5));
            }
            b.build()
        };
        let owner = if matches!(
            c.name.as_str(),
            "Mocking Doppelganger" | "Malleable Impostor"
        ) {
            B
        } else {
            A
        };
        let prior = g.create_object_from_definition(&candidate("Prior"), owner, Zone::Battlefield);
        let mut defs = [(candidate("Concurrent"), owner), (c.def.clone(), A)];
        if reverse {
            defs.reverse();
        }
        let ids = defs.map(|(d, p)| g.create_object_from_definition(&d, p, Zone::Hand));
        let stable = ids.map(|i| g.object(i).unwrap().stable_id);
        g.push_to_stack(StackEntry::ability(
            prior,
            A,
            vec![Effect::new(MoveToZoneEffect::new(
                ChooseSpec::All(ObjectFilter::default().in_zone(Zone::Hand)),
                Zone::Battlefield,
                false,
            ))],
        ));
        resolve(&mut g, &mut Select(prior));
        let [a, b] = stable.map(|s| g.find_object_by_stable_id(s).unwrap());
        let (clone, other) = if reverse { (a, b) } else { (b, a) };
        assert!(g.battlefield.contains(&clone) && g.battlefield.contains(&other));
        assert_eq!(g.current_name(clone).unwrap(), "Prior");
        assert_eq!(g.current_name(other).unwrap(), "Concurrent");
    }
}

fn names(c: &Case) {
    let mut g = game();
    if c.name == "Audience with Trostani" {
        for _ in 0..4 {
            g.create_object_from_definition(&c.def, A, Zone::Library);
        }
        for n in 1..=2 {
            spell(&mut g, &c.def, A, vec![]);
            assert_eq!(g.player(A).unwrap().hand.len(), n);
            assert_eq!(tokens(&g).len(), n);
            for id in tokens(&g) {
                assert_eq!(g.object(id).unwrap().name, "Plant Token");
            }
        }
        return;
    }
    thread_local! {static ALARM:CardDefinition=super::subject(&serde_json::json!({"route":"raise-the-alarm","faces":["Raise the Alarm"]})).remove(0);}
    ALARM.with(|d| spell(&mut g, d, B, vec![]));
    let troops = tokens(&g);
    assert_eq!(troops.len(), 2);
    for &id in &troops {
        assert_eq!(g.object(id).unwrap().name, "Soldier Token");
    }
    let decoy = CardDefinitionBuilder::new(CardId::new(), "Soldier")
        .card_types(vec![Creature])
        .subtypes(vec![Subtype::Soldier])
        .power_toughness(PowerToughness::fixed(1, 1))
        .build();
    let other = g.create_object_from_definition(&decoy, B, Zone::Battlefield);
    let target = vec![Target::Object(troops[0])];
    if matches!(c.name.as_str(), "Deputy of Detention" | "Izzet Staticaster") {
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let program = c
            .def
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Activated(a) => Some(a.effects.clone()),
                AbilityKind::Triggered(a) => Some(a.effects.clone()),
                _ => None,
            })
            .unwrap();
        g.push_to_stack(StackEntry::ability(src, A, program).with_targets(target));
        resolve(&mut g, &mut First);
    } else {
        spell(&mut g, &c.def, A, target);
    }
    for id in troops {
        match c.name.as_str() {
            "Bile Blight" => assert_eq!(g.calculated_power(id), Some(-2)),
            "Echoing Courage" => assert_eq!(g.calculated_power(id), Some(3)),
            "Homing Lightning" => assert_eq!(g.damage_on(id), 4),
            "Izzet Staticaster" => assert_eq!(g.damage_on(id), 1),
            _ => assert!(!g.battlefield.contains(&id)),
        }
    }
    assert!(g.battlefield.contains(&other));
    assert_eq!(g.damage_on(other), 0);
    assert_eq!(g.calculated_power(other), Some(1));
}

fn nested(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let base = CardDefinitionBuilder::new(CardId::new(), "Original")
        .card_types(vec![Artifact, Creature])
        .power_toughness(PowerToughness::fixed(3, 4))
        .mana_cost(ManaCost::from_symbols(vec![
            ManaSymbol::X,
            ManaSymbol::Green,
        ]))
        .build();
    let p = if c.name.starts_with("Kambal,") { B } else { A };
    let original = g.create_object_from_definition(&base, p, Zone::Battlefield);
    g.push_to_stack(StackEntry::ability(
        original,
        p,
        vec![Effect::new(CreateTokenCopyEffect::one(
            ChooseSpec::SpecificObject(original),
        ))],
    ));
    resolve(&mut g, &mut First);
    let originals = |g: &GameState| {
        tokens(g)
            .into_iter()
            .filter(|&x| g.object(x).unwrap().name == "Original")
            .collect::<Vec<_>>()
    };
    let first = originals(&g);
    assert_eq!(first.len(), 1);
    let token = first[0];
    g.add_counters(token, CounterType::PlusOnePlusOne, 2)
        .unwrap();
    assert_eq!(g.calculated_power(token), Some(5));
    if p == B {
        let mut q = events(&mut g, src);
        assert_eq!(q.entries.len(), 1);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        resolve(&mut g, &mut First);
    } else {
        let mut copy = None;
        let mut extract = |e: &Effect| {
            if let Some(t) = e.downcast_ref::<CreateTokenCopyEffect>() {
                copy = Some(t.clone());
            }
        };
        if c.name.starts_with("Ghired,") {
            for a in g.current_abilities(src).unwrap().iter() {
                if let AbilityKind::Activated(a) = &a.kind {
                    for e in a.effects.flattened_default_effects() {
                        visit(e, &mut extract);
                    }
                }
            }
        } else {
            scan(&c.def, &mut extract);
        }
        let mut effect = copy.expect("compiled copy instruction");
        effect.target = ChooseSpec::SpecificObject(token);
        g.push_to_stack(StackEntry::ability(src, A, vec![Effect::new(effect)]));
        resolve(&mut g, &mut First);
    }
    let copies = originals(&g);
    assert_eq!(copies.len(), 2);
    let new = *copies.iter().find(|&&x| x != token).unwrap();
    assert_eq!(g.current_controller(new), Some(A));
    assert_eq!(g.calculated_power(new), Some(3));
    assert_eq!(g.calculated_toughness(new), Some(4));
    assert_eq!(
        ironsmith::UnifiedObjectSnapshot::from_object(g.object(new).unwrap(), &g).mana_value(),
        1
    );
    assert_eq!(g.counter_count(new, CounterType::PlusOnePlusOne), 0);
}

fn replace(c: &Case, k: &str) {
    thread_local! {static DOUBLE:CardDefinition=super::subject(&serde_json::json!({"route":"anointed-procession","faces":["Anointed Procession"]})).remove(0);}
    if k == "order" {
        let mut results = vec![];
        for last in [false, true] {
            let mut g = game();
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            DOUBLE.with(|d| g.create_object_from_definition(d, A, Zone::Battlefield));
            create(
                &mut g,
                A,
                treasure_token_definition(),
                2,
                &mut Pick {
                    desired: None,
                    last,
                    accept: true,
                },
            );
            let counts = [Subtype::Treasure, Subtype::Thopter].map(|s| {
                tokens(&g)
                    .into_iter()
                    .filter(|&i| g.current_has_subtype(i, s))
                    .count()
            });
            results.push(counts);
        }
        results.sort();
        assert_eq!(results, vec![[4, 1], [4, 2]]);
    } else if k == "moonlight" {
        let mut g = game();
        g.create_object_from_definition(&c.def, A, Zone::Library);
        spell(&mut g, &c.def, A, vec![]);
        create(&mut g, A, squirrel_token_definition(), 1, &mut First);
        assert!(tokens(&g).is_empty());
        assert_eq!(g.exile.len(), 1);
        ironsmith::apply_state_based_actions(&mut g).unwrap();
        assert!(g.exile.is_empty());
        create(&mut g, A, treasure_token_definition(), 1, &mut First);
        assert_eq!(tokens(&g).len(), 1);
    } else if c.name == "Crafty Cutpurse" {
        let mut g = game();
        if k == "earlier" {
            create(&mut g, B, treasure_token_definition(), 1, &mut First);
        }
        if k == "take" {
            DOUBLE.with(|d| g.create_object_from_definition(d, B, Zone::Battlefield));
            let mut control = g.clone();
            create(&mut control, B, squirrel_token_definition(), 2, &mut First);
            assert_eq!(
                tokens(&control).len(),
                4,
                "Procession alone doubles the event"
            );
        }
        for p in if k == "two" { vec![A, B] } else { vec![A] } {
            let src = g.create_object_from_definition(&c.def, p, Zone::Battlefield);
            let e = c
                .def
                .abilities
                .iter()
                .find_map(|a| {
                    if let AbilityKind::Triggered(t) = &a.kind {
                        Some(t.effects.clone())
                    } else {
                        None
                    }
                })
                .unwrap();
            g.push_to_stack(StackEntry::ability(src, p, e));
            resolve(&mut g, &mut First);
        }
        create(&mut g, B, squirrel_token_definition(), 2, &mut First);
        let ts = tokens(&g);
        assert_eq!(
            ts.len(),
            2 + usize::from(k == "earlier"),
            "token controllers {:?}",
            ts.iter()
                .map(|&x| g.current_controller(x))
                .collect::<Vec<_>>()
        );
        for x in ts {
            let who = if k == "two" || g.current_has_subtype(x, Subtype::Treasure) {
                B
            } else {
                A
            };
            assert_eq!(g.current_controller(x), Some(who));
        }
    } else {
        let mut g = game();
        let host = creature(&mut g, "Model", 3, 4);
        if k == "first" {
            create(&mut g, A, treasure_token_definition(), 1, &mut First);
        }
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        if c.name == "Moonlit Meditation" {
            assert!(g.attach_object_to_target(src, AttachmentTarget::Object(host)));
        }
        if k == "declined" {
            create(
                &mut g,
                A,
                treasure_token_definition(),
                1,
                &mut Pick {
                    desired: None,
                    accept: false,
                    last: true,
                },
            );
        }
        let mut dm = Pick {
            desired: Some(host),
            accept: true,
            last: false,
        };
        let count = |g: &GameState| {
            tokens(g)
                .into_iter()
                .filter(|&x| g.object(x).unwrap().name == "Model")
                .count()
        };
        create(&mut g, A, treasure_token_definition(), 2, &mut dm);
        let expected = if k == "noncreature" { 2 } else { 0 };
        assert_eq!(count(&g), expected);
        create(&mut g, A, treasure_token_definition(), 1, &mut dm);
        assert_eq!(count(&g), expected);
        g.next_turn();
        g.next_turn();
        assert_eq!(g.turn.active_player, A);
        create(&mut g, A, treasure_token_definition(), 2, &mut dm);
        assert_eq!(count(&g), expected + 2);
    }
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        s if s.starts_with("role:") => roles(c, &s[5..]),
        "clone:land" => simultaneous(c, Land),
        "clone:creature" => simultaneous(c, Creature),
        "clone:enchantment" => simultaneous(c, Enchantment),
        "depart" => depart(c),
        "names" => names(c),
        "nested" => nested(c),
        s => replace(c, s),
    }
}
