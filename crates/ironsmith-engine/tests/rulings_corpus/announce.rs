//! Announce spells and abilities through the priority loop. Each decision
//! before the price is paid belongs to the actor, without an intervening pass.
use super::*;
use ironsmith::{
    ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, PriorityLoopState,
    PriorityResponse, StackEntry, Step, Subtype, Target, TriggerQueue, compute_legal_actions,
    decision::{GameProgress, SelectFirstDecisionMaker},
    decisions::context::{
        BooleanContext, DecisionContext, SelectObjectsContext, SelectOptionsContext,
        TargetsContext, ViewCardsContext,
    },
    game_loop::{
        CastStage, apply_decision_context_with_dm as answer,
        apply_priority_response_with_dm as respond, resolve_stack_entry_with,
    },
};
fn symbol(p: u8) -> ManaSymbol {
    use ManaSymbol::*;
    match p {
        b'C' => Colorless,
        b'U' => Blue,
        b'R' => Red,
        b'B' => Black,
        b'G' => Green,
        b'W' => White,
        _ => panic!("invalid color"),
    }
}
fn fund(g: &mut GameState, pips: &str) {
    for p in pips.bytes() {
        g.player_mut(A).unwrap().mana_pool.add(symbol(p), 1);
    }
}
fn body(types: Vec<Subtype>) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Subject")
        .card_types(vec![CardType::Creature])
        .subtypes(types)
        .power_toughness(PowerToughness::fixed(3, 3))
        .mana_cost(ManaCost::from_generic(1))
        .build()
}
fn cast(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}
fn abilities(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    compute_legal_actions(g,A).unwrap().into_iter().filter(|a|matches!(a,LegalAction::ActivateAbility{source,..}|LegalAction::ActivateManaAbility{source,..} if *source==id)).collect()
}
fn activate(g: &GameState, id: ObjectId) -> LegalAction {
    abilities(g, id)
        .into_iter()
        .find(|a| matches!(a, LegalAction::ActivateAbility { .. }))
        .expect("ordinary activation")
}

