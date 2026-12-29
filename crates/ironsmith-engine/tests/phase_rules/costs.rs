use Zone::*;
use ironsmith::{
    decision::DecisionMaker,
    decisions::context::{SelectObjectsContext, SelectOptionsContext, TargetsContext},
    *,
};
const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);
const BEAR: &str = "Type: Creature — Bear\nMana cost: {1}{G}\nPower/Toughness: 2/2";
fn game() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
    g.turn.active_player = A;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
    g
}
fn put(g: &mut GameState, p: PlayerId, z: Zone, name: &str, text: &str) -> ObjectId {
    let card =
        ironsmith_compiler_runtime::compile_to_runtime_definition(name, text, false).unwrap();
    g.create_object_from_definition(&card, p, z)
}
fn action(g: &mut GameState, id: ObjectId) -> Option<LegalAction> {
    g.refresh_continuous_state().unwrap();
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|act| {
            matches!(act,LegalAction::CastSpell{spell_id,..} if *spell_id==id)
                || matches!(act,LegalAction::ActivateAbility{source,..} if *source==id)
        })
}
#[derive(Default)]
struct Payer {
    orders: Vec<Vec<String>>,
    prompts: Vec<String>,
}
impl DecisionMaker for Payer {
    fn decide_mana_payment(
        &mut self,
        game: &GameState,
        c: &decisions::context::ManaPaymentContext,
    ) -> mana_payment::ManaPaymentResponse {
        if game
            .battlefield
            .iter()
            .any(|&id| game.current_name(id).as_deref() == Some("Suit"))
            && let Some(&source) = game
                .battlefield
                .iter()
                .find(|&&id| game.current_name(id).as_deref() == Some("Krark-Clan Ironworks"))
        {
            return mana_payment::ManaPaymentResponse::Activate {
                source,
                ability_index: 0,
            };
        }
        mana_payment::ManaPaymentResponse::Confirm {
            plan_id: c.plan.id,
            request_hash: c.plan.request_hash,
        }
    }
    fn decide_distribute(
        &mut self,
        _: &GameState,
        c: &decisions::context::DistributeContext,
    ) -> Vec<(Target, u32)> {
        vec![(c.targets[0].target, c.total)]
    }
    fn decide_counters(
        &mut self,
        _: &GameState,
        c: &decisions::context::CountersContext,
    ) -> Vec<(CounterType, u32)> {
        c.available_counters.clone()
    }
    fn decide_number(&mut self, _: &GameState, c: &decisions::context::NumberContext) -> u32 {
        c.max
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if c.description.contains("next cost") {
            self.orders
                .push(c.options.iter().map(|o| o.description.clone()).collect());
            for verb in ["discard", "sacrifice"] {
                if let Some(o) = c
                    .options
                    .iter()
                    .find(|o| o.legal && o.description.to_lowercase().contains(verb))
                {
                    return vec![o.index];
                }
            }
        }
        c.options
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.index)
            .take(c.min.max(1))
            .collect()
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.prompts.push(c.description.clone());
        c.candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .take(c.max.unwrap_or(1))
            .collect()
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        c.requirements
            .iter()
            .flat_map(|r| {
                r.legal_targets
                    .iter()
                    .rev()
                    .take(r.max_targets.unwrap_or(1))
                    .cloned()
            })
            .collect()
    }
}
fn play(g: &mut GameState, id: ObjectId) -> Payer {
    let act = action(g, id).expect("legal action");
    let mut st = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let mut dm = Payer::default();
    let mut p = game_loop::apply_priority_response_with_dm(
        g,
        &mut q,
        &mut st,
        &PriorityResponse::PriorityAction(act),
        &mut dm,
    )
    .unwrap();
    for _ in 0..32 {
        if st.pending_activation.is_none()
            && st.pending_cast.is_none()
            && st.pending_method_selection.is_none()
        {
            break;
        }
        let decision::GameProgress::NeedsDecisionCtx(ref c) = p else {
            break;
        };
        p = game_loop::apply_decision_context_with_dm(g, &mut q, &mut st, c, &mut dm).unwrap();
    }
    assert!(!g.stack.is_empty());
    game_loop::resolve_stack_entry_with(g, &mut dm)
        .unwrap()
        .expect_complete();
    dm
}
#[test]
fn phase_rules_order_sacrifice_and_discard() {
    let mut g = game();
    put(&mut g, A, Battlefield, "Bear", BEAR);
    put(&mut g, A, Hand, "Hand Bear", BEAR);
    g.players[0].mana_pool.add(ManaSymbol::Black, 3);
    let spell = put(
        &mut g,
        A,
        Hand,
        "Kaervek's Spite",
        "Mana cost: {B}{B}{B}\nType: Instant\nAs an additional cost to cast this spell, sacrifice all permanents you control and discard your hand.\nTarget player loses 5 life.",
    );
    let dm = play(&mut g, spell);
    assert!(
        dm.orders.iter().any(|order| order.len() >= 2),
        "{:?}",
        dm.orders
    );
    assert!(g.players[0].hand.is_empty() && g.battlefield.is_empty());
    assert_eq!(
        g.current_name(g.players[0].graveyard[0]).as_deref(),
        Some("Hand Bear")
    );
    assert_eq!(
        g.current_name(g.players[0].graveyard[1]).as_deref(),
        Some("Bear")
    );
}
#[test]
fn phase_rules_sacrifice_prompt_land() {
    let mut g = game();
    put(&mut g, A, Battlefield, "Swamp", "Type: Basic Land — Swamp");
    put(&mut g, A, Battlefield, "Bear", BEAR);
    let source = put(
        &mut g,
        A,
        Battlefield,
        "Need for Speed",
        "Mana cost: {R}\nType: Enchantment\nSacrifice a land: Target creature gains haste until end of turn.",
    );
    let dm = play(&mut g, source);
    assert!(
        !dm.prompts
            .iter()
            .any(|p| p.contains("creature to sacrifice")),
        "{:?}",
        dm.prompts
    );
}
#[test]
fn phase_rules_mana_activation_adds_required_counter() {
    let mut g = game();
    let source = put(
        &mut g,
        A,
        Battlefield,
        "Tayam, Luminous Enigma",
        "Mana cost: {1}{W}{B}{G}\nType: Legendary Creature — Nightmare Beast\nPower/Toughness: 3/3\nEach other creature you control enters with an additional vigilance counter on it.\n{3}, Remove three counters from among creatures you control: Mill three cards, then return a permanent card with mana value 3 or less from your graveyard to the battlefield.",
    );
    let wall = put(
        &mut g,
        A,
        Battlefield,
        "Wall of Roots",
        "Mana cost: {1}{G}\nType: Creature — Plant Wall\nPower/Toughness: 0/5\nDefender\nPut a -0/-1 counter on this creature: Add {G}. Activate only once each turn.",
    );
    g.players[0].mana_pool.add(ManaSymbol::Colorless, 2);
    g.object_mut(wall)
        .unwrap()
        .counters
        .insert(CounterType::MinusOneMinusOne, 2);
    play(&mut g, source);
    assert!(g.object(wall).unwrap().counters.values().all(|n| *n == 0));
}
#[test]
fn phase_rules_mana_activation_removes_sacrifice_restriction() {
    let mut g = game();
    let host = put(&mut g, A, Battlefield, "Bear", BEAR);
    for _ in 0..2 {
        put(&mut g, B, Battlefield, "Bear", BEAR);
    }
    let suit = put(
        &mut g,
        A,
        Battlefield,
        "Suit",
        "Mana cost: {4}\nType: Artifact — Equipment\nEquipped creature gets +2/+2 and can't be sacrificed.\nEquip {3}",
    );
    assert!(g.attach_object_to_target(suit, object::AttachmentTarget::Object(host)));
    put(&mut g, A, Hand, "Bear", BEAR);
    g.players[0].mana_pool.add(ManaSymbol::Black, 5);
    let spell = put(
        &mut g,
        A,
        Hand,
        "Ruthless Disposal",
        "Mana cost: {4}{B}\nType: Sorcery\nAs an additional cost to cast this spell, discard a card and sacrifice a creature.\nTwo target creatures each get -13/-13 until end of turn.",
    );
    assert!(action(&mut g, spell).is_none());
    put(
        &mut g,
        A,
        Battlefield,
        "Krark-Clan Ironworks",
        "Mana cost: {4}\nType: Artifact\nSacrifice an artifact: Add {C}{C}.",
    );
    play(&mut g, spell);
    assert!(!g.battlefield.contains(&host) && !g.battlefield.contains(&suit));
}
#[test]
fn phase_rules_sacrifice_x_matches_target() {
    let mut g = game();
    let source = put(
        &mut g,
        A,
        Battlefield,
        "Sidisi, Regent of the Mire",
        "Mana cost: {4}{B}\nType: Legendary Creature — Zombie Snake Warlock\nPower/Toughness: 4/4\n{T}, Sacrifice a creature you control with mana value X other than Sidisi: Return target creature card with mana value X plus 1 from your graveyard to the battlefield. Activate only as a sorcery.",
    );
    g.remove_summoning_sickness(source);
    put(&mut g, A, Battlefield, "Bear", BEAR);
    put(&mut g, A, Graveyard, "Bear", BEAR);
    assert!(action(&mut g, source).is_none());
    put(
        &mut g,
        A,
        Graveyard,
        "Large Bear",
        "Mana cost: {2}{G}\nType: Creature — Bear\nPower/Toughness: 3/3",
    );
    play(&mut g, source);
    assert!(
        g.battlefield
            .iter()
            .any(|&id| g.current_name(id).as_deref() == Some("Large Bear"))
    );
}

