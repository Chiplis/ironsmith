//! For cascade and discover, start at the cast event or discover
//! instruction so the checks are independent of unrelated spell effects.
use super::*;
use ironsmith::card::LinkedFaceLayout;
use ironsmith::decision::SelectFirstDecisionMaker;
use ironsmith::decisions::context::{BooleanContext, SelectOptionsContext};
use ironsmith::events::SpellCastEvent;
use ironsmith::game_loop::{put_triggers_on_stack, resolve_stack_entry, resolve_stack_entry_with};
use ironsmith::special_actions::{SpecialAction, perform};
use ironsmith::triggers::TriggerEvent;
use ironsmith::{
    ChooseSpec, DecisionMaker, Effect, EffectContext, LegalAction, ManaCost, ManaSymbol,
    StackEntry, TotalCost, TriggerQueue, check_triggers, compute_legal_actions, execute_effect,
};

fn can_cast(g: &GameState, id: ObjectId) -> bool {
    compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}

fn foretell(c: &Case) {
    let mut g = game();
    let mut def = c.def.clone();
    if c.scenario == "surcharge" {
        def.additional_cost = TotalCost::from_cost(ironsmith::costs::Cost::life(3));
    }
    let id = g.create_object_from_definition(&def, A, Zone::Hand);
    g.player_mut(A)
        .unwrap()
        .mana_pool
        .add(ManaSymbol::Colorless, 2);
    let action = SpecialAction::Foretell { card_id: id };
    if c.scenario == "special" {
        let body = creature(&mut g, "Responder", 1, 1);
        g.push_to_stack(StackEntry::ability(body, A, vec![Effect::gain_life(1)]));
        g.turn.active_player = B;
        assert!(
            !compute_legal_actions(&g, A)
                .unwrap()
                .contains(&LegalAction::SpecialAction(action.clone()))
        );
        g.turn.active_player = A;
    }
    assert!(
        compute_legal_actions(&g, A)
            .unwrap()
            .contains(&LegalAction::SpecialAction(action.clone()))
    );
    let size = g.stack.len();
    perform(action, &mut g, A, &mut SelectFirstDecisionMaker).unwrap();
    assert_eq!(g.stack.len(), size);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    assert_eq!(g.exile.len(), 1);
    let ex = g.exile[0];
    assert!(g.is_foretold(ex) && g.is_face_down(ex));
    assert!(g.can_player_look_at_face_down_exiled_card(ex, A));
    assert!(!g.can_player_look_at_face_down_exiled_card(ex, B));
    if c.scenario != "special" {
        for color in [
            ManaSymbol::White,
            ManaSymbol::Blue,
            ManaSymbol::Black,
            ManaSymbol::Red,
            ManaSymbol::Green,
        ] {
            g.player_mut(A).unwrap().mana_pool.add(color, 8);
        }
        assert!(!can_cast(&g, ex), "same turn");
        g.turn.turn_number += 1;
        g.turn.active_player = B;
        if c.scenario != "surcharge" {
            assert_eq!(can_cast(&g, ex), c.scenario == "instant", "opponent's turn");
        }
        g.turn.turn_number += 1;
        g.turn.active_player = A;
        assert!(can_cast(&g, ex), "later main phase");
        if c.scenario == "surcharge" {
            g.player_mut(A).unwrap().life = 2;
            assert!(!can_cast(&g, ex), "mandatory life payment");
        }
    }
}

fn probe(name: &str, mv: u32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Sorcery])
        .mana_cost(ManaCost::from_generic(mv))
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build()
}

