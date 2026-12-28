//! Track the same card through library, graveyard and its eventual destination.
use super::*;
use ironsmith::{
    AbilityKind, ChooseSpec, ColorSet, DecisionMaker, Effect, ManaCost, StackEntry, Subtype,
    Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext, ViewCardsContext},
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    ids::StableId,
};
#[derive(Default)]
struct Pick {
    decline: bool,
    maximal: bool,
    seen: Vec<StableId>,
    discard_at: Vec<usize>,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.decline && c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if c.candidates
            .iter()
            .any(|o| g.player(B).unwrap().hand.contains(&o.id))
        {
            self.discard_at.push(g.player(B).unwrap().library.len());
        }
        if self.decline {
            return c
                .candidates
                .iter()
                .filter(|o| o.legal)
                .take(c.min)
                .map(|o| o.id)
                .collect();
        }
        if c.min == 0 && !self.maximal {
            return c
                .candidates
                .iter()
                .filter(|o| o.legal)
                .take(1)
                .map(|o| o.id)
                .collect();
        }
        First.decide_objects(g, c)
    }
    fn view_cards(&mut self, g: &GameState, _: PlayerId, ids: &[ObjectId], ctx: &ViewCardsContext) {
        if ctx.public {
            self.seen
                .extend(ids.iter().map(|&i| g.object(i).unwrap().stable_id));
        }
    }
}
fn other(route: &str, name: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn sample(t: CardType) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Specimen")
        .card_types(vec![t])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build()
}
fn put(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> StableId {
    let i = g.create_object_from_definition(d, p, z);
    g.object(i).unwrap().stable_id
}
fn seed(g: &mut GameState, p: PlayerId, n: usize) -> Vec<StableId> {
    (0..n)
        .map(|_| put(g, &sample(CardType::Enchantment), p, Zone::Library))
        .collect()
}
fn at(g: &GameState, s: StableId, z: Zone) -> ObjectId {
    let id = g.find_object_by_stable_id(s).unwrap();
    assert_eq!(g.object(id).unwrap().zone, z);
    id
}
fn resolve(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn action(g: &mut GameState, p: PlayerId, e: Effect) {
    let i = g.new_object_id();
    g.push_to_stack(StackEntry::ability(i, p, vec![e]));
    resolve(g, &mut Pick::default());
}
fn stack(g: &mut GameState, c: &Case, ts: Vec<Target>) -> ObjectId {
    let spell = matches!(
        c.id,
        8366 | 16416
            | 16775
            | 17020
            | 18757
            | 33291
            | 42228
            | 48183
            | 54856
            | 69340
            | 71110
            | 71329
            | 71330
            | 74389
    );
    let id = g.create_object_from_definition(
        &c.def,
        A,
        if spell || c.id == 56299 {
            Zone::Stack
        } else {
            Zone::Battlefield
        },
    );
    let mut e = if spell {
        StackEntry::new(id, A)
    } else {
        let mut it = c
            .def
            .abilities
            .iter()
            .enumerate()
            .filter_map(|(i, a)| match &a.kind {
                AbilityKind::Activated(a) => Some((i, a.effects.clone())),
                AbilityKind::Triggered(a) => Some((i, a.effects.clone())),
                _ => None,
            });
        let (i, eff) = if matches!(c.id, 3804 | 47557 | 49699 | 68972 | 70580) {
            it.next_back()
        } else {
            it.next()
        }
        .unwrap();
        StackEntry::ability(id, A, eff).with_ability_index(i)
    };
    let program = e
        .ability_effects
        .as_ref()
        .or(c.def.spell_effect.as_ref())
        .unwrap();
    let req = extract_target_requirements_from_program_with_modes(g, program, A, Some(id), None);
    if ts.is_empty() {
        assert!(req.is_empty(), "expected no targeting");
    }
    e.target_assignments = build_target_assignments(&req, &ts, 0).unwrap();
    e.targets = ts;
    if c.id == 42228 {
        g.object_mut(id).unwrap().x_value = Some(3);
        e.x_value = Some(3);
    }
    g.push_to_stack(e.with_source_info(g.object(id).unwrap().stable_id, c.name.clone()));
    if matches!(c.id, 49699 | 68972) {
        g.move_object_by_effect(
            id,
            if c.id == 49699 {
                Zone::Graveyard
            } else {
                Zone::Exile
            },
        )
        .unwrap();
    }
    id
}
fn recover(c: &Case) {
    use CardType::*;
    let n = match c.id {
        3804 | 36863 | 47557 | 49699 | 68972 => 4,
        8366 => 10,
        17020 | 29707 | 48183 | 71110 => 2,
        17744 | 56299 => 5,
        _ => 3,
    };
    let dst = match c.id {
        27435 | 29707 => Zone::Library,
        36863 => Zone::Exile,
        8366 | 29844 | 48183 | 49699 | 52450 | 56299 | 65566 | 68972 | 70580 => Zone::Battlefield,
        _ => Zone::Hand,
    };
    for old in [false, true] {
        let mut g = game();
        let p = if c.id == 52450 || c.id == 48183 && old {
            B
        } else {
            A
        };
        let mut d = CardDefinitionBuilder::new(CardId::new(), "Prize")
            .card_types(match c.id {
                19365 | 27435 | 52450 => vec![Land],
                17744 => vec![Artifact],
                29707 | 33291 => vec![Instant],
                65566 => vec![Artifact, Creature],
                _ => vec![Creature],
            })
            .power_toughness(PowerToughness::fixed(2, 2));
        if c.id == 17744 {
            d = d.subtypes(vec![Subtype::Equipment]);
        }
        if c.id == 3804 {
            d = d.subtypes(vec![Subtype::Rat]);
        }
        if matches!(c.id, 29844 | 54856) {
            d = d.subtypes(vec![Subtype::Elf]);
        }
        if matches!(c.id, 65566 | 70580) {
            d = d.mana_cost(ManaCost::from_generic(2));
        }
        let d = d.build();
        let mut prizes = vec![];
        let mut participants = vec![p];
        if matches!(c.id, 8366 | 36863) {
            participants.push(B);
        }
        for who in participants {
            let prior = old ^ (who != p);
            seed(&mut g, who, 1);
            let card = put(
                &mut g,
                &d,
                who,
                if prior {
                    Zone::Graveyard
                } else {
                    Zone::Library
                },
            );
            prizes.push(card);
            if c.id == 18757 {
                prizes.push(put(
                    &mut g,
                    &sample(Land),
                    who,
                    if prior {
                        Zone::Graveyard
                    } else {
                        Zone::Library
                    },
                ));
            }
            let fresh = if prior {
                0
            } else if c.id == 18757 {
                2
            } else {
                1
            };
            if c.id == 71110 {
                // Either selection from the pair leaves a creature card in the graveyard.
                if prior {
                    for _ in 0..2 {
                        put(&mut g, &sample(Instant), who, Zone::Library);
                    }
                } else {
                    prizes.push(put(&mut g, &d, who, Zone::Library));
                }
            } else {
                seed(&mut g, who, n - fresh);
            }
        }
        let src = stack(
            &mut g,
            c,
            if c.id == 52450 {
                vec![Target::Player(B)]
            } else {
                vec![]
            },
        );
        let source = g.object(src).map(|o| o.stable_id);
        resolve(
            &mut g,
            &mut Pick {
                maximal: c.id == 18757,
                ..Default::default()
            },
        );
        if c.id == 71110 && !old {
            assert_eq!(
                prizes
                    .iter()
                    .filter(|&&s| g
                        .player(A)
                        .unwrap()
                        .hand
                        .contains(&g.find_object_by_stable_id(s).unwrap()))
                    .count(),
                1
            );
        } else {
            for s in prizes {
                let id = at(&g, s, dst);
                if dst == Zone::Library {
                    assert_eq!(g.player(A).unwrap().library.last(), Some(&id));
                }
                if dst == Zone::Battlefield {
                    assert_eq!(g.current_controller(id).unwrap(), A);
                }
                if matches!(c.id, 49699 | 52450) {
                    assert!(g.is_tapped(id));
                }
            }
        }
        assert_eq!(
            g.player(p).unwrap().library.len(),
            1 + usize::from(dst == Zone::Library)
        );
        if c.id == 33291 {
            at(&g, source.unwrap(), Zone::Graveyard);
        }
    }
}
fn reveal(c: &Case) {
    let mut g = game();
    let p = if c.id == 30719 { A } else { B };
    let mut cards = seed(&mut g, p, 4);
    if matches!(c.id, 30719 | 42228) {
        cards.push(put(&mut g, &sample(CardType::Land), p, Zone::Library));
    }
    let mut targets = vec![];
    if c.id == 16775 {
        targets.push(Target::Object(g.create_object_from_definition(
            &sample(CardType::Land),
            B,
            Zone::Battlefield,
        )));
    }
    stack(&mut g, c, targets);
    let mut dm = Pick::default();
    resolve(&mut g, &mut dm);
    for s in cards {
        at(&g, s, Zone::Graveyard);
        assert!(dm.seen.contains(&s), "missing public reveal");
    }
}
fn angel(c: &Case) {
    for n in [0, 3, 9] {
        let mut g = game();
        seed(&mut g, A, n);
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        if c.id == 2321 {
            g.create_object_from_definition(
                &other("leyline-of-punishment", "Leyline of Punishment"),
                B,
                Zone::Battlefield,
            );
        }
        g.refresh_continuous_state().unwrap();
        action(
            &mut g,
            B,
            Effect::deal_damage(3, ChooseSpec::SpecificPlayer(A)),
        );
        assert_eq!(
            g.player(A).unwrap().life,
            if c.id == 2321 { 17 } else { 20 }
        );
        assert_eq!(g.player(A).unwrap().graveyard.len(), n.min(6));
    }
}
fn grave(c: &Case) {
    let mut g = game();
    g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let d = sample(CardType::Creature);
    let from_hand = put(&mut g, &d, B, Zone::Hand);
    let from_lib = put(&mut g, &d, B, Zone::Library);
    let dying = put(&mut g, &d, B, Zone::Battlefield);
    g.refresh_continuous_state().unwrap();
    action(&mut g, B, Effect::mill(1));
    action(&mut g, B, Effect::discard(1));
    let id = at(&g, dying, Zone::Battlefield);
    action(&mut g, A, Effect::destroy(ChooseSpec::SpecificObject(id)));
    at(&g, from_hand, Zone::Graveyard);
    at(&g, from_lib, Zone::Graveyard);
    at(&g, dying, Zone::Exile);
}
fn replace(c: &Case) {
    for &rip in if c.id == 68966 {
        &[false][..]
    } else {
        &[false, true][..]
    } {
        for yes in [false, true] {
            let mut g = game();

            if rip {
                g.create_object_from_definition(
                    &other("rest-in-peace", "Rest in Peace"),
                    A,
                    Zone::Battlefield,
                );
            }
            let n = if c.id == 74389 { 5 } else { 3 };
            let rest = (0..n - 1)
                .map(|_| put(&mut g, &sample(CardType::Instant), A, Zone::Library))
                .collect::<Vec<_>>();
            let hit = put(
                &mut g,
                &sample(if yes {
                    CardType::Artifact
                } else {
                    CardType::Instant
                }),
                A,
                Zone::Library,
            );
            g.refresh_continuous_state().unwrap();
            let src = stack(&mut g, c, vec![]);
            resolve(&mut g, &mut Pick::default());
            let dst = if rip { Zone::Exile } else { Zone::Graveyard };
            for s in rest {
                at(&g, s, dst);
            }
            at(&g, hit, if yes { Zone::Hand } else { dst });
            if c.id != 74389 {
                assert_eq!(
                    g.counter_count(src, CounterType::PlusOnePlusOne),
                    if yes { 0 } else { 1 }
                );
            }
        }
    }
}
fn compare(c: &Case) {
    let mut g = game();
    let modifier = if c.id == 31165 {
        other("bruvac-the-grandiloquent", "Bruvac the Grandiloquent")
    } else {
        c.def.clone()
    };
    let reveal = if c.id == 31165 {
        c.def.clone()
    } else {
        other("hit-it", "Hit It!")
    };
    g.create_object_from_definition(&modifier, B, Zone::Battlefield);
    seed(&mut g, A, 20);
    g.refresh_continuous_state().unwrap();
    let id = g.create_object_from_definition(&reveal, A, Zone::Hand);
    g.move_object_by_effect(id, Zone::Battlefield).unwrap();
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    resolve(&mut g, &mut Pick::default());
    assert_eq!(g.player(A).unwrap().graveyard.len(), 5);
    let s = g.create_object_from_definition(&other("tome-scour", "Tome Scour"), B, Zone::Stack);
    g.push_to_stack(StackEntry::new(s, B).with_targets(vec![Target::Player(A)]));
    resolve(&mut g, &mut Pick::default());
    assert_eq!(
        g.player(A).unwrap().graveyard.len(),
        if c.id == 67631 { 14 } else { 15 }
    );
}
fn narco(c: &Case) {
    let mut g = game();
    let s = put(&mut g, &c.def, A, Zone::Library);
    let id =
        g.create_object_from_definition(&other("mind-funeral", "Mind Funeral"), B, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, B).with_targets(vec![Target::Player(A)]));
    let mut dm = Pick::default();
    resolve(&mut g, &mut dm);
    at(&g, s, Zone::Graveyard);
    assert!(dm.seen.contains(&s));
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
    resolve(&mut g, &mut dm);
    at(&g, s, Zone::Battlefield);
}
fn repeat(c: &Case) {
    for pairs in [0, 1, 5] {
        let mut g = game();
        let mut white = sample(CardType::Creature);
        white.card.color_indicator = Some(ColorSet::WHITE);
        seed(&mut g, B, 3);
        for _ in 0..pairs * 2 {
            put(&mut g, &white, B, Zone::Library);
        }
        stack(&mut g, c, vec![Target::Player(B)]);
        resolve(&mut g, &mut Pick::default());
        assert_eq!(g.player(B).unwrap().library.len(), 1);
    }
}
fn order(c: &Case) {
    let mut g = game();
    seed(&mut g, B, 4);
    for _ in 0..3 {
        put(&mut g, &sample(CardType::Land), B, Zone::Hand);
    }
    stack(&mut g, c, vec![Target::Player(B)]);
    let mut dm = Pick::default();
    resolve(&mut g, &mut dm);
    assert!(!dm.discard_at.is_empty() && dm.discard_at.iter().all(|&n| n == 4));
    let p = g.player(B).unwrap();
    assert_eq!((p.hand.len(), p.library.len(), p.life), (1, 2, 18));
}
fn land(c: &Case) {
    for decline in [false, true] {
        let mut g = game();
        if c.id == 71329 && !decline {
            // Any intervening trip through the graveyard would be replaced.
            g.create_object_from_definition(
                &other("rest-in-peace", "Rest in Peace"),
                B,
                Zone::Battlefield,
            );
            g.refresh_continuous_state().unwrap();
        }
        let land = put(&mut g, &sample(CardType::Land), A, Zone::Library);
        let src = stack(&mut g, c, vec![]);
        let s = g.object(src).unwrap().stable_id;
        let mut dm = Pick {
            decline,
            ..Default::default()
        };
        resolve(&mut g, &mut dm);
        if c.id == 45997 {
            at(
                &g,
                land,
                if decline {
                    Zone::Library
                } else {
                    Zone::Graveyard
                },
            );
        } else {
            at(
                &g,
                land,
                if decline {
                    Zone::Library
                } else {
                    Zone::Battlefield
                },
            );
            at(&g, s, if decline { Zone::Graveyard } else { Zone::Hand });
        }
    }
}
fn mandatory(c: &Case) {
    let mut g = game();
    seed(&mut g, A, 3);
    let body = put(&mut g, &sample(CardType::Creature), A, Zone::Library);
    stack(&mut g, c, vec![]);
    resolve(
        &mut g,
        &mut Pick {
            decline: true,
            ..Default::default()
        },
    );
    at(&g, body, Zone::Hand);
    assert_eq!(g.player(A).unwrap().graveyard.len(), 4);
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "recover" => recover(c),
        "reveal" => reveal(c),
        "angel" => angel(c),
        "grave" => grave(c),
        "replace" => replace(c),
        "compare" => compare(c),
        "narco" => narco(c),
        "repeat" => repeat(c),
        "order" => order(c),
        "return" | "nylea" => land(c),
        "mandatory" => mandatory(c),
        _ => unreachable!(),
    }
}
