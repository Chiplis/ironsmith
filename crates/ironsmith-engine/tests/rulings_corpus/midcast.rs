//! Exercise the priority loop from announcement through complete payment.
//! A pending method, target, optional cost or payment can prompt its controller,
//! but cannot offer either player priority to interfere.
use super::myriad::fund;
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerInfo, CastingMethod, ChooseSpec, CombatState,
    DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, ObjectFilter, PriorityLoopState,
    PriorityResponse, StackEntry, StaticAbility, Step, Subtype, Supertype, Target, TotalCost,
    TriggerQueue,
    ability::ActivatedAbilityRuntimeExt,
    costs::Cost,
    decision::{GameProgress, SelectFirstDecisionMaker},
    decisions::context::{
        BooleanContext, DecisionContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        CastStage, apply_decision_context_with_dm as answer,
        apply_priority_response_with_dm as respond, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const BF: Zone = Zone::Battlefield;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn actions(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g,A).unwrap().into_iter().filter(|a|matches!(a,
        LegalAction::CastSpell{spell_id,..}|LegalAction::ActivateAbility{source:spell_id,..} if *spell_id==id)).collect()
}
fn play(g: &mut GameState, action: LegalAction, kick: bool) -> TriggerQueue {
    assert_eq!(g.turn.priority_player, Some(A));
    let mut q = TriggerQueue::new();
    let mut state = PriorityLoopState::new(g.players_in_game());
    let dm = &mut Drive(true);
    let mut p = respond(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(action.clone()),
        dm,
    )
    .unwrap();
    for _ in 0..32 {
        if state.pending_cast.is_none()
            && state.pending_activation.is_none()
            && state.pending_method_selection.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = p else {
            panic!("incomplete payment")
        };
        assert!(
            !matches!(ctx, DecisionContext::Priority(_)),
            "priority during payment"
        );
        assert_eq!(
            ctx.player(),
            A,
            "only the announcing player makes payment choices"
        );
        assert_ne!(
            g.turn.priority_player,
            Some(B),
            "opponent priority before payment is complete"
        );
        p = if let Some(methods) = &state.pending_method_selection {
            let LegalAction::CastSpell { casting_method, .. } = &action else {
                panic!("method for activation")
            };
            let i = methods
                .available_methods
                .iter()
                .position(|m| m.method == *casting_method)
                .unwrap();
            respond(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::CastingMethodChoice(i),
                dm,
            )
        } else if state
            .pending_cast
            .as_ref()
            .is_some_and(|p| p.stage == CastStage::ChoosingOptionalCosts)
        {
            let payment = if kick { vec![(0, 1)] } else { vec![] };
            respond(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::OptionalCosts(payment),
                dm,
            )
        } else if matches!(&ctx,DecisionContext::Number(n) if n.is_x_value) {
            respond(g, &mut q, &mut state, &PriorityResponse::XValue(1), dm)
        } else {
            answer(g, &mut q, &mut state, &ctx, dm)
        }
        .unwrap();
    }
    assert!(
        state.pending_cast.is_none()
            && state.pending_activation.is_none()
            && state.pending_method_selection.is_none()
    );
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    assert!(
        !g.stack.is_empty(),
        "spell or activated ability must be committed"
    );
    assert_eq!(g.stack.last().unwrap().controller, A);
    // Continue on a clone so the caller can inspect the completed announcement.
    let mut h = g.clone();
    let mut post = TriggerQueue::new();
    let mut state = PriorityLoopState::new(h.players_in_game());
    let reply = h.create_object_from_definition(&instant("Reply", 0), B, Zone::Hand);
    // The global tax in the plotted fixture also taxes the response.
    h.player_mut(B)
        .unwrap()
        .mana_pool
        .add(ManaSymbol::Colorless, 1);
    h.turn.priority_player = Some(A);
    respond(
        &mut h,
        &mut post,
        &mut state,
        &PriorityResponse::PriorityAction(LegalAction::PassPriority),
        dm,
    )
    .unwrap();
    assert_eq!(h.turn.priority_player, Some(B));
    assert!(
        ironsmith::compute_legal_actions(&h, B)
            .unwrap()
            .iter()
            .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==reply))
    );
    q
}
struct Drive(bool);
impl DecisionMaker for Drive {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|a| a.legal)
            .take(if self.0 { c.min.max(1) } else { c.min })
            .map(|o| o.id)
            .collect()
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        c.options
            .iter()
            .filter(|a| a.legal)
            .take(if self.0 { c.min.max(1) } else { c.min })
            .map(|o| o.index)
            .collect()
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        c.requirements
            .iter()
            .flat_map(|r| {
                let mut ts = r.legal_targets.clone();
                ts.sort_by_key(|t| match t {
                    Target::Object(x) if g.current_controller(*x) == Some(B) => 0,
                    Target::Player(p) if *p == B => 1,
                    _ => 2,
                });
                ts.into_iter().take(r.min_targets.max(1))
            })
            .collect()
    }
}
fn instant(name: &str, n: u32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::from_generic(n))
        .with_spell_effect(vec![Effect::gain_life(2)])
        .build()
}
fn beast(name: &str) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Creature])
        .mana_cost(ManaCost::from_generic(1))
        .power_toughness(PowerToughness::fixed(1, 3))
}
fn put(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Drive(yes))
        .unwrap()
        .expect_complete();
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut Drive(true)).unwrap();
}
fn cast(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    actions(g, x)
        .into_iter()
        .find(|a| matches!(a, LegalAction::CastSpell { .. }))
}
fn activate(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    actions(g, x)
        .into_iter()
        .filter(|a| matches!(a, LegalAction::ActivateAbility { .. }))
        .last()
}
fn start(g: &mut GameState, x: ObjectId, kick: bool) -> ObjectId {
    let action = cast(g, x).expect("spell payable");
    let key = g.object(x).unwrap().stable_id;
    play(g, action, kick);
    let id = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(g.object(id).unwrap().zone, Zone::Stack);
    assert!(g.stack.iter().any(|e| e.object_id == id && !e.is_ability));
    id
}
fn activate_now(g: &mut GameState, x: ObjectId) {
    let a = activate(g, x).expect("ability payable");
    play(g, a, false);
    assert!(g.stack.last().unwrap().is_ability);
}
fn pay(g: &mut GameState, d: &CardDefinition, mut discount: u32) {
    for pip in d.card.mana_cost.as_ref().unwrap().pips() {
        let (m, n) = match pip[0] {
            ManaSymbol::Generic(x) => {
                let n = u32::from(x);
                let sub = discount.min(n);
                discount -= sub;
                (ManaSymbol::Colorless, n - sub)
            }
            m => (m, 1),
        };
        g.player_mut(A).unwrap().mana_pool.add(m, n);
    }
    assert_eq!(discount, 0);
}
fn empty(g: &GameState) {
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
}
fn attacking(g: &mut GameState, x: ObjectId, p: PlayerId) {
    let combat = g.combat.get_or_insert_with(CombatState::default);
    combat.attackers.push(AttackerInfo {
        creature: x,
        target: AttackTarget::Player(p),
    });
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
}
fn discount(c: &Case) {
    let mut g = game();
    let n = match c.id {
        7659 | 62149 | 66008 => 3,
        18091 | 18117 | 29370 | 46410 | 66636 | 75718 => 2,
        _ => 1,
    };
    let d = match c.id {
        24998 | 60547 => CardDefinitionBuilder::new(CardId::new(), "Gear")
            .card_types(vec![CardType::Artifact])
            .subtypes(vec![Subtype::Equipment])
            .mana_cost(ManaCost::from_generic(3))
            .build(),
        27064 => instant("Discounted", 3),
        _ => c.def.clone(),
    };
    if matches!(c.id, 29370 | 62149 | 66008 | 18117 | 18123 | 7659) {
        g.create_object_from_definition(&beast("Target").build(), B, BF);
    }
    if matches!(c.id, 75719 | 39540 | 7659) {
        let incoming = if c.id == 7659 {
            CardDefinitionBuilder::new(CardId::new(), "Targeted")
                .card_types(vec![CardType::Instant])
                .with_spell_effect(vec![Effect::tap(ChooseSpec::target(ChooseSpec::Object(
                    ObjectFilter::creature(),
                )))])
                .build()
        } else {
            instant("Incoming", 1)
        };
        let ts = if c.id == 7659 {
            vec![Target::Object(g.battlefield[0])]
        } else {
            vec![]
        };
        let other = g.create_object_from_definition(&incoming, B, Zone::Stack);
        g.push_to_stack(StackEntry::new(other, B).with_targets(ts));
    }
    let x = put(&mut g, &d, Zone::Hand);
    pay(&mut g, &d, n);
    assert!(
        cast(&g, x).is_none(),
        "printed cost is one reduction out of reach"
    );
    let mut b = beast("Cost witness").power_toughness(PowerToughness::fixed(1, 1));
    b = match c.id {
        338 | 25319 | 75718 | 75719 => b.subtypes(vec![Subtype::Wizard]),
        7659 => b.power_toughness(PowerToughness::fixed(4, 4)),
        8642 => b.card_types(vec![CardType::Enchantment]),
        9247 => b
            .card_types(vec![CardType::Land])
            .subtypes(vec![Subtype::Desert]),
        10331 | 20637 | 21832 | 26093 | 41900 | 66620 => b.card_types(vec![CardType::Artifact]),
        15647 => b.mana_cost(ManaCost::from_symbols(vec![ManaSymbol::White])),
        18091 | 19297 => b.subtypes(vec![Subtype::Dragon]),
        18117 => b.card_types(vec![
            CardType::Enchantment,
            CardType::Artifact,
            CardType::Creature,
            CardType::Land,
        ]),
        18123 => b.mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Black])),
        25431 => b.card_types(vec![CardType::Land]),
        29370 | 67110 | 75461 => b.flying(),
        39540 => b.subtypes(vec![Subtype::Pirate]),
        46410 => {
            creature(&mut g, "Nonhuman", 1, 2);
            b.subtypes(vec![Subtype::Human])
        }
        62149 => b.subtypes(vec![Subtype::Giant]),
        64053 => b.subtypes(vec![Subtype::Elemental]),
        66008 => b.menace(),
        66663 => b.subtypes(vec![Subtype::Knight]),
        67121 => b.card_types(vec![CardType::Instant]),
        _ => b,
    };
    let owner = if matches!(c.id, 10331 | 50136 | 57666) {
        B
    } else {
        A
    };
    let z = if matches!(c.id, 18117 | 26578 | 66620 | 66636 | 67121) {
        Zone::Graveyard
    } else {
        BF
    };
    let witness = if matches!(c.id, 24998 | 60547) {
        put(&mut g, &c.def, BF)
    } else {
        g.create_object_from_definition(&b.build(), owner, z)
    };
    match c.id {
        20236 => attacking(&mut g, witness, B),
        57666 => {
            attacking(&mut g, witness, A);
            g.turn.active_player = B;
        }
        27064 => {
            let eq = put(&mut g, &c.def, BF);
            assert!(g.attach_object_to_target(eq, AttachmentTarget::Object(witness)));
        }
        29765 | 39915 => {
            g.add_counters(witness, PLUS, 1).unwrap();
        }
        _ => {}
    }
    let id = start(&mut g, x, false);
    empty(&g);
    g.move_object_by_effect(witness, Zone::Exile).unwrap();
    assert_eq!(g.object(id).unwrap().zone, Zone::Stack);
    empty(&g);
}
fn lands(g: &mut GameState, n: usize, snow: bool) {
    for i in 0..n {
        let mut b = CardDefinitionBuilder::new(CardId::new(), format!("Land {i}"))
            .card_types(vec![CardType::Land]);
        if snow {
            b = b.supertypes(vec![Supertype::Snow]);
        }
        put(g, &b.build(), BF);
    }
}
fn casting(c: &Case) {
    if c.id == 50848 {
        for flashback in [false, true] {
            let mut g = game();
            let other = g.create_object_from_definition(&c.def, B, Zone::Hand);
            g.player_mut(B).unwrap().mana_pool.white = 1;
            let d = if flashback {
                CardDefinitionBuilder::new(CardId::new(), "Flashback")
                    .card_types(vec![CardType::Instant])
                    .mana_cost(ManaCost::from_generic(2))
                    .flashback(ManaCost::from_generic(1))
                    .with_spell_effect(vec![Effect::gain_life(1)])
                    .build()
            } else {
                put(&mut g, &beast("Fuel").build(), Zone::Graveyard);
                CardDefinitionBuilder::new(CardId::new(), "Exile cost")
                    .card_types(vec![CardType::Instant])
                    .mana_cost(ManaCost::from_generic(1))
                    .additional_cost(TotalCost::from_cost(Cost::exile_from_graveyard(1, None)))
                    .with_spell_effect(vec![Effect::gain_life(1)])
                    .build()
            };
            let x = put(
                &mut g,
                &d,
                if flashback {
                    Zone::Graveyard
                } else {
                    Zone::Hand
                },
            );
            let available = |g: &mut GameState| {
                g.turn.priority_player = Some(B);
                let yes = ironsmith::compute_legal_actions(g, B)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==other));
                g.turn.priority_player = Some(A);
                yes
            };
            assert!(available(&mut g));
            fund(&mut g, "1");
            start(&mut g, x, false);
            assert!(!available(&mut g));
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().life, 21);
        }
        return;
    }
    let mut g = game();
    let body = beast("Fodder").build();
    let d = if matches!(c.id, 54332 | 47331) {
        beast("Returned").subtypes(vec![Subtype::Dragon]).build()
    } else {
        c.def.clone()
    };
    let zone = if matches!(c.id, 54332 | 47331) {
        Zone::Graveyard
    } else {
        Zone::Hand
    };
    let x = put(&mut g, &d, zone);
    let key = g.object(x).unwrap().stable_id;
    if matches!(c.id, 23188 | 16895 | 19934) {
        g.create_object_from_definition(&body, B, BF);
    }
    if c.id == 62283 {
        fund(&mut g, "1w");
    } else {
        pay(&mut g, &d, 0);
    }
    match c.id {
        54332 | 47331 => {
            assert!(cast(&g, x).is_none());
            let src = put(&mut g, &c.def, BF);
            if c.id == 47331 {
                g.remove_summoning_sickness(src);
                activate_now(&mut g, src);
                resolve(&mut g, true);
                g.turn.priority_player = Some(A);
                for _ in 0..3 {
                    put(&mut g, &body, Zone::Graveyard);
                }
            }
        }
        13349 | 62283 | 23188 | 55373 => {
            let n = match c.id {
                23188 => 3,
                55373 => 4,
                _ => 1,
            };
            for _ in 0..n {
                put(&mut g, &body, Zone::Graveyard);
            }
        }
        16895 => lands(&mut g, 1, false),
        13403 | 53304 | 19934 => {
            put(&mut g, &body, BF);
            if c.id == 53304 {
                put(&mut g, &body, Zone::Graveyard);
            }
        }
        _ => unreachable!(),
    }
    let id = start(&mut g, x, c.id == 55373);
    assert_eq!(g.object(id).unwrap().stable_id, key);
    empty(&g);
    let a = g.player(A).unwrap();
    match c.id {
        13403 | 53304 | 19934 => {
            assert_eq!(a.graveyard.len(), if c.id == 53304 { 2 } else { 1 });
            assert!(
                g.battlefield
                    .iter()
                    .all(|&x| g.current_controller(x) != Some(A))
            );
        }
        16895 => assert_eq!(a.hand.len(), 1),
        _ => {
            assert!(a.graveyard.is_empty());
            assert_eq!(
                g.exile.len(),
                match c.id {
                    54332 => 0,
                    23188 | 47331 => 3,
                    55373 => 4,
                    _ => 1,
                }
            );
        }
    }
}
fn activate_case(c: &Case, n: usize) {
    let mut g = game();
    let zone = if matches!(c.id, 15936 | 55228) {
        Zone::Graveyard
    } else {
        BF
    };
    let x = put(
        &mut g,
        if c.id == 19563 || c.id == 3424 {
            &c.faces[1]
        } else {
            &c.def
        },
        zone,
    );
    g.remove_summoning_sickness(x);
    let d = beast("Paid").build();
    let mut helper = None;
    let price = match c.id {
        3424 | 50943 => {
            put(&mut g, &d, BF);
            if c.id == 3424 { "" } else { "2" }
        }
        3735 => {
            helper = Some(put(
                &mut g,
                &beast("Knight").subtypes(vec![Subtype::Knight]).build(),
                BF,
            ));
            g.create_object_from_definition(&d, B, BF);
            "b"
        }
        7740 | 10432 => {
            let cost = if c.id == 7740 { "3" } else { "1w" };
            fund(&mut g, cost);
            assert!(activate(&g, x).is_none());
            helper = Some(put(
                &mut g,
                &beast("Enabler")
                    .power_toughness(PowerToughness::fixed(4, 4))
                    .flying()
                    .build(),
                BF,
            ));
            g.create_object_from_definition(&d, B, BF);
            ""
        }
        15936 => {
            for _ in 0..3 {
                put(
                    &mut g,
                    &beast("Vampire").subtypes(vec![Subtype::Vampire]).build(),
                    BF,
                );
            }
            ""
        }
        18413 | 19563 | 28817 | 30087 | 39168 | 72337 => {
            for _ in 0..if c.id == 28817 { 2 } else { 1 } {
                put(&mut g, &d, Zone::Graveyard);
            }
            match c.id {
                18413 => "1b",
                19563 => "2b",
                28817 => "r",
                30087 => "2u",
                39168 => "2g",
                _ => "1",
            }
        }
        29697 => {
            for _ in 0..n {
                let i = put(&mut g, &d, BF);
                g.tap(i);
            }
            match n {
                1 => "w",
                2 => "ww",
                _ => "wwwww",
            }
        }
        32110 => {
            lands(&mut g, 3, true);
            ""
        }
        42199 => {
            lands(&mut g, 1, false);
            "rg"
        }
        53566 => {
            let y = put(&mut g, &d, BF);
            g.add_counters(y, PLUS, 1).unwrap();
            helper = Some(y);
            "b"
        }
        55228 => "5r",
        64361 => {
            fund(&mut g, "9");
            assert!(activate(&g, x).is_none());
            lands(&mut g, 1, false);
            ""
        }
        73577 => {
            g.create_object_from_definition(&d, B, Zone::Exile);
            "1g"
        }
        _ => unreachable!(),
    };
    fund(&mut g, price);
    if c.id == 3735 && activate(&g, x).is_none() {
        let mut h = g.clone();
        creature(&mut h, "Zero power control", 0, 3);
        panic!(
            "Aryel lacks X=1 action; offered with X=0 target: {}",
            activate(&h, x).is_some()
        );
    }
    activate_now(&mut g, x);
    empty(&g);
    let a = g.player(A).unwrap();
    match c.id {
        3424 | 50943 | 64361 => assert_eq!(a.graveyard.len(), 1),
        3735 => assert!(g.is_tapped(helper.unwrap())),
        7740 | 10432 => {
            assert!(g.is_tapped(x));
            g.move_object_by_effect(helper.unwrap(), Zone::Graveyard)
                .unwrap();
            assert_eq!(g.stack.len(), 1);
        }
        15936 => assert_eq!(g.battlefield.iter().filter(|&&x| g.is_tapped(x)).count(), 3),
        18413 | 19563 | 28817 | 30087 | 39168 | 55228 | 72337 => {
            assert!(a.graveyard.is_empty());
            assert_eq!(g.exile.len(), if c.id == 28817 { 2 } else { 1 });
        }
        29697 => {
            assert!(g.is_tapped(x));
            assert!(g.battlefield.iter().all(|&id| id == x || !g.is_tapped(id)));
        }
        32110 | 42199 => assert_eq!(a.hand.len(), if c.id == 32110 { 3 } else { 1 }),
        53566 => assert_eq!(g.counter_count(helper.unwrap(), PLUS), 0),
        73577 => {
            assert!(g.exile.is_empty());
            assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
        }
        _ => unreachable!(),
    }
}
fn untap(c: &Case) {
    for lethal in [false, true] {
        let mut g = game();
        let x = put(&mut g, &c.def, BF);
        let key = g.object(x).unwrap().stable_id;
        g.tap(x);
        let t = g.calculated_toughness(x).unwrap() as u32;
        let minus = CounterType::MinusOneMinusOne;
        if lethal {
            g.add_counters(x, minus, t - 1).unwrap();
        }
        activate_now(&mut g, x);
        assert_eq!(g.stack.len(), 1);
        if g.battlefield.contains(&x) {
            assert!(g.is_tapped(x));
            assert_eq!(g.counter_count(x, minus), if lethal { t } else { 1 });
        }
        ironsmith::apply_state_based_actions(&mut g).unwrap();
        if lethal {
            assert!(
                g.player(A)
                    .unwrap()
                    .graveyard
                    .contains(&g.find_object_by_stable_id(key).unwrap())
            );
            assert!(activate(&g, x).is_none());
        } else {
            assert!(g.is_tapped(x));
            resolve(&mut g, true);
            assert!(!g.is_tapped(x));
        }
    }
}
fn flash(c: &Case) {
    let mut g = game();
    let d = match c.id {
        58575 => beast("Artifact")
            .card_types(vec![CardType::Artifact, CardType::Creature])
            .build(),
        76785 => beast("Big").mana_cost(ManaCost::from_generic(7)).build(),
        _ => c.def.clone(),
    };
    let x = put(&mut g, &d, Zone::Hand);
    let key = g.object(x).unwrap().stable_id;
    let foe = g.create_object_from_definition(&beast("Other").build(), B, BF);
    if c.id != 76785 {
        g.turn.active_player = B;
    }
    pay(&mut g, &d, 0);
    if c.id != 76785 {
        assert!(cast(&g, x).is_none());
    }
    let src = match c.id {
        13926 => put(
            &mut g,
            &beast("Fish").subtypes(vec![Subtype::Merfolk]).build(),
            BF,
        ),
        31776 => put(
            &mut g,
            &beast("Green")
                .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Green]))
                .build(),
            BF,
        ),
        34521 => put(
            &mut g,
            &beast("Legend")
                .supertypes(vec![Supertype::Legendary])
                .build(),
            BF,
        ),
        44074 => put(&mut g, &beast("Flash").flash().build(), BF),
        _ => put(&mut g, &c.def, BF),
    };
    let a = cast(&g, x).expect("enabled");
    let q = play(&mut g, a, false);
    if c.id == 44074 {
        assert!(!g.battlefield.contains(&src));
    } else {
        g.move_object_by_effect(src, Zone::Exile).unwrap();
    }
    if c.id == 76785 {
        stack(&mut g, q);
        assert_eq!(g.stack.len(), 3);
        assert!(g.stack[1..].iter().all(|e| e.is_ability));
    } else {
        resolve(&mut g, true);
        if matches!(c.id, 13926 | 34521 | 44074) {
            assert!(!g.battlefield.contains(&foe));
        } else {
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(key).unwrap())
            );
        }
    }
}
fn interrupt(c: &Case) {
    let mut g = game();
    let land = c.id == 54218;
    let d = if land {
        CardDefinitionBuilder::new(CardId::new(), "Source")
            .card_types(vec![CardType::Land])
            .taps_for(ManaSymbol::Colorless)
            .build()
    } else {
        beast("Source")
            .with_tap_ability(vec![Effect::gain_life(3)])
            .build()
    };
    let x = put(&mut g, &d, BF);
    g.remove_summoning_sickness(x);
    let src =
        g.create_object_from_definition(&c.def, B, if c.id == 41798 { Zone::Hand } else { BF });
    if c.id == 46971 {
        g.create_object_from_definition(&beast("Helper").build(), B, BF);
    } else if c.id == 41798 {
        g.player_mut(B).unwrap().mana_pool.blue = 2;
    } else {
        g.player_mut(B).unwrap().mana_pool.colorless = 1;
    }
    if land {
        let i = put(&mut g, &instant("Paid", 1), Zone::Hand);
        start(&mut g, i, false);
    } else {
        activate_now(&mut g, x);
    }
    assert!(g.is_tapped(x));
    assert_eq!(g.stack.len(), 1);
    g.turn.priority_player = Some(B);
    let a=ironsmith::compute_legal_actions(&g,B).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,..} |LegalAction::ActivateAbility{source:spell_id,..} if *spell_id==src)).unwrap();
    struct Aim(ObjectId);
    impl DecisionMaker for Aim {
        fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
            assert!(
                c.requirements
                    .iter()
                    .any(|r| r.legal_targets.contains(&Target::Object(self.0)))
            );
            vec![Target::Object(self.0)]
        }
    }
    super::myriad::act(&mut g, B, a, &mut Aim(x)).unwrap();
    if c.id == 41798 {
        resolve(&mut g, true);
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Aim(x)).unwrap();
    }
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack[1].targets, vec![Target::Object(x)]);
    resolve(&mut g, true);
    assert_eq!(g.stack.len(), 1);
    if c.id == 41798 {
        assert!(g.current_abilities(x).unwrap().is_empty());
    }
    resolve(&mut g, true);
    assert_eq!(g.player(A).unwrap().life, if land { 22 } else { 23 });
}
fn locked(c: &Case) {
    let mut g = game();
    let dragon = c.id == 19298;
    let count = if c.id == 2223 { 5 } else { 3 };
    let mut source = None;
    for i in 0..count {
        let mut b = beast("Reduction source");
        if dragon {
            b = b
                .subtypes(vec![Subtype::Dragon])
                .mana_cost(ManaCost::from_generic(4));
        }
        if i == 0 {
            b = b.with_ability(Ability::mana(
                TotalCost::from_cost(Cost::sacrifice_self()),
                vec![ManaSymbol::Colorless],
            ));
        }
        let x = put(&mut g, &b.build(), BF);
        if i == 0 {
            source = Some(x);
        }
        if c.id == 2223 {
            attacking(&mut g, x, B);
        }
    }
    let src = source.unwrap();
    let x = put(&mut g, &c.def, Zone::Hand);
    fund(
        &mut g,
        match c.id {
            2223 => "4",
            6673 => "4r",
            _ => "1g",
        },
    );
    let mut early = g.clone();
    ironsmith::special_actions::perform_activate_mana_ability(
        &mut early,
        A,
        src,
        0,
        &mut SelectFirstDecisionMaker,
    )
    .unwrap();
    assert!(!early.battlefield.contains(&src));
    assert!(
        cast(&early, x).is_none(),
        "sacrificing before announcement loses the reduction"
    );
    start(&mut g, x, false);
    assert!(!g.battlefield.contains(&src));
    empty(&g);
}
fn mana(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let src = put(&mut g, &c.def, BF);
        g.remove_summoning_sickness(src);
        let i=g.current_abilities(src).unwrap().iter().position(|a|matches!(&a.kind,AbilityKind::Activated(act) if act.is_runtime_mana_ability(&g,src,A))).unwrap();
        ironsmith::special_actions::perform_activate_mana_ability(
            &mut g,
            A,
            src,
            i,
            &mut SelectFirstDecisionMaker,
        )
        .unwrap();
        let n = if matches!(c.id, 42781 | 60690) { 3 } else { 1 };
        assert_eq!(g.player(A).unwrap().mana_pool.total(), n);
        let wrong = put(&mut g, &instant("Not permitted", n), Zone::Hand);
        assert!(cast(&g, wrong).is_none());
        let mut b = beast("Spell");
        if c.id == 42781 {
            b = b.card_types(vec![CardType::Artifact, CardType::Creature]);
        }
        if alt {
            b = b
                .mana_cost(ManaCost::from_generic(n + 1))
                .dash(ManaCost::from_generic(n));
        } else {
            b = b
                .mana_cost(ManaCost::new())
                .kicker_mana(ManaCost::from_generic(n));
        }
        let x = put(&mut g, &b.build(), Zone::Hand);
        start(&mut g, x, !alt);
        empty(&g);
        assert_eq!(g.stack[0].optional_costs_paid.was_kicked(), !alt);
    }
}
fn top(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        put(&mut g, &c.def, BF);
        let d = beast("Goblin")
            .card_types(vec![CardType::Artifact, CardType::Creature])
            .subtypes(vec![Subtype::Goblin])
            .mana_cost(ManaCost::from_generic(3))
            .dash(ManaCost::from_generic(1))
            .additional_cost(TotalCost::from_cost(Cost::life(1)))
            .kicker(TotalCost::from_cost(Cost::life(2)))
            .build();
        let x = put(&mut g, &d, Zone::Library);
        fund(&mut g, if alt { "1" } else { "3" });
        g.turn.active_player = B;
        assert!(cast(&g, x).is_none());
        g.turn.active_player = A;
        let mut h = g.clone();
        h.player_mut(A).unwrap().life = 0;
        assert!(cast(&h, x).is_none());
        let a=actions(&g,x).into_iter().find(|a|matches!(a,LegalAction::CastSpell{casting_method,..} if matches!(casting_method.without_exact_permission(),CastingMethod::Alternative(_)|CastingMethod::PlayFrom{use_alternative:Some(_),..})==alt)).unwrap();
        play(&mut g, a, true);
        assert_eq!(g.player(A).unwrap().life, 17);
        assert!(g.stack[0].optional_costs_paid.was_kicked());
        empty(&g);
    }
}
fn tax(c: &Case) {
    for tax in [false, true] {
        let mut g = game();
        let d = if c.id == 25077 {
            c.def.clone()
        } else {
            put(&mut g, &c.def, BF);
            beast("Plotted").build()
        };
        let x = put(&mut g, &d, Zone::Exile);
        g.set_plotted_on_turn(x, A, 1);
        if tax {
            let ability = StaticAbility::new(ironsmith::static_abilities::CostIncrease::new(
                ObjectFilter::default(),
                ironsmith::Value::Fixed(1),
            ));
            let b = CardDefinitionBuilder::new(CardId::new(), "Tax")
                .card_types(vec![CardType::Enchantment])
                .with_ability(Ability::static_ability(ability))
                .build();
            g.create_object_from_definition(&b, B, BF);
            assert!(cast(&g, x).is_none());
            fund(&mut g, "1");
        }
        let id = start(&mut g, x, false);
        empty(&g);
        let key = g.object(id).unwrap().stable_id;
        resolve(&mut g, true);
        stack(&mut g, TriggerQueue::new());
        let permanent = g.find_object_by_stable_id(key).unwrap();
        assert!(g.battlefield.contains(&permanent));
        if c.id == 25077 {
            assert_eq!(g.counter_count(permanent, PLUS), if tax { 0 } else { 2 });
        } else {
            assert_eq!(g.stack.len(), usize::from(!tax));
        }
    }
}
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let id = put(g, d, Zone::Stack);
    let key = g.object(id).unwrap().stable_id;
    g.push_to_stack(StackEntry::new(id, A));
    resolve(g, true);
    stack(g, TriggerQueue::new());
    g.find_object_by_stable_id(key).unwrap()
}
fn free(c: &Case) {
    use ironsmith::{
        TriggerEvent, check_triggers,
        events::{BeginningOfUpkeepEvent, DamageEvent, DamageTarget, EventCause},
    };
    for possible in [true, false] {
        let mut g = game();
        if c.id == 54801 {
            put(&mut g, &c.def, BF);
            let d = beast("Zombie")
                .subtypes(vec![Subtype::Zombie])
                .mana_cost(ManaCost::from_generic(5))
                .additional_cost(TotalCost::from_cost(Cost::exile_from_graveyard(
                    1,
                    Some(CardType::Creature),
                )))
                .build();
            let x = put(&mut g, &d, Zone::Hand);
            if possible {
                put(&mut g, &beast("Fuel").build(), Zone::Graveyard);
                start(&mut g, x, false);
                assert_eq!(g.exile.len(), 1);
            } else {
                assert!(cast(&g, x).is_none());
            }
            continue;
        }
        let mandatory = matches!(c.id, 10740 | 25772);
        let mut b = CardDefinitionBuilder::new(CardId::new(), "Free spell")
            .card_types(vec![CardType::Instant])
            .mana_cost(ManaCost::from_symbols(if c.id == 59408 {
                vec![ManaSymbol::X, ManaSymbol::Red]
            } else {
                vec![ManaSymbol::Red]
            }))
            .with_spell_effect(vec![Effect::gain_life(5)])
            .overload(ManaCost::from_generic(1));
        if mandatory {
            b = b.additional_cost(TotalCost::from_cost(Cost::sacrifice(
                ObjectFilter::creature().named("Sacrifice"),
            )));
            if possible {
                creature(&mut g, "Sacrifice", 1, 1);
            }
        } else {
            b = b.additional_cost(TotalCost::from_cost(Cost::life(1)));
            if possible || c.id == 59408 {
                b = b.kicker(TotalCost::from_cost(Cost::life(2)));
            }
        }
        let d = b.build();
        let z = match c.id {
            25772 | 25774 => Zone::Library,
            61328 => Zone::Stack,
            _ => Zone::Graveyard,
        };
        let p = if matches!(c.id, 10740 | 10744 | 41597 | 76110) {
            B
        } else {
            A
        };
        let x = g.create_object_from_definition(&d, p, z);
        let key = g.object(x).unwrap().stable_id;
        match c.id {
            10740 | 10744 | 61291 => {
                enter(&mut g, &c.def);
            }
            41597 | 59408 => {
                let i = put(&mut g, &c.def, Zone::Stack);
                g.push_to_stack(StackEntry::new(i, A).with_targets(vec![Target::Object(x)]));
            }
            61328 => {
                g.push_to_stack(StackEntry::new(x, A));
                let src = enter(&mut g, &c.def);
                assert_eq!(g.stack.len(), 2);
                resolve(&mut g, true);
                assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
                g.move_object_by_effect(src, Zone::Graveyard).unwrap();
                stack(&mut g, TriggerQueue::new());
            }
            10750 => {
                let src = put(&mut g, &c.def, BF);
                let (i, program) = c
                    .def
                    .abilities
                    .iter()
                    .enumerate()
                    .filter_map(|(i, a)| match &a.kind {
                        AbilityKind::Activated(a) => Some((i, a.effects.clone())),
                        _ => None,
                    })
                    .last()
                    .unwrap();
                g.push_to_stack(StackEntry::ability(src, A, program).with_ability_index(i));
            }
            25772 | 25774 | 76110 => {
                let src = put(&mut g, &c.def, BF);
                let event = if c.id == 76110 {
                    TriggerEvent::new_with_provenance(
                        DamageEvent::with_cause(
                            src,
                            DamageTarget::Player(B),
                            5,
                            true,
                            EventCause::combat_damage(src),
                        ),
                        Default::default(),
                    )
                } else {
                    g.turn.phase = Phase::Beginning;
                    g.turn.step = Some(Step::Upkeep);
                    TriggerEvent::new_with_provenance(
                        BeginningOfUpkeepEvent::new(A),
                        Default::default(),
                    )
                };
                let mut q = TriggerQueue::new();
                for t in check_triggers(&g, &event) {
                    if t.source == src {
                        q.add(t);
                    }
                }
                stack(&mut g, q);
            }
            _ => unreachable!(),
        }
        assert_eq!(g.stack.len(), 1);
        if c.id == 59408 {
            resolve(&mut g, true);
            g.turn.priority_player = Some(A);
            let id = start(&mut g, x, possible);
            assert_eq!(g.cast_origin_snapshot(id).unwrap().zone, Zone::Graveyard);
            assert_eq!(g.stack[0].x_value.unwrap_or(0), 0);
        } else {
            // Willing caster with no spare mana. A mandatory sacrifice without
            // a legal creature must prevent casting even if the base cost is waived.
            resolve(&mut g, true);
        }
        if mandatory && !possible {
            assert!(g.stack.is_empty());
            assert_eq!(g.object(x).unwrap().zone, z);
            continue;
        }
        assert_eq!(g.stack.len(), 1);
        let top = &g.stack[0];
        assert!(!top.is_ability);
        assert_eq!(top.controller, A);
        // Index zero is the printed overload method. The granted free
        // alternative from Sins of the Past has a separate index.
        assert!(
            !matches!(
                top.casting_method.without_exact_permission(),
                CastingMethod::Alternative(0)
                    | CastingMethod::PlayFrom {
                        use_alternative: Some(0),
                        ..
                    }
            ),
            "cannot combine the free price with overload"
        );
        assert_eq!(g.object(top.object_id).unwrap().stable_id, key);
        if mandatory {
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        } else {
            let kicked = possible;
            assert_eq!(top.optional_costs_paid.was_kicked(), kicked);
            assert_eq!(g.player(A).unwrap().life, if kicked { 17 } else { 19 });
        }
        empty(&g);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "discount" => discount(c),
        "casting" => casting(c),
        "activate" => {
            if c.id == 29697 {
                for n in [1, 2, 15] {
                    activate_case(c, n);
                }
            } else {
                activate_case(c, 1);
            }
        }
        "untap" => untap(c),
        "interrupt" => interrupt(c),
        "flash" => flash(c),
        "locked" => locked(c),
        "mana" => mana(c),
        "top" => top(c),
        "tax" => tax(c),
        "free" => free(c),
        _ => unreachable!(),
    }
}