fn impulse(c: &Case) {
    let mut g = game();
    let land = CardDefinitionBuilder::new(CardId::new(), "Land")
        .card_types(vec![CardType::Land])
        .build();
    let subject = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(subject, A));
    g.create_object_from_definition(&probe("Impulse", 1), A, Zone::Library);
    g.create_object_from_definition(&land, A, Zone::Library);
    resolve_stack_entry(&mut g).unwrap();
    assert_eq!(g.exile.len(), 2);
    assert!(g.exile.iter().all(|&id| !g.is_face_down(id)));
    let spell = *g
        .exile
        .iter()
        .find(|&&id| !g.object(id).unwrap().is_land())
        .unwrap();
    let land = *g
        .exile
        .iter()
        .find(|&&id| g.object(id).unwrap().is_land())
        .unwrap();
    let play = |g: &GameState| {
        compute_legal_actions(g, A)
            .unwrap()
            .contains(&LegalAction::PlayLand { land_id: land })
    };
    assert!(play(&g));
    assert!(!can_cast(&g, spell), "must pay printed cost");
    g.player_mut(A)
        .unwrap()
        .mana_pool
        .add(ManaSymbol::Colorless, 1);
    assert!(can_cast(&g, spell));
    let body = creature(&mut g, "Responder", 1, 1);
    g.push_to_stack(StackEntry::ability(body, A, vec![Effect::gain_life(1)]));
    assert!(!play(&g) && !can_cast(&g, spell));
    resolve_stack_entry(&mut g).unwrap();
    g.player_mut(A).unwrap().lands_played_this_turn = 2;
    assert!(!play(&g));
}

// Observe the transient exile zone before the consultation cleans up.
struct Offer {
    accept: bool,
    other: bool,
    observed: bool,
    face_prompts: usize,
}
impl DecisionMaker for Offer {
    fn decide_boolean(&mut self, g: &GameState, ctx: &BooleanContext) -> bool {
        assert_eq!(ctx.player, A);
        assert_eq!(
            g.exile.len(),
            3,
            "land, over-limit card, first qualifying card"
        );
        assert!(g.exile.iter().all(|&id| !g.is_face_down(id)));
        self.observed = true;
        self.accept
    }
    fn decide_options(&mut self, _: &GameState, ctx: &SelectOptionsContext) -> Vec<usize> {
        self.face_prompts += 1;
        let choices = ctx.options.iter().filter(|o| o.legal).collect::<Vec<_>>();
        assert_eq!(choices.len(), 2, "one cast option per face");
        let label = if self.other { "Second" } else { "First" };
        vec![
            choices
                .iter()
                .find(|o| o.description.contains(label))
                .unwrap()
                .index,
        ]
    }
}

fn link(g: &mut GameState, front: &mut CardDefinition, other: &mut CardDefinition, split: bool) {
    front.card.other_face = Some(other.card.id);
    other.card.other_face = Some(front.card.id);
    front.card.other_face_name = Some(other.card.name.clone());
    other.card.other_face_name = Some(front.card.name.clone());
    for d in [front, other] {
        d.card.linked_face_layout = if split {
            LinkedFaceLayout::Split
        } else {
            LinkedFaceLayout::None
        };
        g.register_linked_face_definition(d);
    }
}