#[derive(Default)]
struct Pay {
    seen: Vec<ObjectId>,
}
impl DecisionMaker for Pay {
    fn view_cards(
        &mut self,
        _: &GameState,
        p: PlayerId,
        cards: &[ObjectId],
        ctx: &ViewCardsContext,
    ) {
        if ctx.public && p == B {
            self.seen.extend_from_slice(cards);
        }
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        SelectFirstDecisionMaker.decide_targets(g, c)
    }
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        SelectFirstDecisionMaker.decide_boolean(g, c)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        SelectFirstDecisionMaker.decide_objects(g, c)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        SelectFirstDecisionMaker.decide_options(g, c)
    }
}
fn perform(g: &mut GameState, a: LegalAction, optional: bool) -> Pay {
    let mut dm = Pay::default();
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let mut progress = respond(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(a),
        &mut dm,
    )
    .unwrap();
    for _ in 0..32 {
        if state.pending_cast.is_none()
            && state.pending_method_selection.is_none()
            && state.pending_activation.is_none()
            && state.pending_mana_ability.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("announcement stalled")
        };
        assert_eq!(ctx.player(), A);
        assert_ne!(g.turn.priority_player, Some(B));
        progress = if state
            .pending_cast
            .as_ref()
            .is_some_and(|p| p.stage == CastStage::ChoosingOptionalCosts)
        {
            let costs = if optional { vec![(0, 1)] } else { vec![] };
            respond(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::OptionalCosts(costs),
                &mut dm,
            )
        } else if matches!(&ctx,DecisionContext::Number(n) if n.is_x_value) {
            respond(g, &mut q, &mut state, &PriorityResponse::XValue(1), &mut dm)
        } else {
            answer(g, &mut q, &mut state, &ctx, &mut dm)
        }
        .unwrap();
    }
    assert!(
        state.pending_cast.is_none()
            && state.pending_method_selection.is_none()
            && state.pending_activation.is_none()
            && state.pending_mana_ability.is_none()
    );
    dm
}
fn announce(g: &mut GameState, id: ObjectId, optional: bool) -> Pay {
    let key = g.object(id).unwrap().stable_id;
    let action = cast(g, id).expect("spell is castable");
    let dm = perform(g, action, optional);
    let spell = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(g.object(spell).unwrap().zone, Zone::Stack);
    assert_eq!(g.stack.last().unwrap().object_id, spell);
    dm
}
fn sacrifice(c: &Case, price: &str, other: &str) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let enemy = g.create_object_from_definition(&body(vec![]), B, Zone::Battlefield);
    fund(&mut g, price);
    assert!(
        cast(&g, id).is_none(),
        "can't sacrifice opponent's creature"
    );
    let mut kinds = vec![CardType::Creature];
    match other {
        "artifact_only" => kinds = vec![CardType::Artifact],
        "artifact" => kinds.push(CardType::Artifact),
        "enchantment" => kinds.push(CardType::Enchantment),
        "land" => kinds.push(CardType::Land),
        "planeswalker" => kinds.push(CardType::Planeswalker),
        "discard" | "CCC" | "CCCC" | "CCCB" => {
            let mut alt = g.clone();
            if other == "discard" {
                alt.create_object_from_definition(&body(vec![]), A, Zone::Hand);
            } else {
                fund(&mut alt, other);
            }
            announce(&mut alt, id, false);
            assert_eq!(
                alt.player(A).unwrap().graveyard.len(),
                usize::from(other == "discard")
            );
            assert!(alt.player(A).unwrap().hand.is_empty());
            assert_eq!(alt.player(A).unwrap().mana_pool.total(), 0);
        }
        _ => {}
    }
    for kind in kinds {
        let mut branch = g.clone();
        let mut donor = body(vec![]);
        donor.card.card_types = vec![kind];
        if kind != CardType::Creature {
            donor.card.power_toughness = None;
        }
        if kind == CardType::Planeswalker {
            // A zero-loyalty permanent would die to the next SBA check.
            donor.card.loyalty = Some(4);
        }
        let victims = [
            branch.create_object_from_definition(&donor, A, Zone::Battlefield),
            branch.create_object_from_definition(&donor, A, Zone::Battlefield),
        ];
        announce(&mut branch, id, false);
        assert_eq!(branch.player(A).unwrap().graveyard.len(), 1);
        assert_eq!(
            victims
                .iter()
                .filter(|x| branch.battlefield.contains(x))
                .count(),
            1
        );
        assert!(branch.battlefield.contains(&enemy));
        assert_eq!(branch.player(A).unwrap().mana_pool.total(), 0);
    }
}
fn party(c: &Case, price: &str) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    g.create_object_from_definition(&body(vec![]), B, Zone::Battlefield);
    g.create_object_from_definition(&body(vec![]), A, Zone::Graveyard);
    fund(&mut g, price.strip_prefix('C').unwrap());
    assert!(cast(&g, id).is_none());
    let member =
        g.create_object_from_definition(&body(vec![Subtype::Wizard]), A, Zone::Battlefield);
    announce(&mut g, id, false);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    assert!(g.battlefield.contains(&member));
    assert_eq!(g.turn.priority_player, Some(A));
}
fn subtype(name: &str) -> Subtype {
    use Subtype::*;
    match name {
        "Wizard" => Wizard,
        "Soldier" => Soldier,
        "Zombie" => Zombie,
        "Beast" => Beast,
        "Cleric" => Cleric,
        "Elf" | "Elve" => Elf,
        "Dragon" => Dragon,
        "Kithkin" => Kithkin,
        "Merfolk" => Merfolk,
        "Goblin" => Goblin,
        "Elemental" => Elemental,
        _ => panic!("unknown subtype"),
    }
}
fn attacker(g: &mut GameState, opponent: ObjectId) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.turn.active_player = B;
    let mut combat = ironsmith::CombatState::default();
    combat.attackers.push(ironsmith::AttackerInfo {
        creature: opponent,
        target: ironsmith::AttackTarget::Player(A),
    });
    g.combat = Some(combat);
}
fn reveal(c: &Case, kind: &str, price: &str, ty: &str) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let enemy = g.create_object_from_definition(&body(vec![]), B, Zone::Battlefield);
    creature(&mut g, "Friendly", 1, 1);
    if c.name == "Dispelling Exhale" {
        let previous = g.create_object_from_definition(&body(vec![]), B, Zone::Stack);
        g.stack.push(StackEntry::new(previous, B));
    } else if c.name == "Osseous Exhale" {
        attacker(&mut g, enemy);
    }
    fund(&mut g, price);
    let shown = g.create_object_from_definition(&body(vec![subtype(ty)]), A, Zone::Hand);
    if kind == "again" {
        g.reveal_hand_this_turn(A);
        assert!(g.hand_revealed_by_effect(A));
    }
    // The client shows card snapshots on the paying spell's stack entry.
    // hand_card_has_active_reveal only covers independent reveal durations.
    let exposed = |g: &GameState| {
        g.hand_card_has_active_reveal(shown)
            || g.stack.iter().any(|entry| {
                entry
                    .tagged_objects
                    .get(&ironsmith::tag::TagKey::from(
                        ironsmith::effects::PUBLIC_REVEALED_TAG,
                    ))
                    .is_some_and(|cards| {
                        cards
                            .iter()
                            .any(|o| o.object_id == shown && o.zone == Zone::Hand && o.owner == A)
                    })
            })
    };
    assert!(!exposed(&g));
    let dm = announce(&mut g, id, true);
    assert!(g.player(A).unwrap().hand.contains(&shown));
    assert!(
        dm.seen.contains(&shown),
        "payment publicly reveals the qualifying card"
    );
    if kind == "duration" {
        assert!(
            exposed(&g),
            "card remains revealed while the spell is on the stack"
        );
        let spell = g.stack.last().unwrap().object_id;
        let source = g.new_object_id();
        g.push_to_stack(StackEntry::ability(
            source,
            B,
            vec![Effect::counter(ChooseSpec::SpecificObject(spell))],
        ));
        resolve_stack_entry_with(&mut g, &mut SelectFirstDecisionMaker)
            .unwrap()
            .expect_complete();
        assert!(!g.stack.iter().any(|entry| entry.object_id == spell));
        assert!(!exposed(&g));
    }
}

