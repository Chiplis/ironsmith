//! Locate first draws by stable identity, then resolve the resulting permission through priority.
use super::*;
use ironsmith::{
    DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, OptionalCost, PriorityLoopState,
    PriorityResponse, StackEntry, Target, TotalCost, TriggerQueue,
    costs::Cost,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, NumberContext, SelectOptionsContext, TargetsContext},
    game_loop::{advance_priority_with_dm, apply_priority_response_with_dm},
};
fn fund(g: &mut GameState, price: &str) {
    for part in price.split('}').filter(|s| !s.is_empty()) {
        let (symbol, n) = match &part[1..] {
            "W" => (ManaSymbol::White, 1),
            "U" => (ManaSymbol::Blue, 1),
            "B" => (ManaSymbol::Black, 1),
            "R" => (ManaSymbol::Red, 1),
            "G" => (ManaSymbol::Green, 1),
            "X" => continue,
            n => (ManaSymbol::Colorless, n.parse().unwrap()),
        };
        g.player_mut(A).unwrap().mana_pool.add(symbol, n);
    }
}
struct Draw {
    first: ironsmith::ids::StableId,
    reveal: bool,
    accept: bool,
    reveals: usize,
    offers: usize,
}
impl DecisionMaker for Draw {
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if c.description.starts_with("Choose optional costs for ") {
            assert_eq!(c.min, 0);
            return vec![];
        }
        if c.description == "Choose a Miracle reveal" {
            let drawn = g.object(c.source.unwrap()).unwrap();
            assert_eq!(drawn.stable_id, self.first);
            assert_eq!(drawn.zone, Zone::Hand);
            self.reveals += 1;
            vec![usize::from(self.reveal)]
        } else {
            First.decide_options(g, c)
        }
    }
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        if c.description == "reveal the first card you draw" {
            self.reveals += 1;
            let id = g.find_object_by_stable_id(self.first).expect("first drawn");
            assert!(g.player(A).unwrap().hand.contains(&id));
            return self.reveal;
        }
        if c.description.to_lowercase().contains("cast")
            && !c.description.to_lowercase().contains("miracle cost")
        {
            return self.accept;
        }
        if c.description.to_lowercase().contains("miracle cost") {
            assert_eq!(g.object(c.source.unwrap()).unwrap().stable_id, self.first);
            self.offers += 1;
            self.accept
        } else {
            self.accept && First.decide_boolean(g, c)
        }
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        c.min
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        First.decide_targets(g, c)
    }
}
fn one(g: &mut GameState, q: &mut TriggerQueue, dm: &mut Draw) {
    let mut state = PriorityLoopState::new(g.players_in_game());
    for _ in 0..g.players_in_game() {
        apply_priority_response_with_dm(
            g,
            q,
            &mut state,
            &PriorityResponse::PriorityAction(LegalAction::PassPriority),
            dm,
        )
        .unwrap();
    }
    advance_priority_with_dm(g, q, dm).unwrap();
}
fn support_card(name: &str, route: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn exercise(c: &Case, active: PlayerId, accept: bool, reveal: bool) {
    let k = c.scenario.as_str();
    let mut g = game();
    g.turn.active_player = active;
    g.turn.priority_player = Some(active);
    let src = creature(&mut g, "Draw source", 2, 2);
    let native = k.strip_prefix("native:");
    let grant = matches!(
        c.name.as_str(),
        "Aminatou, Veil Piercer" | "Lorehold, the Historian"
    );
    let miracle = grant || native.is_some();
    let token = c.name == "Inquisitor Eisenhorn";
    let watch = k == "watch";
    let mut copies = 1;
    let mut sources = Vec::new();
    if native.is_none() {
        let source = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        if watch {
            let god = support_card("God-Eternal Kefnet", "god-eternal-kefnet");
            sources.push(g.create_object_from_definition(&god, A, Zone::Battlefield));
        } else {
            sources.push(source);
        }
        if k == "twice" {
            let clone = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            g.object_mut(clone).unwrap().supertypes.clear();
            sources.push(clone);
            copies = 2;
        }
    }
    let enchant = c.name.starts_with("Aminatou");
    let mut d = if native.is_some() {
        c.def.clone()
    } else {
        CardDefinitionBuilder::new(CardId::new(), "First draw")
            .card_types(vec![if enchant {
                CardType::Enchantment
            } else {
                CardType::Sorcery
            }])
            .mana_cost(ManaCost::from_generic(if enchant { 6 } else { 4 }))
            .build()
    };
    if k == "tax" {
        let tax = support_card("Sphere of Resistance", "sphere-of-resistance");
        g.create_object_from_definition(&tax, A, Zone::Battlefield);
    }
    if k == "observer" {
        static WATCH: std::sync::OnceLock<CardDefinition> = std::sync::OnceLock::new();
        let observer = WATCH.get_or_init(|| {
            ironsmith_compiler_runtime::compile_to_runtime_definition(
                "Draw observer",
                "Type: Enchantment\nWhenever you draw a card, you gain 1 life.",
                false,
            )
            .unwrap()
        });
        g.create_object_from_definition(observer, A, Zone::Battlefield);
    }
    let extra = k == "additional" || native.is_some();
    if extra {
        d.additional_cost = TotalCost::from_cost(Cost::life(3));
        d.optional_costs
            .push(OptionalCost::kicker(TotalCost::from_cost(Cost::life(2))));
        d.alternative_casts.extend(
            CardDefinitionBuilder::new(CardId::new(), "Free offer")
                .overload(ManaCost::new())
                .build()
                .alternative_casts,
        );
    }
    fund(
        &mut g,
        native.unwrap_or(if k == "tax" {
            "{3}"
        } else if copies == 2 {
            "{4}"
        } else {
            "{2}"
        }),
    );
    let mut old = 0;
    if matches!(k, "put" | "identify") {
        let prior = g.create_object_from_definition(&d, A, Zone::Library);
        g.move_object_by_effect(prior, Zone::Hand).unwrap();
        old = 1;
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
        assert!(g.stack.is_empty());
    }
    let n = if k == "three" || k == "identify" {
        3
    } else {
        1
    };
    let mut ids = Vec::new();
    for _ in 0..n {
        let obj = g.create_object_from_definition(&d, A, Zone::Library);
        ids.push(g.object(obj).unwrap().stable_id);
    }
    let first = *ids.last().unwrap();
    let mut dm = Draw {
        first,
        reveal,
        accept,
        reveals: 0,
        offers: 0,
    };
    let mut q = TriggerQueue::new();
    g.push_to_stack(StackEntry::ability(src, A, vec![Effect::draw(n)]));
    one(&mut g, &mut q, &mut dm);
    let drawn = g.find_object_by_stable_id(first).unwrap();
    assert_eq!(g.player(A).unwrap().hand.len(), old + ids.len());
    assert_eq!(
        dm.reveals, copies,
        "one reveal decision per source, only for first draw"
    );
    assert!(g.player(A).unwrap().hand.contains(&drawn));
    if k == "observer" {
        assert_eq!(g.stack.len(), 1);
        one(&mut g, &mut q, &mut dm);
        assert_eq!(g.player(A).unwrap().life, 21);
    }
    assert_eq!(g.stack.len(), if reveal { copies } else { 0 });
    for e in &g.stack {
        assert!(e.is_ability);
        if miracle {
            assert_eq!(e.object_id, drawn)
        } else {
            assert!(sources.contains(&e.object_id))
        }
        if k == "public" || (!miracle && k == "identify") {
            assert!(
                e.tagged_objects
                    .get(&ironsmith::TagKey::from(
                        ironsmith::effects::PUBLIC_REVEALED_TAG
                    ))
                    .is_some_and(|xs| xs
                        .iter()
                        .any(|x| x.object_id == drawn && x.zone == Zone::Hand)),
                "first draw must be publicly visible while the trigger is on the stack"
            );
        }
    }
    if k == "gone" {
        g.move_object_by_effect(drawn, Zone::Exile).unwrap();
    }
    let cast = reveal && accept && !token && !(miracle && k == "gone");
    if reveal {
        for i in (0..copies).rev() {
            one(&mut g, &mut q, &mut dm);
            if cast {
                let spell = g
                    .stack
                    .iter()
                    .find(|e| !e.is_ability)
                    .expect("spell cast by reveal trigger");
                let obj = g.object(spell.object_id).unwrap();
                assert_eq!(obj.name, d.card.name);
                assert_eq!(obj.stable_id == first, miracle);
                if !miracle {
                    assert_eq!(
                        g.turn_store.turn_history.latest_cast_zone(obj.stable_id),
                        Some(Zone::Hand)
                    );
                }
                if k == "tax" {
                    assert_eq!(
                        obj.mana_cost.as_ref().unwrap().mana_value(),
                        d.card.mana_value()
                    );
                }
                let ral = usize::from(c.name == "Ral, Storm Conduit");
                assert_eq!(g.stack.len(), i + 1 + ral);
                assert_eq!(g.player(A).unwrap().mana_pool.total() as usize, 2 * i);
                if i > 0 {
                    one(&mut g, &mut q, &mut dm);
                    assert_eq!(g.stack.len(), i);
                    assert!(g.stack[0].is_ability);
                }
            } else {
                assert_eq!(g.stack.len(), i);
            }
        }
    }
    if extra {
        assert_eq!(
            g.player(A).unwrap().life,
            17,
            "mandatory additional cost, optional kicker declined"
        );
    }
    if token {
        assert_eq!(
            g.battlefield
                .iter()
                .filter(|&&id| g.current_name(id).as_deref() == Some("Cherubael"))
                .count(),
            usize::from(reveal)
        );
    }
    let original = g.find_object_by_stable_id(first).unwrap();
    assert_eq!(
        g.object(original).unwrap().zone,
        if k == "gone" {
            Zone::Exile
        } else if miracle && cast {
            Zone::Stack
        } else {
            Zone::Hand
        }
    );
    if !cast && miracle {
        assert!(!g.miracle_cast_is_authorized(original));
        if k == "decline" {
            assert_eq!(dm.offers, 1);
        }
    }
    if !miracle {
        assert_eq!(
            g.player(A).unwrap().hand.len(),
            old + ids.len() - usize::from(k == "gone")
        );
        assert!(!g.is_publicly_revealed_hidden_card(original));
    }
}
pub(super) fn run(c: &Case) {
    if let Some(case) = c.scenario.strip_prefix("replace:") {
        if case == "order" {
            replacement(c, case, true);
        }
        if case == "cumulative"
            && matches!(
                c.name.as_str(),
                "Thought Reflection" | "Teferi's Ageless Insight"
            )
        {
            replacement(c, case, true);
        }
        return replacement(c, case, false);
    }
    let k = c.scenario.as_str();
    if k == "either" {
        exercise(c, A, true, true);
    }
    if k == "watch" {
        exercise(c, B, false, true);
    }
    exercise(c, B, k != "decline", !matches!(k, "hidden" | "observer"));
}
use ironsmith::{
    EffectContext, EffectExecutor, decisions::context::ViewCardsContext, effects::DrawCardsEffect,
};
#[derive(Default)]
struct Order {
    preferred: Option<ObjectId>,
    asked: usize,
    seen: Vec<Vec<ObjectId>>,
    opponent_seen: Vec<Vec<ObjectId>>,
}
impl DecisionMaker for Order {
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(id) = self.preferred
            && c.description.contains("replacement effect")
            && c.options.len() > 1
        {
            assert_eq!(c.player, A);
            self.asked += 1;
            return vec![
                c.options
                    .iter()
                    .find(|o| o.legal && o.object_id == Some(id))
                    .expect("chosen replacement source")
                    .index,
            ];
        }
        First.decide_options(g, c)
    }
    fn view_cards(
        &mut self,
        _: &GameState,
        viewer: PlayerId,
        cards: &[ObjectId],
        ctx: &ViewCardsContext,
    ) {
        if ctx.zone == Zone::Library && ctx.public {
            // A public reveal delivers the same batch to every viewer.
            if viewer == A {
                self.seen.push(cards.to_vec());
            } else {
                assert_eq!(viewer, B);
                self.opponent_seen.push(cards.to_vec());
            }
        }
    }
}
fn replacement(c: &Case, k: &str, variant: bool) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let sages = c.name == "Sages of the Anima";
    let mut dm = Order::default();
    let (number, expected, draws) = match k {
        "order" => {
            let other = if sages {
                support_card("Thought Reflection", "thought-reflection")
            } else {
                support_card("Sages of the Anima", "sages-of-the-anima")
            };
            let second = g.create_object_from_definition(&other, A, Zone::Battlefield);
            dm.preferred = Some(if sages == variant { src } else { second });
            (1, if variant { 3 } else { 6 }, 0)
        }
        "phials" | "cumulative" => {
            let d = if c.name.starts_with("Mr. Spock") {
                support_card("Thought Reflection", "thought-reflection")
            } else {
                c.def.clone()
            };
            for _ in 0..if variant { 2 } else { 1 } {
                let x = g.create_object_from_definition(&d, A, Zone::Battlefield);
                g.object_mut(x).unwrap().supertypes.clear();
            }
            let total = if k == "phials" {
                3
            } else if variant {
                8
            } else {
                4
            };
            (1, total, total)
        }
        "put" => (1, if sages { 4 } else { 3 }, if sages { 0 } else { 2 }),
        "short" => (1, 2, 0),
        "mandatory" => (1, 0, 0),
        "repeat" => (2, 6, 0),
        "empty" => (2, 3, 3),
        "double" => (3, 6, 6),
        _ => unreachable!(),
    };
    let d = if k == "mandatory" {
        CardDefinitionBuilder::new(CardId::new(), "Noncreature")
            .card_types(vec![CardType::Artifact])
            .build()
    } else {
        CardDefinitionBuilder::new(CardId::new(), "Creature")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build()
    };
    let size = if k == "short" { 2 } else { 10 };
    for _ in 0..size {
        g.create_object_from_definition(&d, A, Zone::Library);
    }
    if k == "put" {
        let id = g.create_object_from_definition(&d, A, Zone::Library);
        g.move_object_by_effect(id, Zone::Hand).unwrap();
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
        assert_eq!(g.turn_store.turn_history.cards_drawn_by_player(A), 0);
        assert_eq!(g.player(A).unwrap().library.len(), size);
    }
    let draw = g.new_object_id();
    let outcome = DrawCardsEffect::you(number)
        .execute(&mut g, &mut EffectContext::new(draw, A, &mut dm))
        .unwrap();
    for e in outcome.events {
        g.queue_trigger_event(e.provenance(), e);
    }
    ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut TriggerQueue::new())
        .unwrap();
    assert_eq!(g.player(A).unwrap().hand.len(), expected);
    assert_eq!(
        g.turn_store.turn_history.cards_drawn_by_player(A) as usize,
        draws
    );
    assert_eq!(
        g.player(A).unwrap().library.len(),
        size + usize::from(k == "put") - expected
    );
    if k == "order" {
        assert_eq!(dm.asked, 1);
    }
    if sages || k == "order" {
        let batch = if k == "short" { 2 } else { 3 };
        let count = if k == "repeat" || (k == "order" && !variant) {
            2
        } else {
            1
        };
        assert_eq!(dm.seen, dm.opponent_seen);
        assert_eq!(
            dm.seen.iter().map(Vec::len).collect::<Vec<_>>(),
            vec![batch; count]
        );
    }
}
