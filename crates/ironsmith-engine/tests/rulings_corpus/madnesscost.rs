//! Compare activated costs, resolving effects, and cleanup discards.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol,
    PlayerFilter, StackEntry, Step, Subtype, Target, TotalCost, TriggerQueue,
    UnifiedObjectSnapshot,
    costs::Cost,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    ids::StableId,
    triggers::Trigger,
};
fn card(name: &str) -> CardDefinition {
    subject(&json!({"route":name.to_lowercase().replace(' ',"-"),"faces":[name]})).remove(0)
}
fn body() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Vampire witness")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![Subtype::Vampire])
        .power_toughness(PowerToughness::fixed(3, 5))
        .mana_cost(ManaCost::from_symbols(vec![
            ManaSymbol::Generic(2),
            ManaSymbol::Red,
        ]))
        .build()
}
fn zone(g: &GameState, key: StableId) -> Zone {
    g.object(find(g, key)).unwrap().zone
}
fn find(g: &GameState, key: StableId) -> ObjectId {
    g.find_object_by_stable_id(key).unwrap()
}
fn add(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> StableId {
    let id = g.create_object_from_definition(d, p, z);
    g.object(id).unwrap().stable_id
}
struct Pick {
    yes: bool,
    last: bool,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.yes && c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        if c.is_x_value { 1 } else { c.min }
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        // A replacement selection and the subsequent choice of destination
        // are independent decisions. Always accept the library destination.
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && matches!(o.description.as_str(), "Library" | "Top of library"))
        {
            return vec![o.index];
        }
        if self.last && c.max == 1 && c.options.len() > 1 {
            return vec![c.options.iter().rev().find(|o| o.legal).unwrap().index];
        }
        First.decide_options(g, c)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        First.decide_objects(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        let mut chosen = First.decide_targets(g, c);
        // Every selected target must be assigned at least one point.
        if c.requirements.len() == 1 && c.requirements[0].min_targets <= 1 {
            chosen.truncate(1);
        }
        chosen
    }
    fn decide_distribute(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::DistributeContext,
    ) -> Vec<(Target, u32)> {
        if c.total == 0 {
            return vec![];
        }
        assert_eq!(c.targets.len(), 1);
        vec![(c.targets[0].target, c.total)]
    }
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Pick { yes, last: false })
        .unwrap()
        .expect_complete();
}
fn drain(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn observe(g: &mut GameState) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Discard observer")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(Trigger::you_discard_card(), vec![Effect::gain_life(1)])
        .build();
    g.create_object_from_definition(&d, A, Zone::Battlefield)
}
fn count(g: &GameState, x: ObjectId) -> usize {
    g.stack
        .iter()
        .filter(|e| e.is_ability && e.object_id == x)
        .count()
}
fn effect(g: &mut GameState, p: PlayerId, es: Vec<Effect>, last: bool) {
    let src = g.create_object_from_definition(&body(), p, Zone::Battlefield);
    g.push_to_stack(StackEntry::ability(src, p, es));
    resolve_stack_entry_with(g, &mut Pick { yes: true, last })
        .unwrap()
        .expect_complete();
    assert!(
        g.stack.is_empty(),
        "triggers wait until the instruction finishes"
    );
    drain(g);
}
fn discard(g: &mut GameState, p: PlayerId, last: bool) {
    effect(
        g,
        p,
        vec![Effect::discard_player(1, PlayerFilter::Specific(A), false)],
        last,
    );
}
fn activate(g: &mut GameState, id: ObjectId) {
    g.remove_summoning_sickness(id);
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
        .expect("discard activation");
    act(g, A, a, &mut First).unwrap();
    drain(g);
}
fn cost(g: &mut GameState) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Outlet")
        .card_types(vec![CardType::Enchantment])
        .with_activated(
            TotalCost::from_cost(Cost::discard(1, None)),
            vec![Effect::gain_life(3)],
        )
        .build();
    let id = g.create_object_from_definition(&d, A, Zone::Battlefield);
    activate(g, id);
    assert_eq!(g.stack[0].object_id, id);
    id
}
fn madness(c: &Case, key: &str) {
    let gorger = c.name == "Falkenrath Gorger";
    let mut g = game();
    if key == "self" {
        let s = add(&mut g, &c.def, A, Zone::Hand);
        discard(&mut g, A, false);
        assert_eq!(zone(&g, s), Zone::Graveyard);
        assert!(g.stack.is_empty());
        return;
    }
    let provider = gorger.then(|| g.create_object_from_definition(&c.def, A, Zone::Battlefield));
    if key == "two" {
        let mut prices = vec![];
        for last in [false, true] {
            let mut h = g.clone();
            let s = add(&mut h, &card("Bloodmad Vampire"), A, Zone::Hand);
            fund(&mut h, "2r");
            discard(&mut h, A, last);
            assert_eq!(h.stack.len(), 1);
            resolve(&mut h, true);
            assert_eq!(zone(&h, s), Zone::Stack);
            prices.push(h.player(A).unwrap().mana_pool.total());
        }
        prices.sort();
        assert_eq!(prices, [0, 1]);
        return;
    }
    let d = if gorger { body() } else { c.def.clone() };
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    let price = match c.name.as_str() {
        "Emrakul, the World Anew" => "6",
        "Shadowgrange Archfiend" => "2b",
        "Avacyn's Judgment" => "1r",
        "Violent Eruption" => "1rr",
        "Falkenrath Gorger" => "2r",
        _ => "bbb",
    };
    let s = add(&mut g, &d, A, Zone::Hand);
    if key == "causes" {
        assert!(
            ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .iter()
                .all(|a| matches!(a, LegalAction::PassPriority))
        );
        let mut h = g.clone();
        for _ in 0..7 {
            add(&mut h, &body(), A, Zone::Hand);
        }
        h.turn.phase = Phase::Ending;
        h.turn.step = Some(Step::Cleanup);
        let id = find(&h, s);
        ironsmith::turn::apply_cleanup_discard(&mut h, &[id], &mut First).unwrap();
        drain(&mut h);
        assert_eq!(zone(&h, s), Zone::Exile);
        assert_eq!(count(&h, find(&h, s)), 1);
        let mut h = g.clone();
        cost(&mut h);
        assert_eq!(zone(&h, s), Zone::Exile);
        assert_eq!(count(&h, find(&h, s)), 1);
    }
    if key == "mill" {
        let x = add(&mut g, &d, A, Zone::Library);
        effect(&mut g, A, vec![Effect::mill(1)], false);
        assert_eq!(zone(&g, x), Zone::Graveyard);
        assert!(g.stack.is_empty());
    }
    if key == "timing" {
        g.turn.active_player = B;
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::BeginCombat);
    }
    if key == "tax" {
        g.create_object_from_definition(&card("Sphere of Resistance"), B, Zone::Battlefield);
        fund(&mut g, "1");
    }
    fund(&mut g, price);
    let w = (key == "observer").then(|| observe(&mut g));
    let paying = matches!(key, "cost" | "observer");
    if paying {
        cost(&mut g);
        assert_eq!(g.player(A).unwrap().life, 20);
        assert_eq!(g.stack.len(), 2 + usize::from(w.is_some()));
    } else {
        effect(
            &mut g,
            A,
            vec![Effect::discard(1), Effect::gain_life(2)],
            false,
        );
        assert_eq!(g.player(A).unwrap().life, 22);
        assert_eq!(g.stack.len(), 1);
    }
    let x = find(&g, s);
    assert!(g.exile.contains(&x) && g.is_madness_exiled(x));
    assert_eq!(count(&g, x), 1);
    if let Some(observer) = w {
        assert_eq!(count(&g, observer), 1);
        while !g.stack.is_empty() {
            resolve(&mut g, false);
        }
        assert_eq!(g.player(A).unwrap().life, 24);
        return;
    }
    if key == "leave" {
        g.move_object_by_effect(provider.unwrap(), Zone::Graveyard)
            .unwrap();
    }
    if matches!(key, "decline" | "choice") {
        let mut h = g.clone();
        resolve(&mut h, false);
        assert_eq!(zone(&h, s), Zone::Graveyard);
        assert!(h.stack.is_empty());
        let id = find(&h, s);
        assert!(
            !ironsmith::compute_legal_actions(&h, A)
                .unwrap()
                .iter()
                .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        );
    }
    let mut lower = g.clone();
    resolve(&mut g, true);
    let spell = find(&g, s);
    assert_eq!(zone(&g, s), Zone::Stack);
    assert_eq!(g.stack.last().unwrap().object_id, spell);
    assert!(!g.stack.last().unwrap().is_ability);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    if c.name == "Shadowgrange Archfiend" {
        assert_eq!(g.player(A).unwrap().life, if paying { 12 } else { 14 });
    }
    if key == "tax" {
        let mv = UnifiedObjectSnapshot::from_object_id(&g, spell)
            .unwrap()
            .mana_value();
        assert_eq!(mv, d.card.mana_value());
        lower.create_object_from_definition(&card("Helm of Awakening"), A, Zone::Battlefield);
        resolve(&mut lower, true);
        assert_eq!(zone(&lower, s), Zone::Stack);
        assert_eq!(lower.player(A).unwrap().mana_pool.total(), 1);
        assert_eq!(
            UnifiedObjectSnapshot::from_object_id(&lower, find(&lower, s))
                .unwrap()
                .mana_value(),
            mv
        );
    }
    if key == "stack" {
        for copying in [false, true] {
            let mut h = g.clone();
            let src = h.new_object_id();
            let t = ChooseSpec::SpecificObject(spell);
            let e = if copying {
                Effect::copy_spell(t)
            } else {
                Effect::counter(t)
            };
            h.push_to_stack(StackEntry::ability(src, A, vec![e]));
            resolve(&mut h, false);
            if copying {
                assert_eq!(h.stack.len(), 2);
                assert_ne!(h.stack[1].object_id, spell);
                assert_eq!(h.stack[0].targets, h.stack[1].targets);
            } else {
                assert!(h.stack.is_empty());
                assert_eq!(zone(&h, s), Zone::Graveyard);
            }
        }
    }
    resolve(&mut g, false);
    assert_eq!(
        zone(&g, s),
        if d.card.is_creature() {
            Zone::Battlefield
        } else {
            Zone::Graveyard
        }
    );
    if paying {
        assert_eq!(g.stack.len(), 1);
        let before = g.player(A).unwrap().life;
        resolve(&mut g, false);
        assert_eq!(g.player(A).unwrap().life, before + 3);
    }
}
fn replacement(c: &Case, k: &str) {
    let mut g = game();
    match k {
        "duel" | "redirect" => {
            let w = observe(&mut g);
            let s = add(&mut g, &c.def, A, Zone::Hand);
            let mut own = g.clone();
            discard(&mut own, A, false);
            assert_eq!(zone(&own, s), Zone::Graveyard);
            assert_eq!(count(&own, w), 1);
            if k == "duel" {
                let mut baseline = g.clone();
                discard(&mut baseline, B, false);
                assert_eq!(zone(&baseline, s), Zone::Battlefield);
                g.create_object_from_definition(&card("Leyline of the Void"), B, Zone::Battlefield);
            }
            let mut zones = vec![];
            for last in [false, true] {
                let mut trial = g.clone();
                discard(&mut trial, B, last);
                assert_eq!(count(&trial, w), 1);
                zones.push(zone(&trial, s));
            }
            assert!(zones.contains(&Zone::Battlefield));
            assert_eq!(
                zones.contains(&Zone::Exile),
                k == "duel",
                "discard paths {zones:?}"
            );
        }
        "jailer" | "lost" | "exiled" => {
            for control in [true, false] {
                let mut h = g.clone();
                if !control && k != "lost" {
                    h.create_object_from_definition(
                        &card(if k == "jailer" {
                            "Yixlid Jailer"
                        } else {
                            "Leyline of the Void"
                        }),
                        B,
                        Zone::Battlefield,
                    );
                }
                let s = add(&mut h, &c.def, A, Zone::Hand);
                discard(&mut h, B, false);
                assert_eq!(
                    zone(&h, s),
                    if !control && k == "exiled" {
                        Zone::Exile
                    } else {
                        Zone::Graveyard
                    }
                );
                if !control && k == "jailer" {
                    assert!(h.stack.is_empty());
                    continue;
                }
                let id = find(&h, s);
                // Self-discard triggers use the hand snapshot as source.
                // The new object in graveyard/exile is the one to return.
                assert_eq!(h.stack.len(), 1);
                assert!(h.stack[0].is_ability);
                if !control && k == "lost" {
                    h.move_object_by_effect(id, Zone::Exile).unwrap();
                }
                resolve(&mut h, true);
                assert_eq!(
                    zone(&h, s),
                    if !control && k == "lost" {
                        Zone::Exile
                    } else {
                        Zone::Hand
                    }
                );
            }
        }
        "hostile" => {
            let s = add(&mut g, &c.def, A, Zone::Hand);
            let mut h = g.clone();
            cost(&mut h);
            assert_eq!(h.stack.len(), 1);
            for who in [A, B] {
                let mut h = g.clone();
                discard(&mut h, who, false);
                assert_eq!(zone(&h, s), Zone::Graveyard);
                assert_eq!(h.stack.len(), usize::from(who == B));
                if who == B {
                    assert!(h.stack[0].is_ability);
                    if c.id == 50695 {
                        resolve(&mut h, true);
                        assert_eq!(h.player(B).unwrap().life, 15);
                    }
                }
            }
        }
        "top" | "academy" => {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            let w = observe(&mut g);
            let library = add(&mut g, &body(), A, Zone::Library);
            effect(&mut g, A, vec![Effect::mill(1)], false);
            assert_eq!(zone(&g, library), Zone::Graveyard);
            assert!(g.stack.is_empty());
            let s = add(
                &mut g,
                &if k == "academy" {
                    card("Bloodmad Vampire")
                } else {
                    body()
                },
                A,
                Zone::Hand,
            );
            if k == "top" {
                let mut h = g.clone();
                cost(&mut h);
                assert_eq!(zone(&h, s), Zone::Graveyard);
                let mut h = g.clone();
                discard(&mut h, A, false);
                assert_eq!(
                    zone(&h, s),
                    if c.name == "Library of Leng" {
                        Zone::Library
                    } else {
                        Zone::Graveyard
                    }
                );
            }
            let mut zones = vec![];
            for last in [false, true] {
                let mut h = g.clone();
                discard(&mut h, B, last);
                assert_eq!(count(&h, w), 1);
                let id = find(&h, s);
                if zone(&h, s) == Zone::Library {
                    assert_eq!(h.player(A).unwrap().library.last(), Some(&id));
                    assert_eq!(count(&h, id), 0);
                } else if k == "academy" {
                    assert_eq!(count(&h, id), 1);
                }
                zones.push(zone(&h, s));
            }
            assert!(zones.contains(&Zone::Library));
            if k == "academy" {
                assert!(zones.contains(&Zone::Exile));
            }
        }
        "bypass" => {
            let owner = if matches!(
                c.name.as_str(),
                "Anafenza, the Foremost" | "Leyline of the Void"
            ) {
                B
            } else {
                A
            };
            g.create_object_from_definition(c.faces.last().unwrap(), owner, Zone::Battlefield);
            let d = if c.name == "Dryad Militant" {
                card("Fiery Temper")
            } else {
                card("Bloodmad Vampire")
            };
            let w = observe(&mut g);
            let filtered = CardDefinitionBuilder::new(CardId::new(), "Typed observer")
                .card_types(vec![CardType::Enchantment])
                .with_trigger(
                    Trigger::player_discards_card(
                        PlayerFilter::You,
                        Some(if d.card.is_creature() {
                            // Discard events carry a hand snapshot. creature()
                            // also imposes a battlefield-zone constraint.
                            ironsmith::ObjectFilter::default().with_type(CardType::Creature)
                        } else {
                            ironsmith::ObjectFilter::default().with_type(CardType::Instant)
                        }),
                    ),
                    vec![Effect::gain_life(1)],
                )
                .build();
            let check = g.create_object_from_definition(&filtered, A, Zone::Battlefield);
            let ordinary = add(
                &mut g,
                &if d.card.is_creature() {
                    body()
                } else {
                    card("Shock")
                },
                A,
                Zone::Hand,
            );
            discard(&mut g, A, false);
            assert_eq!(zone(&g, ordinary), Zone::Exile);
            assert_eq!(count(&g, w), 1);
            assert_eq!(count(&g, check), 1);
            while !g.stack.is_empty() {
                resolve(&mut g, false);
            }
            let s = add(&mut g, &d, A, Zone::Hand);
            let mut madness = false;
            for last in [false, true] {
                let mut trial = g.clone();
                discard(&mut trial, A, last);
                assert_eq!(zone(&trial, s), Zone::Exile);
                assert_eq!(count(&trial, w), 1);
                assert_eq!(count(&trial, check), 1);
                madness |= count(&trial, find(&trial, s)) == 1;
            }
            assert!(madness, "madness replacement must be selectable");
        }
        _ => unreachable!(),
    }
}
fn order(c: &Case, k: &str) {
    let mut g = game();
    if k == "permission" || k == "field" {
        let cow = c.name == "Bartered Cow";
        let id = g.create_object_from_definition(
            &c.def,
            A,
            if cow { Zone::Hand } else { Zone::Battlefield },
        );
        if !cow {
            add(&mut g, &body(), A, Zone::Hand);
        }
        assert!(
            ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .iter()
                .all(|a| matches!(a, LegalAction::PassPriority))
        );
        if c.name == "Ominous Sphinx" {
            g.create_object_from_definition(&body(), B, Zone::Battlefield);
        }
        discard(&mut g, A, false);
        if cow {
            assert_eq!(g.stack.len(), 1);
        } else {
            assert_eq!(count(&g, id), 1);
        }
        if k == "field" {
            resolve(&mut g, true);
            assert!(!g.battlefield.contains(&id));
        }
        return;
    }
    let source = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    for _ in 0..5 {
        add(&mut g, &body(), A, Zone::Library);
    }
    if k == "order" {
        add(&mut g, &body(), A, Zone::Hand);
        for pay in [false, true] {
            let mut h = g.clone();
            if pay {
                cost(&mut h);
            } else {
                effect(
                    &mut h,
                    A,
                    vec![Effect::discard(1), Effect::gain_life(3)],
                    false,
                );
            }
            assert_eq!(h.stack.len(), 1 + usize::from(pay));
            assert_eq!(h.stack.last().unwrap().object_id, source);
            assert_eq!(h.player(A).unwrap().life, if pay { 20 } else { 23 });
            resolve(&mut h, true);
            match c.name.as_str() {
                "Rielle, the Everwise" => assert_eq!(h.player(A).unwrap().hand.len(), 1),
                "Brallin, Skyshark Rider" => assert_eq!(h.player(B).unwrap().life, 19),
                _ => assert_eq!(h.counter_count(source, CounterType::PlusOnePlusOne), 1),
            }
            if pay {
                resolve(&mut h, true);
                assert_eq!(h.player(A).unwrap().life, 23);
            }
        }
        return;
    }
    if k == "empty" {
        fund(&mut g, if c.name == "Bomat Courier" { "r" } else { "1r" });
        activate(&mut g, source);
        assert_eq!(g.stack.len(), 1);
        assert!(!g.battlefield.contains(&source));
        resolve(&mut g, true);
        assert!(g.player(A).unwrap().hand.is_empty());
        return;
    }
    if k == "upkeep" {
        for hand in [false, true] {
            let mut h = g.clone();
            if hand {
                add(&mut h, &body(), A, Zone::Hand);
            }
            h.turn.phase = Phase::Beginning;
            h.turn.step = Some(Step::Upkeep);
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(&mut h, &mut q);
            assert_eq!(
                q.entries.iter().filter(|t| t.source == source).count(),
                usize::from(!hand)
            );
        }
        return;
    }
    let trigger = c
        .def
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Triggered(t) if k != "wheel" => Some(t.effects.clone()),
            AbilityKind::Activated(t) if k == "wheel" => Some(t.effects.clone()),
            _ => None,
        })
        .nth(usize::from(k == "wheel"))
        .unwrap();
    if k == "optional" {
        struct Track(bool);
        impl DecisionMaker for Track {
            fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
                assert!(g.player(A).unwrap().hand.is_empty());
                self.0 = c.can_accept;
                c.can_accept
            }
        }
        g.push_to_stack(StackEntry::ability(source, A, trigger));
        let mut dm = Track(false);
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert!(dm.0, "empty hand may still be discarded");
        if c.name == "Byway Barterer" {
            assert_eq!(g.player(A).unwrap().hand.len(), 2);
        }
        return;
    }
    let s = add(&mut g, &card("Bloodmad Vampire"), A, Zone::Hand);
    g.push_to_stack(StackEntry::ability(source, A, trigger));
    resolve(&mut g, true);
    assert!(g.stack.is_empty());
    assert_eq!(zone(&g, s), Zone::Exile);
    assert_eq!(
        g.player(A).unwrap().hand.len(),
        if k == "wheel" { 2 } else { 3 }
    );
    drain(&mut g);
    assert_eq!(count(&g, find(&g, s)), 1);
}
fn multi(c: &Case, k: &str) {
    let mut g = game();
    let vampire = card("Bloodmad Vampire");
    if k == "both" {
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let sa = add(&mut g, &vampire, A, Zone::Library);
        let sb = add(&mut g, &vampire, B, Zone::Library);
        fund(&mut g, "2");
        activate(&mut g, src);
        resolve(&mut g, true);
        assert!(g.stack.is_empty());
        drain(&mut g);
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack[0].object_id, find(&g, sa));
        assert_eq!(g.stack[1].object_id, find(&g, sb));
        resolve(&mut g, false);
        assert_eq!(zone(&g, sb), Zone::Graveyard);
        assert_eq!(zone(&g, sa), Zone::Exile);
    } else if k == "pair" {
        let sa = add(&mut g, &vampire, A, Zone::Hand);
        let sb = add(&mut g, &card("Twins of Maurer Estate"), A, Zone::Hand);
        let id = g.create_object_from_definition(&c.def, B, Zone::Stack);
        g.push_to_stack(StackEntry::new(id, B).with_targets(vec![Target::Player(A)]));
        resolve(&mut g, true);
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert_eq!(q.entries.len(), 2);
        assert!(q.entries.iter().all(|e| e.controller == A));
        let mut seen = vec![];
        for reverse in [false, true] {
            let mut h = g.clone();
            if reverse {
                q.entries.reverse();
            }
            let mut r = TriggerQueue::new();
            r.entries.extend(q.entries.iter().cloned());
            put_triggers_on_stack_with_dm(&mut h, &mut r, &mut First).unwrap();
            let top = h.stack[1].object_id;
            assert!([find(&h, sa), find(&h, sb)].contains(&top));
            seen.push(top);
            resolve(&mut h, false);
            assert_ne!(zone(&h, sa), zone(&h, sb));
        }
        assert_ne!(seen[0], seen[1]);
    } else {
        let src = g.create_object_from_definition(&c.def, B, Zone::Battlefield);
        let s = add(&mut g, &vampire, A, Zone::Hand);
        for active in [A, B] {
            let mut h = g.clone();
            h.turn.active_player = active;
            discard(&mut h, B, false);
            assert_eq!(h.stack.len(), 2);
            assert_eq!(h.stack[0].controller, active);
            assert_eq!(
                h.stack[1].object_id,
                if active == B { find(&h, s) } else { src }
            );
            resolve(&mut h, false);
            assert_eq!(
                h.counter_count(src, CounterType::PlusOnePlusOne),
                u32::from(active == A)
            );
            assert_eq!(
                zone(&h, s),
                if active == A {
                    Zone::Exile
                } else {
                    Zone::Graveyard
                }
            );
        }
    }
}
fn interactions(c: &Case, k: &str) {
    let mut g = game();
    let vampire = card("Bloodmad Vampire");
    if k == "transform" {
        for f in &c.faces {
            g.register_linked_face_definition(f);
        }
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let key = g.object(src).unwrap().stable_id;
        for n in [4, 5] {
            let mut h = g.clone();
            for _ in 0..n {
                add(&mut h, &body(), A, Zone::Graveyard);
            }
            let s = add(&mut h, &vampire, A, Zone::Library);
            activate(&mut h, src);
            resolve(&mut h, true);
            assert_eq!(zone(&h, s), Zone::Exile);
            assert_eq!(
                h.current_name(find(&h, key)).unwrap(),
                c.faces[usize::from(n == 5)].card.name
            );
        }
        return;
    }
    if k == "cycle" {
        let host = creature(&mut g, "Target", 5, 7);
        add(&mut g, &body(), A, Zone::Library);
        let s = add(&mut g, &c.def, A, Zone::Hand);
        fund(&mut g, "5b");
        let id = find(&g, s);
        activate(&mut g, id);
        assert_eq!(g.stack.len(), 2);
        assert_eq!(zone(&g, s), Zone::Exile);
        resolve(&mut g, true);
        assert_eq!(zone(&g, s), Zone::Stack);
        assert!(g.player(A).unwrap().hand.is_empty());
        resolve(&mut g, true);
        assert_eq!(g.calculated_power(host), Some(2));
        resolve(&mut g, true);
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
        return;
    }
    if k == "pump" || k == "untap" {
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let s = add(&mut g, &vampire, A, Zone::Hand);
        add(&mut g, &body(), A, Zone::Library);
        fund(&mut g, "1r");
        activate(&mut g, src);
        if k == "pump" {
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, true);
            resolve(&mut g, false);
            let id = find(&g, s);
            assert!(g.battlefield.contains(&id));
            let p = g.calculated_power(id).unwrap();
            resolve(&mut g, false);
            assert_eq!(g.calculated_power(id), Some(p + 1));
        } else {
            assert_eq!(g.stack.len(), 3);
            assert!(g.is_tapped(src));
            for untap in [false, true] {
                let mut h = g.clone();
                // Both triggers are ours and may be ordered either way.
                if (h.stack[2].object_id == src) != untap {
                    h.stack.swap(1, 2);
                }
                if untap {
                    resolve(&mut h, true);
                }
                resolve(&mut h, true);
                assert_eq!(zone(&h, s), Zone::Stack);
                assert_eq!(h.is_tapped(src), !untap);
                resolve(&mut h, false);
                assert_eq!(zone(&h, s), Zone::Battlefield);
                if !untap {
                    resolve(&mut h, true);
                }
                assert!(!h.is_tapped(src));
                assert!(h.player(A).unwrap().hand.is_empty());
                resolve(&mut h, false);
                assert_eq!(h.player(A).unwrap().hand.len(), 1);
            }
        }
        return;
    }
    if k == "shadow" || k == "stifle" {
        let s = add(&mut g, &card("Fiery Temper"), A, Zone::Hand);
        fund(&mut g, "r");
        discard(&mut g, A, false);
        assert_eq!(g.stack.len(), 1);
        if k == "stifle" {
            let t = g.stack[0].target_id();
            let id = g.create_object_from_definition(&c.def, B, Zone::Stack);
            g.push_to_stack(StackEntry::new(id, B).with_targets(vec![Target::Object(t)]));
            resolve(&mut g, true);
            assert!(g.stack.is_empty());
            assert_eq!(zone(&g, s), Zone::Exile);
        } else {
            for cast in [true, false] {
                let mut h = g.clone();
                resolve(&mut h, cast);
                if cast {
                    assert_eq!(zone(&h, s), Zone::Stack);
                    resolve(&mut h, false);
                }
                assert_eq!(zone(&h, s), Zone::Graveyard);
                let ordinary = add(&mut h, &body(), A, Zone::Hand);
                discard(&mut h, A, false);
                assert_eq!(zone(&h, ordinary), Zone::Graveyard);
                let id = h.create_object_from_definition(&c.def, A, Zone::Stack);
                h.push_to_stack(StackEntry::new(id, A));
                resolve(&mut h, false);
                assert_eq!(zone(&h, ordinary), Zone::Hand, "ordinary discard control");
                assert_eq!(zone(&h, s), if cast { Zone::Graveyard } else { Zone::Hand });
            }
        }
        return;
    }
    if k == "necro" {
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let s = add(&mut g, &vampire, A, Zone::Hand);
        fund(&mut g, "1r");
        discard(&mut g, A, false);
        assert_eq!(g.stack.len(), 2);
        for first in [true, false] {
            for cast in [true, false] {
                let mut h = g.clone();
                if (h.stack[1].object_id == src) != first {
                    h.stack.swap(0, 1);
                }
                if first {
                    resolve(&mut h, true);
                }
                resolve(&mut h, cast);
                if cast {
                    assert_eq!(zone(&h, s), Zone::Stack);
                    resolve(&mut h, false);
                }
                if !first {
                    resolve(&mut h, true);
                }
                assert_eq!(
                    zone(&h, s),
                    if cast {
                        Zone::Battlefield
                    } else if first {
                        Zone::Graveyard
                    } else {
                        Zone::Exile
                    }
                );
            }
        }
        return;
    }
    let d = match k {
        "value" | "cheaper" => card("Twins of Maurer Estate"),
        "reduced" => c.def.clone(),
        _ => vampire,
    };
    let src = if k == "reduced" {
        g.create_object_from_definition(&card("Helm of Awakening"), A, Zone::Battlefield);
        g.create_object_from_definition(&body(), A, Zone::Graveyard)
    } else {
        g.create_object_from_definition(
            c.faces.last().unwrap(),
            A,
            if k == "yard" {
                Zone::Graveyard
            } else {
                Zone::Battlefield
            },
        )
    };
    let s = add(&mut g, &d, A, Zone::Hand);
    fund(
        &mut g,
        match k {
            "value" => "2b",
            "cheaper" => "1b",
            "reduced" => "b",
            _ => "1r",
        },
    );
    discard(&mut g, A, false);
    assert_eq!(zone(&g, s), Zone::Exile);
    resolve(&mut g, true);
    assert_eq!(zone(&g, s), Zone::Stack);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    let id = find(&g, s);
    if k == "value" {
        assert_eq!(
            UnifiedObjectSnapshot::from_object_id(&g, id)
                .unwrap()
                .mana_value(),
            5
        );
        drain(&mut g);
        assert_eq!(count(&g, src), 0);
    }
    resolve(&mut g, false);
    assert_eq!(zone(&g, s), Zone::Battlefield);
    drain(&mut g);
    if k == "reduced" {
        assert_eq!(count(&g, find(&g, s)), 1);
        resolve(&mut g, true);
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
    }
    if k == "yard" {
        assert_eq!(count(&g, src), 0);
    }
}
pub(super) fn run(c: &Case) {
    let k = c.scenario.as_str();
    if let Some(mode) = k.strip_prefix("mad:") {
        return madness(c, mode);
    }
    match k {
        "duel" | "redirect" | "jailer" | "lost" | "exiled" | "hostile" | "top" | "academy"
        | "bypass" => replacement(c, k),
        "permission" | "field" | "order" | "empty" | "upkeep" | "optional" | "wheel"
        | "ravager" => order(c, k),
        "both" | "pair" | "apnap" => multi(c, k),
        "value" | "cheaper" | "reduced" | "yard" | "cycle" | "pump" | "untap" | "stifle"
        | "shadow" | "transform" | "necro" => interactions(c, k),
        _ => unreachable!(),
    }
}