fn typed_tap(c: &Case, ty: &str, n: usize) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let enemy = g.create_object_from_definition(&body(vec![subtype(ty)]), B, Zone::Battlefield);
    g.create_object_from_definition(&body(vec![]), A, Zone::Graveyard);
    if c.name == "Catapult Squad" {
        attacker(&mut g, enemy);
    }
    let mut members = vec![id];
    for _ in 1..n {
        members.push(g.create_object_from_definition(
            &body(vec![subtype(ty)]),
            A,
            Zone::Battlefield,
        ));
    }
    for m in &members {
        g.set_summoning_sick(*m);
    }
    g.tap(id);
    assert!(
        abilities(&g, id).is_empty(),
        "tapped member and opponent cannot contribute"
    );
    g.untap(id);
    let action = abilities(&g, id)
        .into_iter()
        .next()
        .expect("fresh members can pay");
    perform(&mut g, action, false);
    assert!(members.iter().all(|m| g.is_tapped(*m)));
    assert!(!g.is_tapped(enemy));
}

fn herald(c: &Case, price: &str, colors: &str) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.remove_summoning_sickness(id);
    fund(&mut g, price);
    let mut donor = body(vec![]);
    donor.card.mana_cost = Some(ManaCost::from_symbols(colors.bytes().map(symbol).collect()));
    let first = g.create_object_from_definition(&donor, A, Zone::Battlefield);
    // Isolate the three-distinct-creatures ruling from the legal
    // multicolor and self-sacrifice cases.
    if c.comment
        .starts_with("To activate the ability, you must sacrifice three different creatures")
    {
        assert!(
            abilities(&g, id).is_empty(),
            "with only two creatures the Herald ability must be unavailable"
        );
    }
    let second = g.create_object_from_definition(&donor, A, Zone::Battlefield);
    let action = activate(&g, id);
    perform(&mut g, action, false);
    for member in [id, first, second] {
        assert!(!g.battlefield.contains(&member));
    }
    assert_eq!(g.player(A).unwrap().graveyard.len(), 3);
    assert_eq!(g.stack.len(), 1);
    assert!(g.stack[0].is_ability);
}
fn pass_both(g: &mut GameState) {
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    g.turn.priority_player = Some(A);
    for player in [A, B] {
        assert_eq!(g.turn.priority_player, Some(player));
        respond(
            g,
            &mut q,
            &mut state,
            &PriorityResponse::PriorityAction(LegalAction::PassPriority),
            &mut SelectFirstDecisionMaker,
        )
        .unwrap();
    }
    assert!(g.stack.is_empty());
    assert_eq!(g.turn.priority_player, Some(A));
}
fn grave(c: &Case, price: &str, renew: bool) {
    let mut g = game();
    let marker = creature(&mut g, "Recipient", 2, 2);
    g.create_object_from_definition(&body(vec![]), B, Zone::Battlefield);
    if c.name == "World Breaker" {
        let land = CardDefinitionBuilder::new(CardId::new(), "Resource")
            .card_types(vec![CardType::Land])
            .build();
        g.create_object_from_definition(&land, A, Zone::Battlefield);
    }
    for _ in 0..5 {
        g.create_object_from_definition(&body(vec![]), A, Zone::Library);
    }
    let card = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let stable = g.object(card).unwrap().stable_id;
    fund(&mut g, price);
    assert!(abilities(&g, card).is_empty());
    g.push_to_stack(StackEntry::ability(marker, A, vec![Effect::discard(1)]));
    pass_both(&mut g);
    let id = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(id).unwrap().zone, Zone::Graveyard);
    assert_eq!(g.turn.priority_player, Some(A));
    let action = activate(&g, id);
    let mut gone = g.clone();
    let outside = gone.move_object_by_effect(id, Zone::Exile).unwrap();
    assert!(abilities(&gone, outside).is_empty());
    if renew {
        let mut busy = g.clone();
        busy.push_to_stack(StackEntry::ability(marker, B, vec![Effect::gain_life(1)]));
        assert!(abilities(&busy, id).is_empty());
    }
    perform(&mut g, action, false);
    assert!(g.stack.last().unwrap().is_ability);
    if renew || c.name.starts_with("Soul of ") {
        let paid = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(g.object(paid).unwrap().zone, Zone::Exile);
    }
}
fn first(c: &Case, price: &str, activation: &str) {
    let mut g = game();
    creature(&mut g, "Resource", 1, 1);
    g.create_object_from_definition(&body(vec![]), A, Zone::Graveyard);
    g.create_object_from_definition(&body(vec![]), B, Zone::Battlefield);
    let hand = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let key = g.object(hand).unwrap().stable_id;
    fund(&mut g, price);
    fund(&mut g, activation);
    announce(&mut g, hand, false);
    pass_both(&mut g);
    let source = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&source));
    assert_eq!(g.turn.priority_player, Some(A));
    let action = abilities(&g, source)
        .into_iter()
        .next()
        .expect("activate before passing priority");
    let mut busy = g.clone();
    busy.push_to_stack(StackEntry::ability(source, B, vec![Effect::gain_life(1)]));
    assert!(!abilities(&busy, source).contains(&action));
    perform(&mut g, action, false);
    if c.name == "Grinning Ignus" {
        assert!(g.stack.is_empty());
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 3);
    } else {
        assert!(g.stack.last().unwrap().is_ability);
    }
}
fn land(c: &Case, price: &str) {
    let mut g = game();
    let source = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let stable = g.object(source).unwrap().stable_id;
    creature(&mut g, "Recipient", 1, 1);
    g.create_object_from_definition(&body(vec![]), B, Zone::Battlefield);
    fund(&mut g, price);
    let action = activate(&g, source);
    let mut control = g.clone();
    control.tap(source);
    assert!(!abilities(&control, source).contains(&action));
    perform(&mut g, action, false);
    let grave = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(grave).unwrap().zone, Zone::Graveyard);
    assert!(g.stack.last().unwrap().is_ability);
}
fn ramos(c: &Case, price: &str) {
    let mut g = game();
    let source = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    assert_eq!(abilities(&g, source).len(), 2);
    g.tap(source);
    let choices = abilities(&g, source);
    assert_eq!(choices.len(), 1);
    perform(&mut g, choices[0].clone(), false);
    assert!(!g.battlefield.contains(&source));
    assert!(g.stack.is_empty());
    assert_eq!(
        g.player(A)
            .unwrap()
            .mana_pool
            .amount(symbol(price.as_bytes()[0])),
        1
    );
}