fn reveal(c: &Case, kind: &str, route: &str, choose: bool) {
    let mut g = game();
    let cascade = route == "cascade";
    let source = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let limit = if cascade {
        g.push_to_stack(StackEntry::new(source, A));
        let event = TriggerEvent::new(
            SpellCastEvent::from_completed_cast(source, A, Zone::Hand, &g),
            Default::default(),
        );
        let mut q = TriggerQueue::new();
        for t in check_triggers(&g, &event) {
            if t.source == source {
                q.add(t);
            }
        }
        put_triggers_on_stack(&mut g, &mut q).unwrap();
        assert!(g.stack.len() >= 2 && g.stack.last().unwrap().is_ability);
        if kind == "multi" {
            assert!(g.stack.len() >= 3);
        }
        if kind == "counter" {
            let counter = creature(&mut g, "Counter source", 1, 1);
            g.push_to_stack(StackEntry::ability(
                counter,
                A,
                vec![Effect::counter(ChooseSpec::SpecificObject(source))],
            ));
            resolve_stack_entry(&mut g).unwrap();
            assert!(
                !g.stack
                    .iter()
                    .any(|s| !s.is_ability && s.object_id == source)
            );
        }
        c.def.card.mana_cost.as_ref().unwrap().mana_value() - 1
    } else {
        route.parse::<u32>().unwrap()
    };
    let mut hit = probe("First", limit);
    if matches!(kind, "split" | "faces") {
        let split = kind == "split";
        hit = probe("First", 1);
        let mut b = probe(
            "Second",
            if split {
                limit - 1
            } else {
                limit + u32::from(!choose)
            },
        );
        if !split {
            hit = CardDefinitionBuilder::new(CardId::new(), "First")
                .card_types(vec![CardType::Creature])
                .mana_cost(ManaCost::from_generic(1))
                .power_toughness(PowerToughness::fixed(1, 1))
                .build();
            b.card.subtypes.push(ironsmith::Subtype::Adventure);
        }
        link(&mut g, &mut hit, &mut b, split);
    }
    if kind == "impossible" && !choose {
        hit.additional_cost = TotalCost::from_cost(ironsmith::costs::Cost::life(25));
    }
    let land = CardDefinitionBuilder::new(CardId::new(), "Land")
        .card_types(vec![CardType::Land])
        .build();
    let sentinel = g.create_object_from_definition(&probe("Unseen", 1), A, Zone::Library);
    g.create_object_from_definition(&hit, A, Zone::Library);
    let mut miss = probe("Too expensive", limit + 1);
    if kind == "split" {
        // Both halves qualify separately but the card exceeds the threshold.
        miss = probe("Near", 1);
        link(&mut g, &mut miss, &mut probe("Miss", limit), true);
    }
    g.create_object_from_definition(&miss, A, Zone::Library);
    g.create_object_from_definition(&land, A, Zone::Library);
    let original = g.stack.len();
    let mut dm = Offer {
        accept: kind != "decline" || choose,
        other: choose || kind == "faces",
        observed: false,
        face_prompts: 0,
    };
    if cascade {
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
    } else {
        execute_effect(
            &mut g,
            &Effect::discover(limit as i32),
            &mut EffectContext::new(source, A, &mut dm),
        )
        .unwrap();
    }
    let cast = choose || !matches!(kind, "decline" | "impossible");
    if cast || kind == "decline" {
        assert!(dm.observed);
    }
    if matches!(kind, "faces" | "split") {
        // The over-limit Adventure must not reappear in a second, unrestricted
        // chooser. With two legal halves, choosing a spell is a single decision.
        assert_eq!(
            dm.face_prompts,
            usize::from(kind == "split" || choose),
            "unexpected cast-face menu for {kind} with limit {limit}, choose={choose}"
        );
    }
    assert!(g.exile.is_empty());
    assert_eq!(g.player(A).unwrap().library.last(), Some(&sentinel));
    assert_eq!(
        g.stack.len(),
        original - usize::from(cascade) + usize::from(cast)
    );
    if cast {
        let top = g.stack.last().unwrap();
        assert!(!top.is_ability);
        let name = if choose && matches!(kind, "split" | "faces") {
            "Second"
        } else {
            "First"
        };
        assert_eq!(g.object(top.object_id).unwrap().name, name);
        if cascade && kind != "counter" {
            assert_eq!(g.stack[0].object_id, source);
        }
        if kind == "multi" {
            assert!(g.stack[g.stack.len() - 2].is_ability);
        }
    } else if cascade {
        assert_eq!(g.player(A).unwrap().library.len(), 4);
    } else {
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
        assert_eq!(
            g.object(g.player(A).unwrap().hand[0]).unwrap().name,
            "First"
        );
    }
}
pub(super) fn run(c: &Case) {
    if let Some((kind, route)) = c.scenario.split_once(':') {
        if matches!(kind, "split" | "faces" | "decline" | "impossible") {
            reveal(c, kind, route, false);
        }
        reveal(c, kind, route, true);
    } else if c.scenario == "impulse" {
        impulse(c)
    } else {
        foretell(c)
    }
}
