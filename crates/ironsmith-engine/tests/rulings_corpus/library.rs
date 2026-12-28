//! Generic keyword rulings exercise the keyword owner with the subject as a
//! library card. Spell-specific rulings resolve the subject's own program.
use super::*;
use ironsmith::{
    ChooseSpec, DecisionMaker, Effect, EffectContext, EffectExecutor, ObjectFilter, PlayerFilter,
    StackEntry, Target, TriggerQueue,
    decisions::context::{BooleanContext, OrderContext, PartitionContext, SelectObjectsContext},
    effects::{ExploreEffect, ScryEffect, SearchLibraryEffect, SurveilEffect},
    events::{CardRevealedEvent, KeywordActionEvent, KeywordActionKind},
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes,
        resolve_stack_entry_with,
    },
    snapshot::ObjectSnapshot,
};

fn filler(g: &mut GameState, ty: CardType) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Library control")
        .card_types(vec![ty])
        .build();
    g.create_object_from_definition(&d, A, Zone::Library)
}

#[derive(Default)]
struct Choices {
    move_count: usize,
    reverse: bool,
    partitions: usize,
    accept: bool,
    search: Option<ObjectId>,
    counter_at_offer: Option<(ObjectId, u32)>,
    offers: usize,
}

impl DecisionMaker for Choices {
    fn decide_boolean(&mut self, g: &GameState, _: &BooleanContext) -> bool {
        self.offers += 1;
        if let Some((id, expected)) = self.counter_at_offer {
            assert_eq!(g.counter_count(id, CounterType::PlusOnePlusOne), expected);
        }
        self.accept
    }
    fn decide_partition(&mut self, _: &GameState, ctx: &PartitionContext) -> Vec<ObjectId> {
        self.partitions += 1;
        ctx.cards
            .iter()
            .take(self.move_count)
            .map(|p| p.0)
            .collect()
    }
    fn decide_order(&mut self, _: &GameState, ctx: &OrderContext) -> Vec<ObjectId> {
        let mut order = ctx.items.iter().map(|p| p.0).collect::<Vec<_>>();
        if self.reverse {
            order.reverse();
        }
        order
    }
    fn decide_objects(&mut self, _: &GameState, ctx: &SelectObjectsContext) -> Vec<ObjectId> {
        let card = self.search.unwrap();
        assert_eq!(ctx.min, 0, "a qualified hidden-zone search may fail");
        assert_eq!(
            ctx.candidates
                .iter()
                .filter(|x| x.legal)
                .map(|x| x.id)
                .collect::<Vec<_>>(),
            vec![card]
        );
        self.offers += 1;
        if self.accept { vec![card] } else { vec![] }
    }
}

fn quality(c: &Case) {
    for accept in [false, true] {
        let mut g = game();
        let other = filler(&mut g, CardType::Land);
        let target = g.create_object_from_definition(&c.def, A, Zone::Library);
        let stable = g.object(target).unwrap().stable_id;
        let mut dm = Choices {
            accept,
            search: Some(target),
            ..Default::default()
        };
        // Exact count, no explicit "may" or "up to". The stated quality
        // itself must make the selection optional.
        let search = SearchLibraryEffect::to_hand(
            ObjectFilter::default().named(&c.def.card.name),
            PlayerFilter::You,
            true,
        );
        search
            .execute(&mut g, &mut EffectContext::new(other, A, &mut dm))
            .unwrap();
        assert_eq!(dm.offers, 1);
        let moved = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(
            g.object(moved).unwrap().zone,
            if accept { Zone::Hand } else { Zone::Library }
        );
        assert!(g.player(A).unwrap().library.contains(&other));
    }
}

fn arrange(c: &Case) {
    let surveil = c.scenario == "surveil";
    for n in [0, 2, 4] {
        let mut g = game();
        let untouched = filler(&mut g, CardType::Land);
        let mut seen = vec![];
        for _ in 0..3 {
            seen.push(filler(&mut g, CardType::Instant));
        }
        let top = g.create_object_from_definition(&c.def, A, Zone::Library);
        seen.push(top);
        let stable = g.object(top).unwrap().stable_id;
        let mut dm = Choices {
            move_count: n,
            reverse: true,
            ..Default::default()
        };
        let mut ctx = EffectContext::new(untouched, A, &mut dm);
        if surveil {
            SurveilEffect::you(4).execute(&mut g, &mut ctx).unwrap();
        } else {
            ScryEffect::you(4).execute(&mut g, &mut ctx).unwrap();
        }
        assert_eq!(dm.partitions, 1);
        // Library storage is bottom-to-top; decisions are top-to-bottom.
        let mut expected = Vec::new();
        if !surveil {
            expected.extend(seen[4 - n..].iter().rev().copied());
        }
        expected.push(untouched);
        expected.extend(seen[..4 - n].iter().rev().copied());
        assert_eq!(g.player(A).unwrap().library.to_vec(), expected);
        assert_eq!(
            g.player(A).unwrap().graveyard.len(),
            if surveil { n } else { 0 }
        );
        let moved = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(
            g.object(moved).unwrap().zone,
            if surveil && n > 0 {
                Zone::Graveyard
            } else {
                Zone::Library
            }
        );
    }
}

