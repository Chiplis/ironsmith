//! Compare the announced X, trigger, copy and eventual result independently.
use super::*;
use ironsmith::{
    ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, ObjectFilter, ObjectKind,
    PlayerFilter, PriorityLoopState, PriorityResponse, StackEntry, Target, TotalCost, TriggerQueue,
    Value,
    costs::Cost,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, DecisionContext, SelectOptionsContext, TargetsContext},
    game_loop::{
        CastStage, apply_decision_context_with_dm as auto,
        apply_priority_response_with_dm as answer, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    special_actions::perform_activate_mana_ability,
    triggers::Trigger,
};
const KANE: &str = "Magus Lucea Kane";

const REPEAT: &str = "Repeated Reverberation";
const STORM: &str = "Thousand-Year Storm";
const KALAMAX: &str = "Kalamax, the Stormsire";

struct Choices(bool);
impl DecisionMaker for Choices {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        First.decide_targets(g, c)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        First.decide_options(g, c)
    }
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Choices(yes))
        .unwrap()
        .expect_complete();
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn fund(g: &mut GameState, p: PlayerId, n: u32) {
    g.player_mut(p)
        .unwrap()
        .mana_pool
        .add(ManaSymbol::Colorless, n);
}
fn cost() -> ManaCost {
    ManaCost::from_symbols(vec![ManaSymbol::X])
}
fn perform(g: &mut GameState, a: LegalAction, x: u32, kick: bool) {
    let mut q = TriggerQueue::new();
    let mut s = PriorityLoopState::new(g.players_in_game());
    let mut out = answer(
        g,
        &mut q,
        &mut s,
        &PriorityResponse::PriorityAction(a),
        &mut First,
    )
    .unwrap();
    for _ in 0..30 {
        if s.pending_activation.is_none()
            && s.pending_cast.is_none()
            && s.pending_method_selection.is_none()
        {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = out else {
            panic!("payment interrupted")
        };
        let response = if matches!(&ctx,DecisionContext::Number(n) if n.is_x_value) {
            Some(PriorityResponse::XValue(x))
        } else if s
            .pending_cast
            .as_ref()
            .is_some_and(|p| p.stage == CastStage::ChoosingOptionalCosts)
        {
            Some(PriorityResponse::OptionalCosts(if kick {
                vec![(0, 1)]
            } else {
                vec![]
            }))
        } else {
            None
        };
        out = if let Some(r) = response {
            answer(g, &mut q, &mut s, &r, &mut First)
        } else {
            auto(g, &mut q, &mut s, &ctx, &mut First)
        }
        .unwrap();
    }
    assert!(
        s.pending_activation.is_none()
            && s.pending_cast.is_none()
            && s.pending_method_selection.is_none()
    );
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn cast(g: &mut GameState, p: PlayerId, d: &CardDefinition, x: u32, kick: bool) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Hand);
    let stable = g.object(id).unwrap().stable_id;
    g.turn.priority_player = Some(p);
    let action = ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .expect("payable spell");
    perform(g, action, x, kick);
    let id = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(id).unwrap().zone, Zone::Stack);
    id
}
fn activate(g: &mut GameState, p: PlayerId, id: ObjectId, x: u32) {
    g.turn.priority_player = Some(p);
    let a = ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==id))
        .expect("payable activation");
    perform(g, a, x, false);
}
fn mana(g: &mut GameState, id: ObjectId) {
    g.remove_summoning_sickness(id);
    let i = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find_map(|a| match a {
            LegalAction::ActivateManaAbility {
                source,
                ability_index,
            } if source == id => Some(ability_index),
            _ => None,
        })
        .expect("mana ability");
    perform_activate_mana_ability(g, A, id, i, &mut First).unwrap();
    assert!(g.stack.is_empty());
}
fn cancel(g: &mut GameState, id: ObjectId) {
    let who = creature(g, "Intervention", 1, 2);
    g.push_to_stack(StackEntry::ability(
        who,
        B,
        vec![Effect::counter(ChooseSpec::SpecificObject(id))],
    ));
    resolve(g, false);
    // The countered spell and its surviving on-cast trigger share a source.
    assert!(!g.stack.iter().any(|e| !e.is_ability && e.object_id == id));
}
fn prime(g: &mut GameState, c: &Case) -> ObjectId {
    if c.def.spell_effect.is_some() {
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(id, A));
        resolve(g, false);
        id
    } else {
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        match c.name.as_str() {
            KANE | "Brass Infiniscope" => {
                mana(g, id);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
            }
            KALAMAX => {
                g.tap(id);
            }
            _ => {}
        }
        id
    }
}
fn instant(key: &str) -> CardDefinition {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Variable boon")
        .card_types(vec![CardType::Instant])
        .mana_cost(cost());
    if key == "kicked" {
        b = b.kicker(TotalCost::from_cost(Cost::life(2)));
    }
    let e = Effect::gain_life(Value::X);
    b.with_spell_effect(vec![if key == "choices" {
        Effect::may(vec![e])
    } else {
        e
    }])
    .build()
}
fn prior(g: &mut GameState, counter: bool) {
    let id = cast(g, A, &instant(""), 0, false);
    assert_eq!(g.stack.len(), 1);
    if counter {
        cancel(g, id)
    } else {
        resolve(g, false)
    }
}
fn payment(g: &mut GameState, n: &str) {
    let pool = &mut g.player_mut(A).unwrap().mana_pool;
    match n {
        "Riku of Two Reflections" => {
            pool.red = 1;
            pool.blue = 1;
        }
        "Mirari" => pool.colorless = 3,
        _ => {}
    }
}
fn spell(c: &Case, n: usize, x: u32) {
    let mut g = game();
    let name = c.name.as_str();
    let k = c.scenario.as_str();
    let p = if k == "opponent" { B } else { A };
    let count = if name == REPEAT { 2 } else { n };
    if name == STORM || k == "prior" {
        prior(&mut g, k == "history");
    }
    for _ in 0..n {
        prime(&mut g, c);
    }
    if k == "unused" && x > 0 {
        let blank = CardDefinitionBuilder::new(CardId::new(), "Spend the two")
            .mana_cost(ManaCost::from_generic(2))
            .card_types(vec![CardType::Artifact])
            .build();
        cast(&mut g, A, &blank, 0, false);
        assert_eq!(g.stack.len(), 1);
        resolve(&mut g, false);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    }
    let budget = g.player(p).unwrap().mana_pool.total();
    if x > budget {
        fund(&mut g, p, x - budget);
    }
    let kick = k == "kicked";
    let original = cast(&mut g, p, &instant(k), x, kick);
    assert_eq!(g.stack[0].object_id, original);
    assert_eq!(g.stack[0].x_value, Some(x));
    let before = g.turn_store.turn_history.spells_cast_by_player(p);
    if k == "prior" || (k == "limit" && x > 4) {
        assert_eq!(g.stack.len(), 1);
        resolve(&mut g, false);
        assert_eq!(life(&g, p), 20 + x as i32);
        return;
    }
    assert_eq!(g.stack.len(), 1 + n, "one trigger per copy source");
    if k == "counter" {
        cancel(&mut g, original);
    }
    payment(&mut g, name);
    if k == "decline" {
        let mut h = g.clone();
        resolve(&mut h, false);
        assert_eq!(h.stack.len(), 1);
        assert_eq!(h.player(A).unwrap().mana_pool.total(), 3);
    }
    for _ in 0..n {
        assert!(g.stack.last().unwrap().is_ability);
        resolve(&mut g, true);
        // Each copy resolves before the next trigger.
        for _ in 0..if name == REPEAT { 2 } else { 1 } {
            let e = g.stack.last().unwrap();
            assert_ne!(e.object_id, original);
            assert!(!e.is_ability);
            assert_eq!(e.controller, p);
            assert_eq!(e.x_value, Some(x));
            assert_eq!(e.optional_costs_paid.was_kicked(), kick);
            let before_life = life(&g, p);
            resolve(&mut g, true);
            assert_eq!(life(&g, p), before_life + x as i32);
        }
    }
    assert_eq!(g.turn_store.turn_history.spells_cast_by_player(p), before);
    let expected = 20 + count as i32 * x as i32 - if kick { 2 } else { 0 };
    assert_eq!(life(&g, p), expected);
    if k != "counter" {
        assert_eq!(g.stack[0].object_id, original);
        resolve(&mut g, false);
        assert_eq!(
            life(&g, p),
            expected + if k == "choices" { 0 } else { x as i32 }
        );
    }
    assert!(g.stack.is_empty());
}
fn is_gear(name: &str) -> bool {
    name.ends_with("Bracers")
}
fn ability(c: &Case, n: usize, x: u32) {
    let mut g = game();
    let mut last = None;
    for _ in 0..n {
        last = Some(prime(&mut g, c));
    }
    let source = last.unwrap();
    let name = c.name.as_str();
    let stolen = c.scenario == "stolen";
    let p = if stolen { B } else { A };
    let sacrifice = c.scenario == "sacrifice";
    let pay = if sacrifice {
        TotalCost::from_cost(Cost::sacrifice(
            ObjectFilter::specific(source).in_zone(Zone::Battlefield),
        ))
    } else {
        TotalCost::mana(cost())
    };
    let d = CardDefinitionBuilder::new(CardId::new(), "Variable activation")
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 4))
        .with_activated(
            pay,
            vec![Effect::gain_life(if sacrifice {
                Value::Fixed(1)
            } else {
                Value::X
            })],
        )
        .build();
    let id = g.create_object_from_definition(&d, p, Zone::Battlefield);
    if is_gear(name) {
        assert!(g.attach_object_to_target(source, AttachmentTarget::Object(id)));
    }
    let pool = g.player(p).unwrap().mana_pool.total();
    if x > pool {
        fund(&mut g, p, x - pool);
    }
    activate(&mut g, p, id, x);
    if sacrifice {
        assert!(!g.battlefield.contains(&source));
        assert_eq!(g.stack.len(), 1);
        resolve(&mut g, false);
        assert_eq!(life(&g, p), 21);
        return;
    }
    assert_eq!(g.stack.len(), n + 1);
    assert_eq!(g.stack[0].object_id, id);
    assert_eq!(g.stack[0].x_value, Some(x));
    let fee = match name {
        "Battlemage's Bracers" => 1,
        "Rings of Brighthearth" => 2,
        _ => 0,
    };
    fund(&mut g, A, fee * 2);
    if name == "Kurkesh, Onakke Ancient" {
        g.player_mut(A).unwrap().mana_pool.red = 2;
    }
    for _ in 0..n {
        assert!(g.stack.last().unwrap().is_ability);
        let len = g.stack.len();
        resolve(&mut g, true);
        assert_eq!(g.stack.len(), len);
        let copy = g.stack.last().unwrap();
        assert!(copy.is_ability);
        assert_eq!(copy.controller, A);
        assert_eq!(copy.x_value, Some(x));
        resolve(&mut g, false);
    }
    assert_eq!(life(&g, A), 20 + n as i32 * x as i32);
    if fee != 0 {
        assert_eq!(g.player(A).unwrap().mana_pool.total(), fee);
    }
    assert_eq!(g.stack.len(), 1);
    resolve(&mut g, false);
    assert_eq!(
        life(&g, p),
        20 + (if stolen { 1 } else { n + 1 }) as i32 * x as i32
    );
}
fn permanent(c: &Case, n: usize, x: u32) {
    let mut g = game();
    for _ in 0..n {
        prime(&mut g, c);
    }
    let kane = c.name == KANE;
    let watch = CardDefinitionBuilder::new(CardId::new(), "Token creation observer")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(
            Trigger::tokens_created(PlayerFilter::You, ObjectFilter::default(), false),
            vec![Effect::gain_life(1)],
        )
        .build();
    let observer = g.create_object_from_definition(&watch, A, Zone::Battlefield);
    let d = CardDefinitionBuilder::new(CardId::new(), "Variable permanent")
        .card_types(vec![CardType::Artifact])
        .mana_cost(cost())
        .build();
    let already = g.player(A).unwrap().mana_pool.total();
    fund(&mut g, A, x.saturating_sub(already));
    let id = cast(&mut g, A, &d, x, false);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    assert_eq!(g.stack.len(), 1 + n);
    assert_eq!(g.stack[0].x_value, Some(x));
    for _ in 0..n {
        resolve(&mut g, false);
    }
    assert_eq!(g.stack[0].object_id, id);
    if kane {
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack[1].x_value, Some(x));
        resolve(&mut g, false);
        assert_eq!(g.stack[0].object_id, id);
        assert_eq!(
            g.battlefield
                .iter()
                .filter(|&&i| g.object(i).unwrap().kind == ObjectKind::Token
                    && g.object(i).unwrap().name == d.card.name)
                .count(),
            1
        );
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert!(!q.entries.iter().any(|e| e.source == observer));
        g.push_to_stack(StackEntry::ability(
            observer,
            A,
            vec![Effect::create_tokens(d.clone(), 1)],
        ));
        resolve(&mut g, false);
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert!(
            q.entries.iter().any(|e| e.source == observer),
            "ordinary creation control"
        );
    } else {
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].x_value, Some(x << n));
        assert_eq!(g.object(id).unwrap().x_value, Some(x << n));
        assert_eq!(g.object(id).unwrap().mana_spent_to_cast.total(), x);
    }
    resolve(&mut g, false);
    assert!(g.stack.is_empty());
}
fn triggered(c: &Case) {
    let mut g = game();
    prime(&mut g, c);
    stock(&mut g);
    static WELL: std::sync::OnceLock<CardDefinition> = std::sync::OnceLock::new();
    let well = WELL.get_or_init(|| {
        super::subject(&json!({"route":"well-of-lost-dreams","faces":["Well of Lost Dreams"]}))
            .remove(0)
    });
    let src = g.create_object_from_definition(well, A, Zone::Battlefield);
    let id = creature(&mut g, "Life source", 1, 2);
    g.push_to_stack(StackEntry::ability(id, A, vec![Effect::gain_life(2)]));
    resolve(&mut g, false);
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.stack[0].object_id, src);
    // This X is only in the trigger's effect. Declining it must leave the
    // actual X-cost activation below eligible, including Kane's one-shot.
    resolve(&mut g, false);
    assert!(g.stack.is_empty());
    let d = CardDefinitionBuilder::new(CardId::new(), "Activated comparison")
        .card_types(vec![CardType::Artifact])
        .with_activated(TotalCost::mana(cost()), vec![Effect::draw(1)])
        .build();
    let id = g.create_object_from_definition(&d, A, Zone::Battlefield);
    if g.player(A).unwrap().mana_pool.total() == 0 {
        fund(&mut g, A, 2);
    }
    activate(&mut g, A, id, 2);
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack[0].object_id, id);
    resolve(&mut g, false);
    assert_eq!(g.stack.len(), 2);
    resolve(&mut g, false);
    resolve(&mut g, false);
    assert_eq!(g.player(A).unwrap().hand.len(), 2);
}
fn qualification(c: &Case) {
    let mut g = game();
    let watch = prime(&mut g, c);
    if c.scenario == "nonmana" {
        use ironsmith::{
            TriggerEvent, check_triggers, events::AbilityActivatedEvent,
            triggers::check_delayed_triggers,
        };
        let src = creature(&mut g, "Variable nonmana cost", 2, 3);
        for mana in [false, true] {
            let event = TriggerEvent::new(
                AbilityActivatedEvent::new(src, A, false)
                    .with_x_value(Some(3))
                    .with_activation_cost_has_x(mana),
                Default::default(),
            );
            let mut t = check_triggers(&g, &event);
            t.extend(check_delayed_triggers(&mut g, &event));
            assert_eq!(
                t.iter().filter(|e| e.source == watch).count(),
                usize::from(mana)
            );
        }
    } else {
        let mut d = instant("");
        d.card.mana_cost = Some(ManaCost::from_generic(1));
        d.additional_cost = TotalCost::mana(cost());
        let pool = g.player(A).unwrap().mana_pool.total();
        fund(&mut g, A, 3 - pool);
        cast(&mut g, A, &d, 2, false);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        resolve(&mut g, false);
        assert_eq!(life(&g, A), 22);
        fund(&mut g, A, 2);
        cast(&mut g, A, &instant(""), 2, false);
        assert_eq!(g.stack.len(), 2);
    }
}
fn bind(c: &Case, count: usize, repeat: bool) {
    let mut g = game();
    let goggles = c.name == "Pyromancer's Goggles";
    let d = if goggles { &c.def } else { &c.faces[1] };
    let first = g.create_object_from_definition(d, A, Zone::Battlefield);
    for i in 0..count {
        let id = if i == 0 || repeat {
            g.untap(first);
            first
        } else {
            // Do not rely on two copies of a legendary artifact surviving together.
            g.move_object_by_effect(first, Zone::Graveyard).unwrap();
            g.create_object_from_definition(d, A, Zone::Battlefield)
        };
        mana(&mut g, id);
    }
    assert_eq!(g.player(A).unwrap().mana_pool.total(), count as u32);
    if c.scenario == "gone" {
        g.move_object_by_effect(first, Zone::Graveyard).unwrap();
    }
    let other = c.scenario == "other";
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Mana tracer").mana_cost(if goggles {
        ManaCost::from_symbols(vec![ManaSymbol::Red; count])
    } else {
        ManaCost::from_generic(count as u32)
    });
    b = if other {
        b.card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(1, 2))
    } else {
        b.card_types(vec![CardType::Instant])
            .with_spell_effect(vec![Effect::gain_life(1)])
    };
    let id = cast(&mut g, A, &b.build(), 0, false);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    if other {
        assert_eq!(g.stack.len(), 1);
        return;
    }
    assert_eq!(g.stack.len(), 1 + count);
    let lost = c.scenario == "lost";
    if lost {
        cancel(&mut g, id);
    }
    for _ in 0..count {
        resolve(&mut g, false);
        let copy = g.stack.last().unwrap();
        assert_ne!(copy.object_id, id);
        assert_eq!(copy.controller, A);
        assert!(!copy.is_ability);
        resolve(&mut g, false);
    }
    assert_eq!(g.turn_store.turn_history.spells_cast_by_player(A), 1);
    assert_eq!(life(&g, A), 20 + count as i32);
    assert_eq!(g.stack.len(), usize::from(!lost));
}
fn chain(c: &Case) {
    let mut g = game();
    prime(&mut g, c);
    let double = c.name == REPEAT;
    let factor = if double { 2 } else { 1 };
    let mut triggers = 1;
    for _ in 0..if double { 3 } else { 2 } {
        for pip in c.def.card.mana_cost.as_ref().unwrap().pips() {
            let (m, n) = match pip[0] {
                ManaSymbol::Generic(n) => (ManaSymbol::Colorless, u32::from(n)),
                m => (m, 1),
            };
            g.player_mut(A).unwrap().mana_pool.add(m, n);
        }
        cast(&mut g, A, &c.def, 0, false);
        assert_eq!(g.stack.len(), 1 + triggers);
        for _ in 0..triggers {
            resolve(&mut g, false);
            for _ in 0..factor {
                assert!(!g.stack.last().unwrap().is_ability);
                resolve(&mut g, false);
            }
        }
        resolve(&mut g, false);
        triggers = triggers * factor + 1;
    }
    fund(&mut g, A, 1);
    cast(&mut g, A, &instant(""), 1, false);
    assert_eq!(g.stack.len(), triggers + 1);
    for _ in 0..triggers {
        resolve(&mut g, false);
        for _ in 0..factor {
            resolve(&mut g, false);
        }
    }
    assert_eq!(life(&g, A), if double { 50 } else { 23 });
    assert_eq!(g.stack.len(), 1);
}
fn division(c: &Case) {
    use ironsmith::{
        TriggerEvent,
        effect::ChoiceCount,
        effects::DealDistributedDamageEffect,
        events::SpellCastEvent,
        game_state::{TargetAssignment, TargetDistribution},
    };
    let mut g = game();
    if c.name == STORM {
        prior(&mut g, false);
    }
    prime(&mut g, c);
    let spec = ChooseSpec::WithCount(Box::new(ChooseSpec::AnyTarget), ChoiceCount::exactly(2));
    let d = CardDefinitionBuilder::new(CardId::new(), "Divided variable spell")
        .card_types(vec![CardType::Instant])
        .mana_cost(cost())
        .with_spell_effect(vec![Effect::new(DealDistributedDamageEffect::new(
            3,
            spec.clone(),
        ))])
        .build();
    let id = g.create_object_from_definition(&d, A, Zone::Stack);
    g.object_mut(id).unwrap().x_value = Some(3);
    let mut e = StackEntry::new(id, A)
        .with_x(3)
        .with_targets(vec![Target::Player(A), Target::Player(B)]);
    e.target_assignments = vec![TargetAssignment {
        spec: spec.clone(),
        range: 0..2,
    }];
    e.target_distributions = vec![TargetDistribution {
        spec,
        range: 0..2,
        allocations: vec![(Target::Player(A), 1), (Target::Player(B), 2)],
    }];
    g.push_to_stack(e);
    let event = TriggerEvent::new(
        SpellCastEvent::from_completed_cast(id, A, Zone::Hand, &g),
        Default::default(),
    );
    g.queue_trigger_event(event.provenance(), event);
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack.len(), 2);
    resolve(&mut g, true);
    assert_eq!(g.stack.len(), 2);
    assert_ne!(g.stack[1].object_id, id);
    assert_eq!(
        g.stack[1].target_distributions[0].allocations,
        g.stack[0].target_distributions[0].allocations
    );
    resolve(&mut g, false);
    assert_eq!((life(&g, A), life(&g, B)), (19, 18));
}
fn stock(g: &mut GameState) {
    for _ in 0..8 {
        g.create_object_from_definition(&instant(""), A, Zone::Library);
    }
}
fn brass(c: &Case) {
    let mut g = game();
    stock(&mut g);
    prime(&mut g, c);
    let multiple = c.scenario == "multiple";
    let d = CardDefinitionBuilder::new(CardId::new(), "Double symbol")
        .mana_cost(ManaCost::from_symbols(vec![
            ManaSymbol::X;
            if multiple { 2 } else { 1 }
        ]))
        .card_types(vec![CardType::Instant])
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build();
    fund(&mut g, A, if multiple { 8 } else { 3 });
    let spell = cast(&mut g, A, &d, 5, false);
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack[0].x_value, Some(5));
    let changed = c.scenario != "multiple";
    if changed {
        let source = creature(&mut g, "Doubler", 1, 2);
        g.push_to_stack(StackEntry::ability(
            source,
            A,
            vec![Effect::scale_x_value(ChooseSpec::SpecificObject(spell), 2)],
        ));
        resolve(&mut g, false);
        assert_eq!(g.stack[0].x_value, Some(10));
    }
    if c.scenario == "last" {
        cancel(&mut g, spell);
    }
    resolve(&mut g, false);
    assert_eq!(life(&g, A), if changed { 25 } else { 22 });
    assert_eq!(g.player(A).unwrap().hand.len(), 1);
    assert_eq!(g.stack.len(), usize::from(c.scenario != "last"));
}
fn krasis(c: &Case) {
    for first in [true, false] {
        let mut g = game();
        stock(&mut g);
        let order = c.scenario == "order";
        let d = if order {
            prime(&mut g, c);
            static D: std::sync::OnceLock<CardDefinition> = std::sync::OnceLock::new();
            D.get_or_init(|| {
                super::subject(&json!({"route":"hydroid-krasis","faces":["Hydroid Krasis"]}))
                    .remove(0)
            })
        } else {
            &c.def
        };
        let pool = &mut g.player_mut(A).unwrap().mana_pool;
        pool.green = 1;
        pool.blue = 1;
        pool.colorless = 3;
        let id = cast(&mut g, A, d, 3, false);
        let key = g.object(id).unwrap().stable_id;
        assert_eq!(g.stack.len(), if order { 3 } else { 2 });
        if order {
            let double = g.stack.iter().position(|e| e.object_id != id).unwrap();
            if (double == 2) != first {
                g.stack.swap(1, 2);
            }
        } else if !first {
            cancel(&mut g, id);
        }
        let expected = if order && first { 3 } else { 1 };
        if order {
            resolve(&mut g, false);
            assert_eq!(g.stack[0].x_value, Some(if first { 6 } else { 3 }));
        }
        resolve(&mut g, false);
        assert_eq!(life(&g, A), 20 + expected);
        assert_eq!(g.player(A).unwrap().hand.len(), expected as usize);
        if order || first {
            assert_eq!(g.stack[0].object_id, id);
            resolve(&mut g, false);
            assert_eq!(
                g.counter_count(
                    g.find_object_by_stable_id(key).unwrap(),
                    CounterType::PlusOnePlusOne
                ),
                if order { 6 } else { 3 }
            );
        } else {
            assert!(g.stack.is_empty());
        }
    }
}
fn printed(c: &Case) {
    let name = c.name.as_str();
    let xs = &match name {
        "Apocalypse Hydra" => [4, 5],
        "Nissa, Steward of Elements" | "Wildcall" => [0, 2],
        "Chalice of the Void" => [1, 3],
        _ => [1, 2],
    };
    for &x in xs {
        let mut g = game();
        if name == "Wildcall" {
            stock(&mut g);
        }
        let pool = &mut g.player_mut(A).unwrap().mana_pool;
        match name {
            "Apocalypse Hydra" => {
                pool.green = 1;
                pool.red = 1;
            }
            "Wildcall" => pool.green = 2,
            "Nissa, Steward of Elements" => {
                pool.green = 1;
                pool.blue = 1;
            }
            _ => {}
        }
        fund(
            &mut g,
            A,
            x * match name {
                "Chalice of the Void" | "Hangarback Walker" => 2,
                "Astral Cornucopia" => 3,
                _ => 1,
            },
        );
        let id = cast(&mut g, A, &c.def, x, false);
        assert_eq!(g.stack[0].x_value, Some(x));
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        let key = g.object(id).unwrap().stable_id;
        resolve(&mut g, false);
        let now = g.find_object_by_stable_id(key).unwrap();
        match name {
            "Nissa, Steward of Elements" => {
                assert_eq!(g.counter_count(now, CounterType::Loyalty), x);
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                assert_eq!(g.battlefield.contains(&now), x != 0);
            }
            "Wildcall" => {
                assert_eq!(g.battlefield.len(), 1);
                let top = g.battlefield[0];
                assert!(g.is_face_down(top));
                assert_eq!(g.counter_count(top, CounterType::PlusOnePlusOne), x);
            }
            "Chalice of the Void" | "Astral Cornucopia" => {
                assert_eq!(g.counter_count(now, CounterType::Charge), x)
            }
            _ => assert_eq!(
                g.counter_count(now, CounterType::PlusOnePlusOne),
                if x >= 5 { x * 2 } else { x }
            ),
        }
    }
}
fn fixed(c: &Case) {
    for matched in [true, false] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        g.add_counters(src, CounterType::Charge, if matched { 2 } else { 1 })
            .unwrap();
        fund(&mut g, A, 2);
        let id = cast(&mut g, A, &instant(""), 2, false);
        assert_eq!(g.stack.len(), 1 + usize::from(matched));
        g.add_counters(src, CounterType::Charge, 1).unwrap();
        resolve(&mut g, false);
        // The countered spell and its surviving on-cast trigger share a source.
        assert!(!g.stack.iter().any(|e| !e.is_ability && e.object_id == id));
        assert_eq!(life(&g, A), if matched { 20 } else { 22 });
    }
}
fn brood(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    fund(&mut g, A, 6);
    g.player_mut(A).unwrap().mana_pool.green = 1;
    activate(&mut g, A, id, 3);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    resolve(&mut g, false);
    assert_eq!(g.counter_count(id, CounterType::PlusOnePlusOne), 3);
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    resolve(&mut g, false);
    assert_eq!(g.battlefield.len(), 4);
    for &t in &g.battlefield {
        if t != id {
            assert_eq!(g.object(t).unwrap().kind, ObjectKind::Token);
            assert_eq!(g.calculated_power(t), Some(3));
            assert_eq!(g.calculated_toughness(t), Some(3));
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "entry" => printed(c),
        "fixed" => fixed(c),
        "brood" => brood(c),
        "krasis" | "order" => krasis(c),
        "live" | "last" | "multiple" => brass(c),
        "division" => division(c),
        "chain" => chain(c),
        "bound" | "lost" | "gone" | "other" => bind(c, 1, false),
        "twice" => {
            bind(c, 2, true);
            bind(c, 2, false);
        }
        "triggered" => triggered(c),
        "nonmana" | "additional" => qualification(c),
        "ability" | "stolen" | "sacrifice" => ability(c, 1, 3),
        "both" => {
            spell(c, 1, 3);
            ability(c, 1, 3);
        }
        "token" | "double" => permanent(c, 1, 3),
        "many" => {
            for n in [2, 3] {
                permanent(c, n, 2);
                spell(c, n, 2);
                ability(c, n, 2);
            }
        }
        "zero" => {
            permanent(c, 1, 0);
            spell(c, 1, 0);
            ability(c, 1, 0);
        }
        "limit" => {
            spell(c, 1, 4);
            spell(c, 1, 5);
        }
        "unused" => {
            spell(c, 1, 2);
            spell(c, 1, 0);
        }
        _ => spell(c, 1, 3),
    }
}