#[test]
fn phase_rules_casualty_can_precede_return() {
    let mut g = game();
    put(&mut g, A, Battlefield, "Bear", BEAR);
    put(
        &mut g,
        A,
        Battlefield,
        "Maw",
        "Type: Creature — Horror\nPower/Toughness: 4/5\nIf another creature would die, exile it instead.",
    );
    put(
        &mut g,
        A,
        Battlefield,
        "Silverquill, the Disputant",
        "Type: Legendary Creature — Elder Dragon\nPower/Toughness: 4/4\nFlying, vigilance\nEach instant and sorcery spell you cast has casualty 1.",
    );
    let target = put(&mut g, B, Stack, "Other Bear", BEAR);
    g.push_to_stack(game_state::StackEntry::new(target, B));
    g.players[0].mana_pool.add(ManaSymbol::Blue, 2);
    let spell = put(
        &mut g,
        A,
        Hand,
        "Familiar's Ruse",
        "Mana cost: {U}{U}\nType: Instant\nAs an additional cost to cast this spell, return a creature you control to its owner's hand.\nCounter target spell.",
    );
    let dm = play(&mut g, spell);
    assert!(
        dm.orders.first().is_some_and(|order| order.len() == 3),
        "{:?}",
        dm.orders
    );
    assert!(
        g.exile
            .iter()
            .any(|&id| g.current_name(id).as_deref() == Some("Bear"))
    );
}

