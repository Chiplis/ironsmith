//! Clash participants, library ordering and the distinction between milling and surveilling.
use super::*;
use ironsmith::{
    AbilityKind, ChooseSpec, DecisionMaker, Effect, ManaCost, ManaSymbol, StackEntry, Target,
    TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, OrderContext, PartitionContext, SelectObjectsContext},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const C: PlayerId = PlayerId(2);
#[derive(Default)]
struct Choices {
    bottom: bool,
    accept: bool,
    reverse: bool,
    offered: Vec<(PlayerId, ObjectId)>,
    choices: Vec<(PlayerId, Vec<ObjectId>)>,
    at_yes: Vec<usize>,
}
impl DecisionMaker for Choices {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.at_yes.push(self.offered.len());
        self.accept && c.can_accept
    }
    fn decide_options(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        if let Some(top) = c.options.iter().find(|o| o.description == "Top of library") {
            self.at_yes.push(self.offered.len());
            let hand = c.options.iter().find(|o| o.legal && o.description == "Hand").unwrap();
            return vec![if self.accept { top.index } else { hand.index }];
        }
        First.decide_options(g, c)
    }
    fn decide_partition(&mut self, g: &GameState, c: &PartitionContext) -> Vec<ObjectId> {
        let ids: Vec<_> = c.cards.iter().map(|x| x.0).collect();
        if ids.len() == 1 {
            assert_eq!(g.player(c.player).unwrap().library.last(), ids.first());
            self.offered.push((c.player, ids[0]));
        }
        if self.bottom { ids } else { vec![] }
    }
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        let mut ids: Vec<_> = c.items.iter().map(|x| x.0).collect();
        if self.reverse {
            ids.reverse()
        }
        ids
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let ids: Vec<_> = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect();
        self.choices.push((c.player, ids.clone()));
        ids.into_iter()
            .take(if self.accept {
                c.max.unwrap_or(1)
            } else {
                c.min
            })
            .collect()
    }
}
fn yes() -> Choices {
    Choices {
        accept: true,
        ..Default::default()
    }
}
fn seed(g: &mut GameState, p: PlayerId, z: Zone, t: CardType, m: u32) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), format!("Marker {m}"))
        .card_types(vec![t])
        .power_toughness(PowerToughness::fixed(2, 5))
        .mana_cost(ManaCost::from_generic(m as _))
        .build();
    g.create_object_from_definition(&d, p, z)
}
fn top(g: &mut GameState, p: PlayerId, m: u32) -> ObjectId {
    seed(g, p, Zone::Library, CardType::Instant, m)
}
// Ordinary reveals are events. The public reveal ledger serves face-down objects.
fn revealed(g: &GameState) -> Vec<ObjectId> {
    g.turn_store
        .turn_history
        .event_records
        .iter()
        .filter_map(|r| r.event.downcast::<ironsmith::events::CardRevealedEvent>())
        .map(|e| e.card)
        .collect()
}
fn resolve(g: &mut GameState, dm: &mut impl DecisionMaker) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn action(g: &mut GameState, p: PlayerId, e: Effect, dm: &mut impl DecisionMaker) {
    let s = g.new_object_id();
    g.push_to_stack(StackEntry::ability(s, p, vec![e]));
    resolve(g, dm);
}
fn queue(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn trigger(g: &mut GameState, src: ObjectId) {
    let mut q = queue(g);
    q.entries.retain(|e| e.source == src);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack.len(), 1);
}
fn lookup(route: &str, name: &str) -> CardDefinition {
    super::subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn ability(g: &mut GameState, d: &CardDefinition, src: ObjectId, activated: bool, n: usize) {
    let prog = d
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Triggered(t) if !activated => Some(t.effects.clone()),
            AbilityKind::Activated(t) if activated => Some(t.effects.clone()),
            _ => None,
        })
        .nth(n)
        .unwrap();
    g.push_to_stack(StackEntry::ability(src, A, prog));
}
fn returning(c: &Case) {
    for (mv, counter) in [(5, false), (2, false), (1, false), (5, true)] {
        let mut g = game();
        let a = top(&mut g, A, mv);
        let b = top(&mut g, B, 2);
        let mut expected = vec![a];
        let mut ts = vec![];
        match c.name.as_str() {
            "Research the Deep" => {
                top(&mut g, A, 0);
            }
            "Recross the Paths" => {
                seed(&mut g, A, Zone::Library, CardType::Land, 0);
                let first = top(&mut g, A, 0);
                expected.insert(0, first);
            }
            "Revive the Fallen" => ts.push(Target::Object(seed(
                &mut g,
                B,
                Zone::Graveyard,
                CardType::Creature,
                1,
            ))),
            "Redeem the Lost" => ts.push(Target::Object(creature(&mut g, "Host", 2, 2))),
            _ => ts.push(Target::Player(B)),
        }
        let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let key = g.object(src).unwrap().stable_id;
        let mut e = StackEntry::new(src, A).with_targets(ts);
        if c.name == "Titan's Revenge" {
            e.x_value = Some(2);
        }
        g.push_to_stack(e);
        let mut dm = yes();
        if counter {
            action(
                &mut g,
                B,
                Effect::counter(ChooseSpec::SpecificObject(src)),
                &mut dm,
            );
        } else {
            resolve(&mut g, &mut dm);
        }
        assert!(g.stack.is_empty());
        let after = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(
            g.object(after).unwrap().zone,
            if mv > 2 && !counter {
                Zone::Hand
            } else {
                Zone::Graveyard
            }
        );
        if counter {
            assert!(dm.offered.is_empty());
            assert_eq!(revealed(&g).len(), 0);
        } else {
            assert_eq!(dm.offered, [(A, a), (B, b)]);
            for id in [a, b] {
                assert!(revealed(&g).contains(&id));
            }
            assert_eq!(
                g.player(A)
                    .unwrap()
                    .library
                    .iter()
                    .copied()
                    .collect::<Vec<_>>(),
                expected
            );
        }
    }
}
fn paths(c: &Case) {
    let mut tops = vec![];
    for reverse in [false, true] {
        let mut g = game();
        let ids = [top(&mut g, A, 1), top(&mut g, A, 3), top(&mut g, A, 5)];
        let b = top(&mut g, B, 2);
        let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(spell, A));
        let mut dm = Choices {
            reverse,
            ..Default::default()
        };
        resolve(&mut g, &mut dm);
        for id in ids {
            assert!(revealed(&g).contains(&id));
        }
        let lib = &g.player(A).unwrap().library;
        assert_eq!(lib.len(), 3);
        assert!(ids.iter().all(|id| lib.contains(id)));
        let top = *lib.last().unwrap();
        assert_eq!(dm.offered, [(A, top), (B, b)]);
        tops.push(ids.iter().position(|&id| id == top).unwrap());
    }
    assert_ne!(tops[0], tops[1]);
}
fn repeat(c: &Case) {
    let mut g = game();
    let mut ids = vec![];
    for m in [1, 2, 5, 2, 6, 2, 2] {
        ids.push(top(&mut g, A, m));
    }
    let b = top(&mut g, B, 3);
    let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(spell, A));
    let mut dm = Choices::default();
    resolve(&mut g, &mut dm);
    assert_eq!(
        dm.offered,
        [
            (A, ids[4]),
            (B, b),
            (A, ids[2]),
            (B, b),
            (A, ids[0]),
            (B, b)
        ]
    );
    assert_eq!(g.player(A).unwrap().life, 14);
    assert_eq!(g.player(A).unwrap().hand.len(), 6);
}
fn opponent(c: &Case) {
    for (mv, pay) in [(4, true), (4, false), (2, false), (1, false)] {
        let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        g.turn.active_player = A;
        let a = top(&mut g, A, mv);
        let b = top(&mut g, B, 2);
        for _ in 0..6 {
            top(&mut g, C, 9);
        }
        let win = mv > 2;
        let mut dm = Choices {
            accept: pay,
            ..Default::default()
        };
        match c.name.as_str() {
            "Captivating Glance" => {
                let host = seed(&mut g, C, Zone::Battlefield, CardType::Creature, 1);
                let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                assert!(g.attach_object_to_target(src, AttachmentTarget::Object(host)));
                ability(&mut g, &c.def, src, false, 0);
                resolve(&mut g, &mut dm);
                assert_eq!(g.current_controller(host), Some(if win { A } else { B }));
            }
            "Spring Cleaning" => {
                let ids = [A, B, C, C]
                    .map(|p| seed(&mut g, p, Zone::Battlefield, CardType::Enchantment, 2));
                let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(src, A).with_targets(vec![Target::Object(ids[3])]));
                resolve(&mut g, &mut dm);
                assert!(g.battlefield.contains(&ids[0]));
                assert!(!g.battlefield.contains(&ids[3]));
                for id in &ids[1..3] {
                    assert_eq!(g.battlefield.contains(id), !win);
                }
            }
            "Pulling Teeth" => {
                for _ in 0..3 {
                    seed(&mut g, C, Zone::Hand, CardType::Instant, 1);
                }
                let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(src, A).with_targets(vec![Target::Player(C)]));
                resolve(&mut g, &mut dm);
                assert_eq!(g.player(C).unwrap().hand.len(), if win { 1 } else { 2 });
            }
            _ => {
                let spell = seed(&mut g, C, Zone::Stack, CardType::Instant, 1);
                g.push_to_stack(StackEntry::new(spell, C));
                if pay {
                    g.player_mut(C)
                        .unwrap()
                        .mana_pool
                        .add(ManaSymbol::Colorless, 1);
                }
                let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(
                    StackEntry::new(src, A)
                        .with_x(1)
                        .with_targets(vec![Target::Object(spell)]),
                );
                resolve(&mut g, &mut dm);
                assert_eq!(g.stack.len(), usize::from(pay));
                assert_eq!(g.player(C).unwrap().library.len(), if win { 2 } else { 6 });
            }
        }
        assert_eq!(dm.offered, [(A, a), (B, b)]);
    }
}
fn whelm(c: &Case) {
    for (mv, accept) in [(4, true), (4, false), (2, true), (1, true)] {
        let mut g = game();
        let a = top(&mut g, A, mv);
        let below = top(&mut g, B, 3);
        let b = top(&mut g, B, 2);
        let victim = seed(&mut g, B, Zone::Battlefield, CardType::Creature, 1);
        let key = g.object(victim).unwrap().stable_id;
        let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
        if c.id == 74947 {
            let reqs = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                &g,
                c.def.spell_effect.as_ref().unwrap(),
                A,
                Some(src),
                None,
            );
            assert_eq!(reqs.len(), 1, "cast-time requirements {reqs:?}");
            assert_eq!((reqs[0].min_targets, reqs[0].max_targets), (1, Some(1)));
            assert!(reqs[0].legal_targets.contains(&Target::Object(victim)));
        }
        g.push_to_stack(StackEntry::new(src, A).with_targets(vec![Target::Object(victim)]));
        let mut dm = Choices {
            bottom: true,
            accept,
            ..Default::default()
        };
        resolve(&mut g, &mut dm);
        assert_eq!(dm.offered, [(A, a), (B, b)]);
        let dest = g.find_object_by_stable_id(key).unwrap();
        let p = g.player(B).unwrap();
        assert_eq!(p.library[0], b);
        assert_eq!(p.library[1], below);
        if mv > 2 {
            assert!(dm.at_yes.contains(&2));
        }
        if mv > 2 && accept {
            assert_eq!(p.library.last(), Some(&dest));
        } else {
            assert!(p.hand.contains(&dest));
        }
    }
}
fn watch(c: &Case) {
    let research = lookup("research-the-deep", "Research the Deep");
    for win in [false, true] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let target = seed(&mut g, B, Zone::Battlefield, CardType::Creature, 1);
        let a = top(&mut g, A, if win { 4 } else { 1 });
        let b = top(&mut g, B, 2);
        top(&mut g, B, 0);
        let spell = g.create_object_from_definition(&research, B, Zone::Stack);
        g.push_to_stack(StackEntry::new(spell, B));
        let mut dm = yes();
        resolve(&mut g, &mut dm);
        assert_eq!(dm.offered, [(A, a), (B, b)]);
        if c.id == 64778 && !win {
            assert!(!queue(&mut g).entries.iter().any(|e| e.source == src));
            continue;
        }
        trigger(&mut g, src);
        g.player_mut(A)
            .unwrap()
            .mana_pool
            .add(ManaSymbol::Colorless, 1);
        resolve(&mut g, &mut dm);
        match c.id {
            64778 => assert_eq!(g.player(A).unwrap().hand.len(), 1),
            20914 => assert!(g.is_tapped(target)),
            _ => {
                let token = *g
                    .battlefield
                    .iter()
                    .find(|&&x| x != src && x != target)
                    .unwrap();
                assert_eq!(g.calculated_power(token), Some(3));
                assert_eq!(
                    g.object_has_ability(token, &ironsmith::StaticAbility::haste()),
                    win
                );
            }
        }
    }
}
fn ring(c: &Case) {
    for remove in [false, true] {
        let mut g = game();
        let a = top(&mut g, A, 5);
        let b = top(&mut g, B, 1);
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let key = g.object(src).unwrap().stable_id;
        let dead = g.move_object_by_effect(src, Zone::Graveyard).unwrap();
        trigger(&mut g, src);
        if remove {
            g.move_object_by_effect(dead, Zone::Exile).unwrap();
        }
        let mut dm = yes();
        resolve(&mut g, &mut dm);
        assert_eq!(dm.offered, [(A, a), (B, b)]);
        assert_eq!(
            g.object(g.find_object_by_stable_id(key).unwrap())
                .unwrap()
                .zone,
            if remove { Zone::Exile } else { Zone::Hand }
        );
    }
}
fn batch(c: &Case) {
    for hits in [false, true] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let ty = match c.id {
            66987 if hits => CardType::Land,
            66987 | 28962 if !hits => CardType::Instant,
            _ if hits => CardType::Creature,
            _ => CardType::Land,
        };
        if matches!(c.id, 56869 | 67660) {
            for p in [A, B] {
                seed(&mut g, p, Zone::Library, ty, 1);
            }
            let raul = lookup("raul-trouble-shooter", "Raul, Trouble Shooter");
            let r = g.create_object_from_definition(&raul, A, Zone::Battlefield);
            ability(&mut g, &raul, r, true, 0);
            resolve(&mut g, &mut First);
            for p in [A, B] {
                assert_eq!(g.player(p).unwrap().graveyard.len(), 1);
            }
        } else if c.id == 28962 {
            let id = seed(&mut g, A, Zone::Library, ty, 1);
            let key = g.object(id).unwrap().stable_id;
            action(
                &mut g,
                A,
                Effect::surveil(1),
                &mut Choices {
                    bottom: true,
                    ..yes()
                },
            );
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            if hits {
                trigger(&mut g, src);
                resolve(&mut g, &mut First);
            }
            assert_eq!(
                g.object(g.find_object_by_stable_id(key).unwrap())
                    .unwrap()
                    .zone,
                if hits { Zone::Exile } else { Zone::Graveyard }
            );
            continue;
        } else {
            for _ in 0..3 {
                seed(&mut g, A, Zone::Library, ty, 1);
            }
            action(&mut g, A, Effect::mill(3), &mut First);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 3);
        }
        assert_eq!(
            queue(&mut g)
                .entries
                .iter()
                .filter(|e| e.source == src)
                .count(),
            usize::from(hits)
        );
    }
}
fn distinguish(c: &Case) {
    let replacement = matches!(c.id, 8911 | 67629 | 67630);
    for n in 1..=if c.id == 67630 { 3 } else { 1 } {
        for mill in [false, true] {
            let mut g = game();
            let mut d = c.def.clone();
            if n > 1 {
                d.card.supertypes.clear();
            }
            let src = g.create_object_from_definition(&d, A, Zone::Battlefield);
            for _ in 1..n {
                g.create_object_from_definition(&d, A, Zone::Battlefield);
            }
            let p = if replacement { B } else { A };
            for _ in 0..15 {
                top(&mut g, p, 1);
            }
            let id = seed(
                &mut g,
                p,
                Zone::Library,
                if c.id == 65430 {
                    CardType::Land
                } else {
                    CardType::Creature
                },
                0,
            );
            let key = g.object(id).unwrap().stable_id;
            let e = if mill {
                Effect::mill(1)
            } else {
                Effect::surveil(1)
            };
            action(
                &mut g,
                p,
                e,
                &mut Choices {
                    bottom: true,
                    ..yes()
                },
            );
            let new = g.find_object_by_stable_id(key).unwrap();
            let gy = &g.player(p).unwrap().graveyard;
            assert!(gy.contains(&new));
            if replacement {
                let bonus = if !mill {
                    0
                } else if c.id == 8911 {
                    1
                } else {
                    n * 4
                };
                assert_eq!(gy.len(), 1 + bonus);
            } else if c.id == 52172 {
                assert_eq!(ironsmith::compute_legal_actions(&g,A).unwrap().iter().any(|a|matches!(a,ironsmith::LegalAction::CastSpell{spell_id,..} if *spell_id==new)),mill);
            } else {
                let spec = d
                    .abilities
                    .iter()
                    .find_map(|a| match &a.kind {
                        AbilityKind::Activated(t) => t.choices.first(),
                        _ => None,
                    })
                    .unwrap();
                assert_eq!(
                    ironsmith::compute_legal_targets(&g, spec, A, Some(src))
                        .contains(&Target::Object(new)),
                    mill
                );
            }
        }
    }
}
fn after(c: &Case) {
    let tas = c.name.starts_with("Tasigur");
    let spell = c.name == "Summon Undead";
    let count = if tas { 2 } else { 3 };
    for decline in [false, true] {
        let mut g = game();
        let old = seed(&mut g, A, Zone::Graveyard, CardType::Creature, 1);
        for _ in 1..count {
            seed(&mut g, A, Zone::Library, CardType::Land, 0);
        }
        let fresh = seed(&mut g, A, Zone::Library, CardType::Creature, 2);
        let key = g.object(fresh).unwrap().stable_id;
        let src = g.create_object_from_definition(
            &c.def,
            A,
            if spell {
                Zone::Stack
            } else if tas {
                Zone::Battlefield
            } else {
                Zone::Graveyard
            },
        );
        if spell {
            g.push_to_stack(StackEntry::new(src, A));
        } else {
            let a = c
                .def
                .abilities
                .iter()
                .filter_map(|a| match &a.kind {
                    AbilityKind::Activated(t) => Some(t),
                    _ => None,
                })
                .last()
                .unwrap();
            assert!(a.choices.iter().all(|x| !x.is_target()));
            g.push_to_stack(StackEntry::ability(src, A, a.effects.clone()));
        }
        let mut dm = Choices {
            accept: !decline,
            ..Default::default()
        };
        resolve(&mut g, &mut dm);
        let skipped = spell && decline;
        assert_eq!(
            g.player(A).unwrap().library.len(),
            if skipped { count } else { 0 }
        );
        if !skipped {
            let (who, ids) = dm
                .choices
                .iter()
                .find(|(_, ids)| ids.contains(&old))
                .expect("choice after mill");
            assert_eq!(*who, if tas { B } else { A });
            assert_eq!(ids.len(), 2);
            assert!(ids.iter().any(|&id| id != old));
        }
        let new = g.find_object_by_stable_id(key).unwrap();
        if spell {
            assert_eq!(g.battlefield.len(), 1);
            if skipped {
                assert_eq!(g.object(new).unwrap().zone, Zone::Library);
            }
        } else {
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
    }
}
fn reflexive(c: &Case) {
    let patrol = c.id != 76327;
    let count = if patrol { 3 } else { 4 };
    for n in (0..=count).rev() {
        let mut g = game();
        let victim = seed(&mut g, B, Zone::Battlefield, CardType::Creature, 1);
        for _ in 0..n {
            seed(&mut g, A, Zone::Library, CardType::Creature, 2);
        }
        let src = g.create_object_from_definition(
            &c.def,
            A,
            if patrol { Zone::Stack } else { Zone::Hand },
        );
        let key = g.object(src).unwrap().stable_id;
        if patrol {
            g.push_to_stack(StackEntry::new(src, A));
        } else {
            // Roadwatcher has an intervening "if you cast it".
            super::myriad::fund(&mut g, "1wbg");
            let cast = ironsmith::compute_legal_actions(&g,A).unwrap().into_iter()
                .find(|a|matches!(a, ironsmith::LegalAction::CastSpell {spell_id,..} if *spell_id==src)).unwrap();
            super::myriad::act(&mut g, A, cast, &mut First).unwrap();
        }
        resolve(&mut g, &mut First);
        let perm = g.find_object_by_stable_id(key).unwrap();
        trigger(&mut g, perm);
        assert!(g.stack[0].targets.is_empty());
        resolve(&mut g, &mut First);
        assert_eq!(g.player(A).unwrap().graveyard.len(), n);
        let mut q = queue(&mut g);
        assert_eq!(
            q.entries.len(),
            usize::from(n == count),
            "milled {n} of {count}"
        );
        if n == count {
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].targets.len(), 1);
            if patrol {
                assert_eq!(g.stack[0].targets[0], Target::Object(victim));
                assert_eq!(g.calculated_power(victim), Some(2));
            } else {
                assert!(
                    matches!(g.stack[0].targets[0],Target::Object(id) if g.player(A).unwrap().graveyard.contains(&id))
                );
            }
            let response = seed(&mut g, A, Zone::Hand, CardType::Instant, 0);
            g.turn.priority_player = Some(A);
            assert!(ironsmith::compute_legal_actions(&g,A).unwrap().iter().any(|a|matches!(a,ironsmith::LegalAction::CastSpell{spell_id,..} if *spell_id==response)));
            resolve(&mut g, &mut First);
            if patrol {
                assert_eq!(g.calculated_power(victim), Some(0));
            } else {
                assert_eq!(g.player(A).unwrap().graveyard.len(), 3);
            }
        }
    }
}
fn tale(c: &Case) {
    for short in [false, true] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        // Top first: two pairs of instants, each followed by a draw.
        let mut seq = vec![1, 2, 3, 4, 5, 6, 7];
        if !short {
            seq.extend([8, 9]);
        }
        for i in seq.into_iter().rev() {
            seed(
                &mut g,
                A,
                Zone::Library,
                if i == 8 {
                    CardType::Creature
                } else {
                    CardType::Instant
                },
                i,
            );
        }
        ability(&mut g, &c.def, src, false, 0);
        resolve(&mut g, &mut Choices::default());
        let p = g.player(A).unwrap();
        assert_eq!(p.hand.len(), 2);
        assert_eq!(p.graveyard.len(), if short { 5 } else { 6 });
        assert_eq!(p.library.len(), usize::from(!short));
    }
}
fn augur(c: &Case) {
    for n in 0..=3 {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let mut hidden = vec![];
        for _ in 1..n {
            let id = seed(&mut g, A, Zone::Library, CardType::Creature, 1);
            hidden.push(id);
        }
        let chosen = (n > 0).then(|| {
            let id = top(&mut g, A, 2);
            (id, g.object(id).unwrap().stable_id)
        });
        ability(&mut g, &c.def, src, false, 0);
        resolve(&mut g, &mut yes());
        let mut q = TriggerQueue::new();
        ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut q).unwrap();
        let p = g.player(A).unwrap();
        assert!(p.is_in_game());
        assert_eq!(p.library.len(), hidden.len());
        for id in hidden {
            assert!(p.library.contains(&id));
            assert!(!revealed(&g).contains(&id));
        }
        if let Some((chosen_id, key)) = chosen {
            assert!(p.hand.contains(&g.find_object_by_stable_id(key).unwrap()));
            assert!(revealed(&g).contains(&chosen_id));
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "return" => returning(c),
        "paths" => paths(c),
        "repeat" => repeat(c),
        "opponent" => opponent(c),
        "whelm" => whelm(c),
        "watch" => watch(c),
        "ring" => ring(c),
        "batch" => batch(c),
        "distinguish" => distinguish(c),
        "after" => after(c),
        "reflexive" => reflexive(c),
        "tale" => tale(c),
        "augur" => augur(c),
        "short" => {
            for n in 0..=2 {
                let mut g = game();
                for _ in 0..n {
                    top(&mut g, A, 1);
                }
                let d = if c.id == 73301 { &c.faces[1] } else { &c.def };
                let src = g.create_object_from_definition(d, A, Zone::Battlefield);
                ability(&mut g, d, src, false, 0);
                resolve(&mut g, &mut yes());
                assert_eq!(
                    g.player(A).unwrap().graveyard.len(),
                    if n == 2 { 2 } else { 0 }
                );
                assert_eq!(
                    g.player(A).unwrap().library.len(),
                    if n == 2 { 0 } else { n }
                );
            }
        }
        "fight" => {
            let mut g = game();
            let a = creature(&mut g, "Left", 2, 5);
            let b = creature(&mut g, "Right", 3, 5);
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                &g,
                c.def.spell_effect.as_ref().unwrap(),
                A,
                Some(s),
                None,
            );
            let mut entry =
                StackEntry::new(s, A).with_targets(vec![Target::Object(a), Target::Object(b)]);
            entry.target_assignments =
                ironsmith::game_loop::build_target_assignments(&req, &entry.targets, 0).unwrap();
            g.push_to_stack(entry);
            resolve(&mut g, &mut First);
            assert_eq!((g.damage_on(a), g.damage_on(b)), (3, 2));
        }
        "half" => {
            let mut g = game();
            for _ in 0..11 {
                top(&mut g, B, 1);
            }
            let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(src, A).with_targets(vec![Target::Player(B)]));
            action(
                &mut g,
                A,
                Effect::copy_spell_n(ChooseSpec::SpecificObject(src), 1),
                &mut Choices::default(),
            );
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[1].targets, vec![Target::Player(B)]);
            for remaining in [6, 3] {
                resolve(&mut g, &mut First);
                assert_eq!(g.player(B).unwrap().library.len(), remaining);
            }
        }
        _ => unreachable!(),
    }
}
