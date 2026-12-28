//! OutsideGame holds the eligible sideboard (or casual collection) supplied by
//! the host. These scenarios check engine selection, not tournament registration.
use super::*;
use ironsmith::{
    AbilityKind, DecisionMaker, Effect, EffectContext, ManaCost, ManaSymbol, SpecialAction,
    StackEntry, Subtype,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext},
    effects::LearnEffect,
    execute_effect,
    game_loop::resolve_stack_entry_with,
    special_actions,
};

struct Choose {
    discard: bool,
    pick: Option<ObjectId>,
    offered: Vec<ObjectId>,
}
impl DecisionMaker for Choose {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.discard
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let legal: Vec<_> = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect();
        if self.discard && self.pick.is_none() {
            return legal.into_iter().take(1).collect();
        }
        self.offered.extend(legal.iter().copied());
        self.pick
            .filter(|id| legal.contains(id))
            .into_iter()
            .collect()
    }
}

fn definition(name: &str, types: Vec<CardType>, cost: u32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(types)
        .mana_cost(ManaCost::new().add_generic(cost))
        .build()
}
fn learn_in(e: &Effect) -> Option<Effect> {
    if e.downcast_ref::<LearnEffect>().is_some() {
        return Some(e.clone());
    }
    let mut result = None;
    e.visit_child_effects(&mut |child| {
        if result.is_none() {
            result = learn_in(child);
        }
    });
    result
}
fn learn_action(d: &CardDefinition) -> Effect {
    let spell = d
        .spell_effect
        .iter()
        .flat_map(|prog| prog.flattened_default_effects());
    let abilities = d.abilities.iter().flat_map(|a| match &a.kind {
        AbilityKind::Activated(a) => a.effects.flattened_default_effects(),
        AbilityKind::Triggered(t) => t.effects.flattened_default_effects(),
        _ => &[],
    });
    spell
        .chain(abilities)
        .find_map(learn_in)
        .expect("expected an executable learn instruction")
}
fn learn(c: &Case) {
    let subtype = c.scenario == "lesson";
    let control = c.scenario == "shared:control";
    let mut g = game();
    let source = if subtype {
        creature(&mut g, "Instructor", 2, 2)
    } else {
        g.create_object_from_definition(
            &c.def,
            A,
            if c.def.spell_effect.is_some() {
                Zone::Stack
            } else {
                Zone::Battlefield
            },
        )
    };
    let action = if subtype || control {
        Effect::new(LearnEffect::new())
    } else {
        learn_action(&c.def)
    };
    let lesson = if subtype {
        assert!(
            c.def
                .card
                .card_types
                .iter()
                .any(|t| matches!(t, CardType::Instant | CardType::Sorcery))
        );
        assert!(c.def.card.subtypes.contains(&Subtype::Lesson));
        c.def.clone()
    } else {
        CardDefinitionBuilder::new(CardId::new(), "Eligible lesson")
            .card_types(vec![CardType::Sorcery])
            .subtypes(vec![Subtype::Lesson])
            .build()
    };
    let other = definition("Not a Lesson", vec![CardType::Sorcery], 2);
    let hand = g.create_object_from_definition(&other, A, Zone::Hand);
    g.create_object_from_definition(&lesson, A, Zone::Library);
    g.create_object_from_definition(&lesson, A, Zone::Exile);
    g.create_object_from_definition(&lesson, B, Zone::OutsideGame);
    g.create_object_from_definition(&other, A, Zone::OutsideGame);
    let eligible = g.create_object_from_definition(&lesson, A, Zone::OutsideGame);
    let key = g.object(eligible).unwrap().stable_id;
    if c.scenario == "optional" || control {
        let mut probe = g.clone();
        if control {
            // The instruction source is often a spell on the stack. Binding
            // control to a permanent would expire it before this choice.
            probe.add_scoped_player_control(B, A, None);
            assert_eq!(probe.controlling_player_for(A), B);
        }
        let mut dm = Choose {
            discard: false,
            pick: control.then_some(eligible),
            offered: vec![],
        };
        execute_effect(
            &mut probe,
            &action,
            &mut EffectContext::new_default(source, A).with_decision_maker(&mut dm),
        )
        .unwrap();
        assert_eq!(dm.offered, if control { vec![] } else { vec![eligible] });
        assert_eq!(probe.players[0].hand.len(), 1);
        assert!(probe.players[0].hand.contains(&hand));
        assert_eq!(probe.object(eligible).unwrap().zone, Zone::OutsideGame);
        assert_eq!(probe.players[0].library.len(), 1);
        if !control {
            let mut rummage = g.clone();
            let mut dm = Choose {
                discard: true,
                pick: None,
                offered: vec![],
            };
            execute_effect(
                &mut rummage,
                &action,
                &mut EffectContext::new_default(source, A).with_decision_maker(&mut dm),
            )
            .unwrap();
            assert_eq!(rummage.players[0].graveyard.len(), 1);
            assert_eq!(rummage.players[0].hand.len(), 1);
            assert!(rummage.players[0].library.is_empty());
            assert_eq!(rummage.object(eligible).unwrap().zone, Zone::OutsideGame);
        }
    }
    if c.scenario == "limited" {
        let mut empty = g.clone();
        empty.move_object_by_effect(eligible, Zone::Exile).unwrap();
        let mut dm = Choose {
            discard: false,
            pick: Some(eligible),
            offered: vec![],
        };
        execute_effect(
            &mut empty,
            &action,
            &mut EffectContext::new_default(source, A).with_decision_maker(&mut dm),
        )
        .unwrap();
        assert!(dm.offered.is_empty());
        assert_eq!(empty.players[0].hand.len(), 1);
    }
    let mut dm = Choose {
        discard: false,
        pick: Some(eligible),
        offered: vec![],
    };
    execute_effect(
        &mut g,
        &action,
        &mut EffectContext::new_default(source, A).with_decision_maker(&mut dm),
    )
    .unwrap();
    assert_eq!(dm.offered, vec![eligible]);
    assert_eq!(g.players[0].hand.len(), 2);
    assert!(g.players[0].hand.contains(&hand));
    let now = g.find_object_by_stable_id(key).unwrap();
    assert!(g.players[0].hand.contains(&now));
    if c.scenario == "keep" {
        g.move_object_by_effect(hand, Zone::Exile).unwrap();
        execute_effect(
            &mut g,
            &Effect::discard(1),
            &mut EffectContext::new_default(source, A).with_decision_maker(&mut First),
        )
        .unwrap();
        g.next_turn();
        assert!(
            g.players[0]
                .graveyard
                .contains(&g.find_object_by_stable_id(key).unwrap())
        );
    }
}
fn wish(c: &Case) {
    let mut g = game();
    let kind = match c.name.as_str() {
        "Living Wish" => CardType::Land,
        "Golden Wish" => CardType::Artifact,
        "Cunning Wish" => CardType::Instant,
        _ => CardType::Sorcery,
    };
    let d = definition("Eligible", vec![kind], 1);
    let pick = g.create_object_from_definition(&d, A, Zone::OutsideGame);
    // Death Wish takes an unrestricted card once its "may" is accepted.
    // Two legal choices prevent automatic selection of a sole candidate.
    let other = g.create_object_from_definition(&d, A, Zone::OutsideGame);
    g.create_object_from_definition(&d, B, Zone::OutsideGame);
    g.create_object_from_definition(&d, A, Zone::Exile);
    let key = g.object(pick).unwrap().stable_id;
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A));
    let mut dm = Choose {
        discard: true,
        pick: Some(pick),
        offered: vec![],
    };
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    assert_eq!(dm.offered.len(), 2);
    assert!(dm.offered.contains(&pick) && dm.offered.contains(&other));
    assert_eq!(g.object(other).unwrap().zone, Zone::OutsideGame);
    assert!(
        g.players[0]
            .hand
            .contains(&g.find_object_by_stable_id(key).unwrap())
    );
}
fn companion(c: &Case) {
    let mut g = game();
    let name = c.name.split([',', ' ']).next().unwrap();
    let min = 60;
    let count = if name == "Yorion" { 80 } else { 60 };
    let cost = if name == "Gyruda" { 2 } else { 3 };
    let make = |i| definition(&format!("Deck {i}"), vec![CardType::Instant], cost);
    let deck: Vec<_> = (0..count)
        .map(|i| g.create_object_from_definition(&make(i), A, Zone::Library))
        .collect();
    let id = g.create_object_from_definition(&c.def, A, Zone::OutsideGame);
    let key = g.object(id).unwrap().stable_id;
    let bad = match name {
        "Gyruda" => definition("Odd", vec![CardType::Instant], 1),
        "Lurrus" => definition("Large", vec![CardType::Artifact], 4),
        "Lutri" => make(0),
        _ => definition("Other", vec![CardType::Creature], 2),
    };
    let reserve = g.create_object_from_definition(&bad, A, Zone::OutsideGame);
    let mut invalid = deck.clone();
    if name == "Yorion" {
        invalid.pop();
    } else {
        invalid[1] = reserve;
    }
    assert!(g.designate_companion(A, id, &invalid, min).is_err());
    assert!(g.players[0].companion.is_none());
    g.designate_companion(A, id, &deck, min).unwrap();
    assert_eq!(g.players[0].companion, Some(id));
    assert_eq!(g.object(id).unwrap().zone, Zone::OutsideGame);
    assert_eq!(g.players[0].library.len(), count);
    match c.scenario.as_str() {
        "outside" | "reveal" | "condition" => {
            let second = g.create_object_from_definition(&c.def, A, Zone::OutsideGame);
            assert!(g.designate_companion(A, second, &deck, min).is_err());
            assert!(g.designate_companion(B, second, &deck, min).is_err());
            assert_eq!(g.players[0].companion, Some(id));
            assert_eq!(g.object(reserve).unwrap().zone, Zone::OutsideGame);
            assert!(g.players[0].hand.is_empty());
        }
        "abilities" if name == "Lurrus" => {
            // Functional-zone metadata can include a zone used to discover a
            // companion. Test the graveyard casting permission itself.
            let small = definition("Small", vec![CardType::Artifact], 2);
            let spell = g.create_object_from_definition(&small, A, Zone::Graveyard);
            let large = g.create_object_from_definition(&bad, A, Zone::Graveyard);
            g.player_mut(A).unwrap().mana_pool.colorless = 5;
            let offered = |game: &GameState, id: ObjectId| {
                ironsmith::compute_legal_actions(game,A).unwrap().iter().any(|a|
                    matches!(a,ironsmith::LegalAction::CastSpell {spell_id,from_zone:Zone::Graveyard,..} if *spell_id==id))
            };
            assert!(
                !offered(&g, spell),
                "Lurrus outside the game granted a graveyard cast"
            );
            special_actions::perform(
                SpecialAction::Companion { card_id: id },
                &mut g,
                A,
                &mut First,
            )
            .unwrap();
            let hand = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.object(hand).unwrap().zone, Zone::Hand);
            assert!(
                !offered(&g, spell),
                "Lurrus in hand granted a graveyard cast"
            );
            g.move_object_by_effect(hand, Zone::Battlefield).unwrap();
            g.player_mut(A).unwrap().mana_pool.colorless = 5;
            g.refresh_continuous_state().unwrap();
            assert!(offered(&g, spell), "Lurrus in play should permit MV 2");
            assert!(!offered(&g, large), "Lurrus in play permitted MV 4");
        }
        "abilities" => {
            let others:Vec<_>=g.object(id).unwrap().abilities.iter().filter(|a|!matches!(&a.kind,AbilityKind::Static(s) if s.companion_deck_condition().is_some())).collect();
            assert!(!others.is_empty());
            for a in others {
                assert!(a.functional_zones.contains(&Zone::Battlefield));
                assert!(!a.functional_zones.contains(&Zone::OutsideGame));
            }
        }
        "ordinary" => {
            let mut main = game();
            main.create_object_from_definition(&bad, A, Zone::Library);
            let card = main.create_object_from_definition(&c.def, A, Zone::Library);
            let stable = main.object(card).unwrap().stable_id;
            assert!(main.designate_companion(A, card, &[], 0).is_err());
            main.draw_cards(A, 2);
            assert!(
                main.players[0]
                    .hand
                    .contains(&main.find_object_by_stable_id(stable).unwrap())
            );
            assert!(main.players[0].companion.is_none());
        }
        "payment" | "special" => {
            let action = || SpecialAction::Companion { card_id: id };
            g.player_mut(A)
                .unwrap()
                .mana_pool
                .add(ManaSymbol::Colorless, 2);
            assert!(special_actions::perform(action(), &mut g, A, &mut First).is_err());
            assert_eq!(g.players[0].mana_pool.total(), 2);
            g.player_mut(A)
                .unwrap()
                .mana_pool
                .add(ManaSymbol::Colorless, 1);
            let mut off = g.clone();
            off.turn.phase = Phase::Combat;
            assert!(special_actions::can_perform_check(&action(), &off, A).is_err());
            let mut busy = g.clone();
            busy.push_to_stack(StackEntry::ability(id, A, vec![Effect::draw(1)]));
            assert!(special_actions::can_perform_check(&action(), &busy, A).is_err());
            special_actions::perform(action(), &mut g, A, &mut First).unwrap();
            assert_eq!(g.players[0].mana_pool.total(), 0);
            assert!(g.stack.is_empty());
            assert_eq!(g.turn.priority_player, Some(A));
            let card = g.find_object_by_stable_id(key).unwrap();
            assert!(g.players[0].hand.contains(&card));
            assert!(g.players[0].companion_special_action_used);
            execute_effect(
                &mut g,
                &Effect::discard(1),
                &mut EffectContext::new_default(card, A).with_decision_maker(&mut First),
            )
            .unwrap();
            assert!(
                g.players[0]
                    .graveyard
                    .contains(&g.find_object_by_stable_id(key).unwrap())
            );
        }
        "umori" => {
            use CardType::*;
            for (types, ok) in [(vec![Enchantment, Creature], true), (vec![Artifact], false)] {
                let defs = [vec![Artifact, Creature], types, vec![Creature]]
                    .map(|v| definition("Mixed", v, 1));
                assert_eq!(
                    g.validate_companion_definition(&c.def, &defs, 3).is_ok(),
                    ok
                );
            }
        }
        "yorion" => {
            for minimum in [40, 60, 100] {
                let defs = vec![make(0); minimum + 20];
                for n in [minimum, minimum + 19, minimum + 20] {
                    assert_eq!(
                        g.validate_companion_definition(&c.def, &defs[..n], minimum)
                            .is_ok(),
                        n == minimum + 20
                    );
                }
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "optional" | "keep" | "limited" | "sideboard" | "lesson" | "shared:control" => learn(c),
        "wish" => wish(c),
        "library" => {
            let mut g = game();
            let x = g.create_object_from_definition(&c.def, A, Zone::Library);
            let key = g.object(x).unwrap().stable_id;
            assert!(g.players[0].library.contains(&x));
            assert_eq!(g.draw_cards(A, 1).len(), 1);
            let y = g.find_object_by_stable_id(key).unwrap();
            assert!(g.players[0].hand.contains(&y));
            assert!(
                g.object(y)
                    .unwrap()
                    .zone_subtypes()
                    .contains(&Subtype::Lesson)
            );
        }
        _ => companion(c),
    }
}