#[test]
fn phase_rules_cost_metric_survives_spell_effect() {
    let mut g = game();
    put(
        &mut g,
        A,
        Battlefield,
        "Spirit",
        "Type: Creature — Spirit\nPower/Toughness: 1/1",
    );
    let bear = put(&mut g, A, Battlefield, "Bear", BEAR);
    let spell = put(
        &mut g,
        A,
        Hand,
        "Devouring Rage",
        "Mana cost: {4}{R}\nType: Instant — Arcane\nAs an additional cost to cast this spell, you may sacrifice any number of Spirits.\nTarget creature gets +3/+0 until end of turn. For each Spirit sacrificed this way, that creature gets an additional +3/+0 until end of turn.",
    );
    g.players[0].mana_pool.add(ManaSymbol::Red, 5);
    play(&mut g, spell);
    assert_eq!(g.current_power(bear), Some(8));
}
#[test]
fn phase_rules_random_discard_cost_read_on_entry() {
    let mut g = game();
    put(&mut g, A, Hand, "Bear", BEAR);
    let spell = put(
        &mut g,
        A,
        Hand,
        "Sample Bear",
        "Mana cost: {1}\nType: Creature — Bear\nPower/Toughness: 2/2\nAs an additional cost to cast this spell, discard a card at random.\nThis creature enters with a number of +1/+1 counters on it equal to the discarded card's mana value.",
    );
    g.players[0].mana_pool.add(ManaSymbol::Green, 1);
    play(&mut g, spell);
    assert_eq!(g.current_power(g.battlefield[0]), Some(4));
}