fn explore(c: &Case) {
    for (land, accept) in [(true, false), (false, true), (false, false)] {
        let mut g = game();
        let explorer = if c.scenario == "noncreature" {
            let artifact = CardDefinitionBuilder::new(CardId::new(), "Relic")
                .card_types(vec![CardType::Artifact])
                .build();
            g.create_object_from_definition(&artifact, A, Zone::Battlefield)
        } else {
            creature(&mut g, "Explorer", 2, 2)
        };
        let source = creature(&mut g, "Observer", 1, 1);
        let subject = g.create_object_from_definition(&c.def, A, Zone::Library);
        let top = if c.def.card.is_land() == land {
            subject
        } else {
            filler(
                &mut g,
                if land {
                    CardType::Land
                } else {
                    CardType::Sorcery
                },
            )
        };
        let stable = g.object(top).unwrap().stable_id;
        let snapshot = ObjectSnapshot::from_object(g.object(explorer).unwrap(), &g);
        let departed = c.scenario == "departed";
        if departed {
            g.move_object_by_effect(explorer, Zone::Hand).unwrap();
        }
        let times = if c.scenario == "twice" && !accept && !land {
            2
        } else {
            1
        };
        let mut dm = Choices {
            accept,
            ..Default::default()
        };
        for round in 1..=times {
            if !departed && !land {
                dm.counter_at_offer = Some((explorer, round));
            }
            if c.scenario == "atomic" {
                // Resolve once. The first optional choice follows the counter
                // placement, with no priority pass between reveal and counter.
                g.push_to_stack(StackEntry::ability(
                    source,
                    A,
                    vec![Effect::explore(ChooseSpec::SpecificObject(explorer))],
                ));
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert!(g.stack.is_empty());
                assert_eq!(dm.offers, usize::from(!land));
            } else {
                let mut ctx = EffectContext::new(source, A, &mut dm);
                ctx.set_tagged_objects("explorer", vec![snapshot.clone()]);
                let result = ExploreEffect::new(ChooseSpec::Tagged("explorer".into()))
                    .execute(&mut g, &mut ctx)
                    .unwrap();
                assert!(result.events.iter().any(|e| {
                    e.inner()
                        .as_any()
                        .downcast_ref::<CardRevealedEvent>()
                        .is_some_and(|r| r.card == top)
                }));
                assert!(result.events.iter().any(|e| {
                    e.inner()
                        .as_any()
                        .downcast_ref::<KeywordActionEvent>()
                        .is_some_and(|r| {
                            r.action == KeywordActionKind::Explore
                                && r.source == explorer
                                && r.player == A
                        })
                }));
            }
            let now = g.find_object_by_stable_id(stable).unwrap();
            assert_eq!(
                g.object(now).unwrap().zone,
                if land {
                    Zone::Hand
                } else if accept {
                    Zone::Graveyard
                } else {
                    Zone::Library
                }
            );
            if !land && !accept {
                assert_eq!(g.player(A).unwrap().library.last(), Some(&top));
            }
            assert_eq!(g.counter_count(source, CounterType::PlusOnePlusOne), 0);
            if !departed {
                assert_eq!(
                    g.counter_count(explorer, CounterType::PlusOnePlusOne),
                    if land { 0 } else { round }
                );
            } else {
                assert!(
                    g.player(A)
                        .unwrap()
                        .hand
                        .iter()
                        .all(|&id| g.counter_count(id, CounterType::PlusOnePlusOne) == 0)
                );
            }
        }
    }
}

fn radiation(c: &Case) {
    let mut g = game();
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
    assert!(q.is_empty());
    filler(&mut g, CardType::Land);
    filler(&mut g, CardType::Instant);
    g.create_object_from_definition(&c.def, A, Zone::Library);
    let loss = if c.def.card.is_land() { 1 } else { 2 };
    g.add_player_counters_with_source(A, CounterType::Rad, 5, None, None)
        .unwrap();
    ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
    assert_eq!(q.entries.len(), 1);
    assert_eq!(q.entries[0].controller, A);
    assert!(g.object(q.entries[0].source).is_none());
    ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
    ironsmith::resolve_stack_entry(&mut g).unwrap();
    let p = g.player(A).unwrap();
    assert!(p.library.is_empty());
    assert_eq!(p.graveyard.len(), 3);
    assert_eq!(p.life, 20 - loss);
    assert_eq!(p.counter_count(CounterType::Rad), 5 - loss as u32);
}

fn spell(c: &Case) {
    let illegal = c.scenario == "illegal";
    for branch in [false, true] {
        let mut g = game();
        for _ in 0..5 {
            filler(&mut g, CardType::Instant);
        }
        let top = g.player(A).unwrap().library.last().copied().unwrap();
        let stable = g.object(top).unwrap().stable_id;
        let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let mut entry = StackEntry::new(spell, A);
        if illegal {
            let id = creature(&mut g, "Legal target", 3, 8);
            let reqs = extract_target_requirements_from_program_with_modes(
                &g,
                c.def.spell_effect.as_ref().unwrap(),
                A,
                Some(spell),
                None,
            );
            entry.targets = vec![Target::Object(id)];
            entry.target_assignments = build_target_assignments(&reqs, &entry.targets, 0).unwrap();
            g.push_to_stack(entry);
            if branch {
                g.move_object_by_effect(id, Zone::Hand).unwrap();
            }
        } else {
            g.push_to_stack(entry);
        }
        let mut dm = Choices {
            move_count: usize::from(branch),
            ..Default::default()
        };
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert_eq!(dm.partitions, usize::from(!illegal || !branch));
        if !illegal {
            let now = g.find_object_by_stable_id(stable).unwrap();
            assert_eq!(g.object(now).unwrap().zone == Zone::Hand, !branch);
            assert_eq!(
                g.player(A).unwrap().hand.len(),
                if matches!(c.name.as_str(), "Read the Bones" | "Notion Rain") {
                    2
                } else {
                    1
                }
            );
        }
    }
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "explore" | "twice" | "departed" | "noncreature" | "atomic" => explore(c),
        "scry" | "surveil" | "order" => arrange(c),
        "quality" => quality(c),
        "short" | "radiation" => radiation(c),
        "illegal" | "then-draw" => spell(c),
        _ => unreachable!(),
    }
}