fn shard(c: &Case, color: &str) {
    for pool in ["CC", "CCC", color, &format!("CCC{color}")] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let mut d = body(vec![]);
        d.card.card_types.push(CardType::Artifact);
        g.create_object_from_definition(&d, A, Zone::Graveyard);
        g.create_object_from_definition(&d, A, Zone::Battlefield);
        fund(&mut g, pool);
        if pool == "CC" {
            assert!(abilities(&g, id).is_empty());
            continue;
        }
        let action = activate(&g, id);
        perform(&mut g, action, false);
        assert!(g.is_tapped(id));
        let spent = pool.len() as u32 - g.player(A).unwrap().mana_pool.total();
        if pool.len() == 4 {
            assert!(matches!(spent, 1 | 3));
        } else {
            assert_eq!(spent, pool.len() as u32);
        }
        assert_eq!(g.stack.len(), 1);
    }
}
fn tapped(c: &Case) {
    use ironsmith::static_abilities::StaticAbilityId::{Hexproof, Indestructible};
    for already in [false, true] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        if already {
            g.tap(id);
        }
        match c.name.as_str() {
            "Drudge Sentinel" => fund(&mut g, "CCC"),
            "Chained Brute" => {
                fund(&mut g, "C");
                creature(&mut g, "Victim", 1, 1);
            }
            "Immersturm Predator" => {
                creature(&mut g, "Victim", 1, 1);
            }
            _ => {
                g.create_object_from_definition(&body(vec![]), A, Zone::Hand);
            }
        }
        let action = activate(&g, id);
        perform(&mut g, action, false);
        assert_eq!(g.is_tapped(id), already);
        resolve_stack_entry_with(&mut g, &mut SelectFirstDecisionMaker)
            .unwrap()
            .expect_complete();
        assert_eq!(g.is_tapped(id), c.name != "Chained Brute");
        if c.name != "Chained Brute" {
            let keyword = if matches!(c.name.as_str(), "Dream Trawler" | "Prognostic Sphinx") {
                Hexproof
            } else {
                Indestructible
            };
            assert!(g.current_has_static_ability_id(id, keyword));
        }
    }
}
fn forest(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let d = CardDefinitionBuilder::new(CardId::new(), "Resource")
        .card_types(vec![CardType::Land])
        .subtypes(vec![Subtype::Forest])
        .build();
    g.create_object_from_definition(&d, B, Zone::Battlefield);
    assert!(abilities(&g, id).is_empty());
    let land = g.create_object_from_definition(&d, A, Zone::Battlefield);
    let key = g.object(land).unwrap().stable_id;
    let action = activate(&g, id);
    perform(&mut g, action, false);
    assert!(g.stack.last().unwrap().is_ability);
    assert!(
        g.player(A)
            .unwrap()
            .hand
            .contains(&g.find_object_by_stable_id(key).unwrap())
    );
}
fn group(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let meria = c.name.starts_with("Meria,");
    let baylen = c.name.starts_with("Baylen,");
    let mut donor = body(vec![]);
    donor.card.card_types.push(CardType::Artifact);
    let mut members = vec![];
    for _ in 0..if baylen { 3 } else { 2 } {
        let x = if meria {
            g.create_object_from_definition(&donor, A, Zone::Battlefield)
        } else {
            g.create_token_object_from_definition(&donor, A, Zone::Battlefield)
        };
        g.set_summoning_sick(x);
        members.push(x);
    }
    g.tap(members[0]);
    assert!(
        !abilities(&g, id)
            .iter()
            .any(|a| matches!(a, LegalAction::ActivateAbility { .. }))
    );
    g.untap(members[0]);
    let action = activate(&g, id);
    perform(&mut g, action, false);
    assert!(members.iter().all(|id| g.is_tapped(*id)));
}
pub(super) fn run(c: &Case) {
    let fields: Vec<_> = c.scenario.split(':').collect();
    match fields.as_slice() {
        ["group"] => group(c),
        ["shard", color] => shard(c, color),
        ["tapped"] => tapped(c),
        ["forest"] => forest(c),
        ["sac", price, kind] => sacrifice(c, price, kind),
        ["party", price] => party(c, price),
        [mode @ ("again" | "duration"), price, ty] => reveal(c, mode, price, ty),
        ["tap", ty, n] => typed_tap(c, ty, n.parse().unwrap()),
        ["herald", price, colors] => herald(c, price, colors),
        ["renew", price] => grave(c, price, true),
        ["grave", price] => grave(c, price, false),
        ["first", price, activation] => first(c, price, activation),
        ["desert", price] => land(c, price),
        ["ramos", price] => ramos(c, price),
        _ => panic!("unknown announcement scenario"),
    }
}
