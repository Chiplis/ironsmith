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
        if let [req] = c.requirements.as_slice()
            && req.min_targets <= 1
        {
            if let Some(t) = req.legal_targets.iter().find(|t| match t {
                Target::Player(p) => *p == B,
                Target::Object(x) => g.object(*x).is_some_and(|o| o.owner == B),
            }) {
                return vec![*t];
            }
        }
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
            let DecisionContext::SelectOptions(opts) = &ctx else {
                panic!("expected optional costs")
            };
            assert_eq!(opts.options.len(), 1);
            assert!(!opts.options[0].repeatable);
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
use ironsmith::{
    EffectContext, EffectExecutor, Supertype,
    effects::CopySpellEffect,
    game_loop::{put_triggers_on_stack_with_dm, try_drain_pending_trigger_events},
};
struct Choice(bool);
impl DecisionMaker for Choice {
    fn decide_boolean(&mut self, _: &GameState, ctx: &BooleanContext) -> bool {
        self.0 && ctx.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if !self.0 && c.min == 0 {
            vec![]
        } else {
            SelectFirstDecisionMaker.decide_objects(g, c)
        }
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if !self.0 && c.description.starts_with("Confirm mana payment") {
            vec![0]
        } else if !self.0 && c.min == 0 {
            vec![]
        } else {
            SelectFirstDecisionMaker.decide_options(g, c)
        }
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        SelectFirstDecisionMaker.decide_targets(g, c)
    }
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Choice(yes))
        .unwrap()
        .expect_complete();
}
fn cohort(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.remove_summoning_sickness(id);
    let ally = body(vec![Subtype::Ally]);
    g.create_object_from_definition(&ally, B, Zone::Battlefield);
    creature(&mut g, "Not an Ally", 3, 3);
    assert!(
        abilities(&g, id).is_empty(),
        "must tap two different Allies you control"
    );
    let other = g.create_object_from_definition(&ally, A, Zone::Battlefield);
    g.set_summoning_sick(other);
    g.set_summoning_sick(id);
    assert!(abilities(&g, id).is_empty());
    g.remove_summoning_sickness(id);
    g.tap(other);
    assert!(abilities(&g, id).is_empty());
    g.untap(other);
    assert!(g.is_summoning_sick(other));
    let action = activate(&g, id);
    perform(&mut g, action, false);
    assert!(g.is_tapped(id) && g.is_tapped(other));
    assert_eq!(g.stack.len(), 1);
}
fn defiler(c: &Case, pip: &str) {
    for accept in [false, true] {
        let mut g = game();
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let rage = super::subject(
            &serde_json::json!({"route":"rage-extractor","faces":["Rage Extractor"]}),
        )
        .remove(0);
        let watcher = g.create_object_from_definition(&rage, A, Zone::Battlefield);
        let cost = ManaCost::from_symbols(vec![symbol(pip.as_bytes()[0]); 2]);
        let d = CardDefinitionBuilder::new(CardId::new(), "Permanent probe")
            .card_types(vec![CardType::Creature])
            .mana_cost(cost.clone())
            .power_toughness(PowerToughness::fixed(1, 1))
            .build();
        let id = g.create_object_from_definition(&d, A, Zone::Hand);
        assert!(
            cast(&g, id).is_none(),
            "paying 4 life cannot cover both colored symbols"
        );
        fund(&mut g, &pip.repeat(2));
        let key = g.object(id).unwrap().stable_id;
        let a = cast(&g, id).unwrap();
        perform(&mut g, a, accept);
        let spell = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.object(spell).unwrap().zone, Zone::Stack);
        assert_eq!(g.object(spell).unwrap().mana_cost_owned().unwrap(), cost);
        assert_eq!(g.player(A).unwrap().life, if accept { 18 } else { 20 });
        assert_eq!(g.player(A).unwrap().mana_pool.total(), u32::from(accept));
        let e = ironsmith::TriggerEvent::new(
            ironsmith::events::SpellCastEvent::from_completed_cast(spell, A, Zone::Hand, &g),
            Default::default(),
        );
        assert!(
            !ironsmith::check_triggers(&g, &e)
                .iter()
                .any(|t| t.source == watcher)
        );
    }
}
// Use the actual zone transition so ETB triggers see the new permanent,
// its prior zone, and the recorded pre-move information.
fn enter(g: &mut GameState, c: &Case, from: Zone) -> (ObjectId, TriggerQueue) {
    let card = g.create_object_from_definition(&c.def, A, from);
    let id = g.move_object_by_effect(card, Zone::Battlefield).unwrap();
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|t| t.source == id);
    (id, q)
}
fn pending(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
}
fn spent(c: &Case, price: &str) {
    for paid in [false, true] {
        let mut g = game();
        for _ in 0..4 {
            g.create_object_from_definition(&body(vec![]), A, Zone::Library);
        }
        let key = if paid {
            let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
            let key = g.object(id).unwrap().stable_id;
            fund(&mut g, price);
            announce(&mut g, id, false);
            resolve(&mut g, false);
            pending(&mut g);
            key
        } else {
            let (id, mut q) = enter(&mut g, c, Zone::Graveyard);
            assert!(!q.entries.is_empty());
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
            g.object(id).unwrap().stable_id
        };
        for _ in 0..5 {
            if g.stack.is_empty() {
                break;
            }
            resolve(&mut g, false);
        }
        let id = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(
            g.object(id).unwrap().zone,
            if paid {
                Zone::Battlefield
            } else {
                Zone::Graveyard
            }
        );
    }
}
fn unless(c: &Case, gone: bool) {
    for (available, pay) in [(false, true), (true, false), (true, true)] {
        let mut g = game();
        let name = c.name.as_str();
        let upkeep = matches!(
            name,
            "Peacekeeper" | "Pendrell Mists" | "Barrow Ghoul" | "Circling Vultures"
        );
        let (id, mut q) = if upkeep {
            let mut id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            if name == "Pendrell Mists" {
                id = creature(&mut g, "Taxed", 2, 2);
            }
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
            q.entries.retain(|e| e.source == id);
            (id, q)
        } else {
            enter(&mut g, c, Zone::Hand)
        };
        assert_eq!(q.entries.len(), 1);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
        assert!(g.battlefield.contains(&id));
        // Provide resources only after the ability has been stacked.
        let mut moved = None;
        let mut money = "";
        if available {
            let land = CardDefinitionBuilder::new(CardId::new(), "Forest")
                .card_types(vec![CardType::Land])
                .supertypes(vec![Supertype::Basic])
                .subtypes(vec![Subtype::Forest])
                .build();
            let critter = body(vec![]);
            match name {
                "Peacekeeper" => money = "CW",
                "Pendrell Mists" => money = "C",
                _ => {
                    let (d, from, to) = match name {
                        "Barrow Ghoul" | "Circling Vultures" => {
                            (&critter, Zone::Graveyard, Zone::Exile)
                        }
                        "Harvest Wurm" => (&land, Zone::Graveyard, Zone::Hand),
                        "Hidden Horror" => (&critter, Zone::Hand, Zone::Graveyard),
                        "Fallow Wurm" => (&land, Zone::Hand, Zone::Graveyard),
                        "Rogue Elephant" => (&land, Zone::Battlefield, Zone::Graveyard),
                        _ => panic!(),
                    };
                    let x = g.create_object_from_definition(d, A, from);
                    moved = Some((g.object(x).unwrap().stable_id, from, to));
                }
            }
            fund(&mut g, money);
        }
        let key = g.object(id).unwrap().stable_id;
        if gone {
            g.move_object_by_effect(id, Zone::Exile).unwrap();
        }
        resolve(&mut g, pay);
        let zone = |key| {
            g.object(g.find_object_by_stable_id(key).unwrap())
                .unwrap()
                .zone
        };
        assert_eq!(
            zone(key),
            if gone {
                Zone::Exile
            } else if available && pay {
                Zone::Battlefield
            } else {
                Zone::Graveyard
            }
        );
        if let Some((key, from, to)) = moved {
            assert_eq!(zone(key), if pay { to } else { from });
        }
        assert_eq!(
            g.player(A).unwrap().mana_pool.total() as usize,
            if pay { 0 } else { money.len() }
        );
    }
}
fn martyr(c: &Case, k: &str, pip: &str) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let d = CardDefinitionBuilder::new(CardId::new(), "Colored witness")
        .mana_cost(ManaCost::from_symbols(vec![symbol(pip.as_bytes()[0])]))
        .card_types(vec![CardType::Instant])
        .build();
    let shown = g.create_object_from_definition(&d, A, Zone::Hand);
    let target = g.create_object_from_definition(
        &body(vec![]),
        B,
        match pip {
            "U" => Zone::Stack,
            "B" => Zone::Graveyard,
            _ => Zone::Battlefield,
        },
    );
    if pip == "U" {
        g.push_to_stack(StackEntry::new(target, B));
    }
    if k == "again" {
        g.reveal_hand_this_turn(A);
        assert!(g.hand_revealed_by_effect(A));
    }
    fund(&mut g, if matches!(pip, "R" | "U") { "CC" } else { "C" });
    let a = activate(&g, id);
    let dm = perform(&mut g, a, false);
    assert!(dm.seen.contains(&shown));
    assert!(!g.battlefield.contains(&id));
    let exposed = |g: &GameState| {
        g.hand_card_has_active_reveal(shown)
            || g.stack.iter().any(|e| {
                e.tagged_objects
                    .get(&ironsmith::tag::TagKey::from(
                        ironsmith::effects::PUBLIC_REVEALED_TAG,
                    ))
                    .is_some_and(|xs| {
                        xs.iter().any(|o| {
                            o.object_id == shown && g.player(A).unwrap().hand.contains(&o.object_id)
                        })
                    })
            })
    };
    assert_eq!(g.stack.last().unwrap().x_value, Some(1));
    if k == "expose" {
        assert!(exposed(&g));
    }
    if k == "leave" {
        g.move_object_by_effect(shown, Zone::Exile).unwrap();
        assert!(!exposed(&g));
        assert_eq!(g.stack.last().unwrap().x_value, Some(1));
    }
    resolve(&mut g, false);
    if k == "expose" {
        assert!(!exposed(&g));
    }
    match pip {
        "W" => assert_eq!(g.player(A).unwrap().life, 23),
        "G" => assert_eq!(g.current_power(target), Some(4)),
        "R" => assert_eq!(g.damage_on(target), 1),
        "B" => assert!(g.player(B).unwrap().graveyard.is_empty()),
        "U" => assert!(g.stack.is_empty()),
        _ => panic!(),
    }
}
fn dragon(c: &Case, kind: &str, price: &str) {
    let branches: &[(bool, bool, bool)] = match kind {
        "control" => &[(false, true, false), (false, true, true)],
        "copy" => &[(false, true, false), (true, false, false)],
        "once" => &[
            (false, false, false),
            (true, false, false),
            (true, true, false),
        ],
        _ => panic!(),
    };
    for &(show, control, sac) in branches {
        let mut g = game();
        let name = c.name.as_str();
        let dragon = body(vec![Subtype::Dragon]);
        let mut d = c.def.clone();
        if sac {
            d.additional_cost = ironsmith::TotalCost::from_cost(ironsmith::costs::Cost::sacrifice(
                ironsmith::ObjectFilter::creature(),
            ));
        }
        let id = g.create_object_from_definition(&d, A, Zone::Hand);
        let enemy = g.create_object_from_definition(
            &body(vec![]),
            B,
            if name == "Silumgar's Scorn" {
                Zone::Stack
            } else {
                Zone::Battlefield
            },
        );
        if name == "Silumgar's Scorn" {
            g.push_to_stack(StackEntry::new(enemy, B));
            g.player_mut(B)
                .unwrap()
                .mana_pool
                .add(ManaSymbol::Colorless, 1);
        }
        if name == "Orator of Ojutai" {
            g.create_object_from_definition(&body(vec![]), A, Zone::Library);
        }
        let helper =
            control.then(|| g.create_object_from_definition(&dragon, A, Zone::Battlefield));
        let cards: Vec<_> = (0..2)
            .map(|_| g.create_object_from_definition(&dragon, A, Zone::Hand))
            .collect();
        fund(&mut g, price);
        let dm = announce(&mut g, id, show);
        assert_eq!(
            cards.iter().filter(|card| dm.seen.contains(card)).count(),
            usize::from(show)
        );
        if let Some(x) = helper {
            assert_eq!(g.battlefield.contains(&x), !sac);
            if !sac {
                g.move_object_by_effect(x, Zone::Exile).unwrap();
            }
        }
        let orig = g.stack.last().unwrap().object_id;
        let copy = kind == "copy";
        if copy {
            let mut ctx = EffectContext::new_default(g.new_object_id(), A);
            CopySpellEffect::single(ChooseSpec::SpecificObject(orig))
                .execute(&mut g, &mut ctx)
                .unwrap();
            assert_ne!(g.stack.last().unwrap().object_id, orig);
        }
        let bonus = show || (!copy && control && !sac);
        if name == "Dragonlord's Prerogative" {
            let spell = g.stack.last().unwrap().object_id;
            let source = g.new_object_id();
            g.push_to_stack(StackEntry::ability(
                source,
                B,
                vec![Effect::counter(ChooseSpec::SpecificObject(spell))],
            ));
            resolve(&mut g, false);
            assert_eq!(g.stack.iter().any(|e| e.object_id == spell), bonus);
            continue;
        }
        resolve(&mut g, true);
        match name {
            "Draconic Roar" => {
                assert_eq!(g.damage_on(enemy), 3);
                assert_eq!(g.player(B).unwrap().life, if bonus { 17 } else { 20 });
            }
            "Foul-Tongue Invocation" => {
                assert!(!g.battlefield.contains(&enemy));
                assert_eq!(g.player(A).unwrap().life, if bonus { 24 } else { 20 });
            }
            "Silumgar's Scorn" => {
                assert_eq!(g.stack.iter().any(|e| e.object_id == enemy), !bonus);
                assert_eq!(g.player(B).unwrap().mana_pool.total(), u32::from(bonus));
            }
            "Scaleguard Sentinels" => {
                let x = g.battlefield.iter().copied().find(|&x| x != enemy).unwrap();
                assert_eq!(
                    g.counter_count(x, CounterType::PlusOnePlusOne),
                    u32::from(bonus)
                );
            }
            "Orator of Ojutai" => {
                let count = g.stack.len();
                pending(&mut g);
                if g.stack.len() > count {
                    resolve(&mut g, true);
                }
                assert_eq!(g.player(A).unwrap().hand.len(), 2 + usize::from(bonus));
            }
            _ => panic!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    let (k, p) = c.scenario.split_once(':').unwrap_or((&c.scenario, ""));
    match k {
        "self" => sacrifice_self(c, p),
        "sacrifice" => sacrifice(c, p),
        "cohort" => cohort(c),
        "unless" | "gone" => unless(c, k == "gone"),
        "spent" => spent(c, p),
        "again" | "leave" | "expose" => martyr(c, k, p),
        "defiler" => defiler(c, p),
        "control" | "once" | "copy" => dragon(c, k, p),
        _ => panic!(),
    }
}
fn sacrifice_self(c: &Case, price: &str) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let key = g.object(id).unwrap().stable_id;
    g.remove_summoning_sickness(id);
    fund(&mut g, price);
    let name = c.name.as_str();
    match name {
        "General Kudro of Drannith" => {
            let target = CardDefinitionBuilder::new(CardId::new(), "Target")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(5, 5))
                .build();
            g.create_object_from_definition(&target, B, Zone::Battlefield);
            assert!(abilities(&g, id).is_empty());
            g.create_object_from_definition(&body(vec![Subtype::Human]), A, Zone::Battlefield);
        }
        "Goblin Trashmaster" => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Target")
                .card_types(vec![CardType::Artifact])
                .build();
            g.create_object_from_definition(&d, B, Zone::Battlefield);
        }
        _ => {}
    }
    for who in [A, B] {
        g.create_object_from_definition(&body(vec![]), who, Zone::Library);
    }
    let a = activate(&g, id);
    perform(&mut g, a, false);
    let in_grave = |g: &GameState| {
        g.object(g.find_object_by_stable_id(key).unwrap())
            .unwrap()
            .zone
            == Zone::Graveyard
    };
    assert!(in_grave(&g));
    assert!(!g.stack.is_empty());
    if matches!(
        name,
        "Deranged Outcast" | "Skirsdag Flayer" | "Extruder" | "Seal of Primordium"
    ) {
        assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(id)]);
    }
    resolve(&mut g, true);
    assert!(in_grave(&g));
    match name {
        "Magmaw" => assert_eq!(g.player(B).unwrap().life, 19),
        "Bosh, Iron Golem" => assert_eq!(g.player(B).unwrap().life, 12),
        "Titan Hunter" => assert_eq!(g.player(A).unwrap().life, 24),
        "Krav, the Unredeemed" => {
            assert_eq!(g.player(B).unwrap().life, 21);
            assert_eq!(g.player(B).unwrap().hand.len(), 1);
            assert_eq!(
                g.counter_count(
                    g.find_object_by_stable_id(key).unwrap(),
                    CounterType::PlusOnePlusOne
                ),
                0
            );
        }
        "Bloodflow Connoisseur" => assert_eq!(
            g.counter_count(
                g.find_object_by_stable_id(key).unwrap(),
                CounterType::PlusOnePlusOne
            ),
            0
        ),
        _ => {}
    }
}
fn sacrifice(c: &Case, price: &str) {
    let mut g = game();
    let spell = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let enemy = g.create_object_from_definition(&body(vec![]), B, Zone::Battlefield);
    let discard = c.name == "Ruthless Disposal";
    if discard {
        g.create_object_from_definition(&body(vec![]), B, Zone::Battlefield);
    }
    fund(&mut g, price);
    let count = if c.name == "Bankrupt in Blood" { 2 } else { 1 };
    let donor = CardDefinitionBuilder::new(CardId::new(), "Green donor")
        .card_types(vec![CardType::Creature])
        .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Green]))
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    if c.name == "Natural Order" {
        creature(&mut g, "Colorless", 2, 2);
    }
    assert!(cast(&g, spell).is_none());
    if discard {
        let mut branch = g.clone();
        branch.create_object_from_definition(&donor, A, Zone::Battlefield);
        assert!(cast(&branch, spell).is_none());
        for _ in 0..2 {
            g.create_object_from_definition(&donor, A, Zone::Hand);
        }
        assert!(cast(&g, spell).is_none());
    }
    if c.name == "Bone Shards" {
        let mut branch = g.clone();
        branch.create_object_from_definition(&donor, A, Zone::Hand);
        announce(&mut branch, spell, false);
        assert!(branch.player(A).unwrap().hand.is_empty());
        assert_eq!(branch.player(A).unwrap().graveyard.len(), 1);
    }
    let mut victims = vec![];
    for n in 0..=count {
        if n < count {
            assert!(cast(&g, spell).is_none());
        }
        victims.push(g.create_object_from_definition(&donor, A, Zone::Battlefield));
    }
    announce(&mut g, spell, false);
    assert_eq!(
        victims.iter().filter(|x| g.battlefield.contains(x)).count(),
        1
    );
    assert_eq!(
        g.player(A).unwrap().graveyard.len(),
        count + usize::from(discard)
    );
    assert_eq!(g.player(A).unwrap().hand.len(), usize::from(discard));
    assert!(g.battlefield.contains(&enemy));
}
