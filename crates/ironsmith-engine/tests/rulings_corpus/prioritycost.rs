//! Exercise conditions before announcement, after paying costs, and at resolution.
use super::*;
use ironsmith::{
    DecisionMaker, LegalAction, ManaCost, ManaSymbol, PriorityLoopState, PriorityResponse,
    StackEntry, Step, Subtype, Target, TriggerQueue, compute_legal_actions,
    decision::{GameProgress, SelectFirstDecisionMaker},
    decisions::context::{
        BooleanContext, DecisionContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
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
    target: Option<ObjectId>,
}
impl DecisionMaker for Pay {
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if c.requirements.len() == 1 {
            let r = &c.requirements[0];
            if let Some(id) = self.target {
                assert!(r.legal_targets.contains(&Target::Object(id)));
                return vec![Target::Object(id)];
            }
            if r.min_targets == 0 {
                return vec![];
            }
            if r.legal_targets.contains(&Target::Player(B)) {
                return vec![Target::Player(B)];
            }
        }
        SelectFirstDecisionMaker.decide_targets(g, c)
    }
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        SelectFirstDecisionMaker.decide_boolean(g, c)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if c.min == 0 && c.max != Some(0) {
            return c
                .candidates
                .iter()
                .filter(|o| o.legal)
                .take(c.max.unwrap_or(2).min(2))
                .map(|o| o.id)
                .collect();
        }
        SelectFirstDecisionMaker.decide_objects(g, c)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        SelectFirstDecisionMaker.decide_options(g, c)
    }
}
fn cast(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
}
fn perform(g: &mut GameState, a: LegalAction, optional: bool) -> Pay {
    perform_aimed(g, a, optional, None)
}
fn perform_aimed(
    g: &mut GameState,
    a: LegalAction,
    optional: bool,
    target: Option<ObjectId>,
) -> Pay {
    let mut dm = Pay {
        target,
        ..Default::default()
    };
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let mut split = [White, Blue].into_iter();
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
        } else if let DecisionContext::HybridChoice(h) = &ctx
            && h.spell_name == "Cost probe"
            && h.options.iter().any(|o| o.symbol == White)
            && h.options.iter().any(|o| o.symbol == Blue)
        {
            let pip = split.next().unwrap();
            let index = h.options.iter().find(|o| o.symbol == pip).unwrap().index;
            respond(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::HybridChoice(index),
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
fn shared(name: &str, route: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
use ironsmith::{
    AbilityKind,
    CardType::{Artifact, Creature, Enchantment, Instant, Sorcery},
    CounterType::{Loyalty, PlusOnePlusOne as PLUS},
    decision::SelectFirstDecisionMaker as First,
};
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn actions(g: &GameState, x: ObjectId) -> Vec<LegalAction> {
    abilities(g, x)
        .into_iter()
        .filter(|a| matches!(a, LegalAction::ActivateAbility { .. }))
        .collect()
}
fn act(g: &mut GameState, x: ObjectId) {
    let a = activate(g, x);
    perform(g, a, false);
}
fn simple(t: CardType, sub: Vec<Subtype>) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Fixture")
        .card_types(vec![t])
        .subtypes(sub)
        .build()
}
fn live(g: &mut GameState, c: &Case) -> ObjectId {
    let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.remove_summoning_sickness(x);
    x
}
fn extra(g: &mut GameState, t: CardType) -> ObjectId {
    g.create_object_from_definition(&simple(t, vec![]), A, Zone::Battlefield)
}
fn witness(g: &mut GameState, name: &str, route: &str) -> ObjectId {
    g.create_object_from_definition(&shared(name, route), A, Zone::Battlefield)
}
fn at(g: &GameState, x: ObjectId, index: usize) -> Option<LegalAction> {
    let i = g
        .current_abilities(x)
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, a)| matches!(a.kind, AbilityKind::Activated(_)).then_some(i))
        .nth(index)
        .unwrap();
    actions(g, x)
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{ability_index,..} if *ability_index==i))
}
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H, Library as L};
use ironsmith::AttackTarget;
use ironsmith::StaticAbility;
fn aimed(g: &mut GameState, x: ObjectId, y: ObjectId) {
    let a = activate(g, x);
    perform_aimed(g, a, false, Some(y));
}
fn gone(g: &mut GameState, y: ObjectId) {
    g.move_object_by_effect(y, X).unwrap();
}
fn put(g: &mut GameState, z: Zone) -> ObjectId {
    g.create_object_from_definition(&body(vec![]), A, z)
}
fn alternate(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A).unwrap().into_iter().find(|a| {
        matches!(a,LegalAction::CastSpell{
        spell_id,casting_method,..} if *spell_id==id && casting_method.is_alternative())
    })
}

fn probe(types: Vec<CardType>, sub: Vec<Subtype>, pips: Vec<ManaSymbol>) -> CardDefinition {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Cost probe")
        .subtypes(sub)
        .mana_cost(ManaCost::from_symbols(pips));
    if types.contains(&Creature) {
        b = b.power_toughness(PowerToughness::fixed(2, 2));
    }
    if types.contains(&Instant) || types.contains(&Sorcery) {
        b = b.with_spell_effect(vec![Effect::gain_life(1)]);
    }
    b.card_types(types).build()
}
fn base(g: &GameState, id: ObjectId) -> ManaCost {
    g.object(id).unwrap().mana_cost_owned().unwrap()
}
fn calc(g: &GameState, id: ObjectId) -> ManaCost {
    calculate_effective_mana_cost(g, A, g.object(id).unwrap(), &base(g, id))
}
use ManaSymbol::{Blue, Colorless, Generic, Red, White};
use ironsmith::{Effect, TotalCost, costs::Cost, decision::calculate_effective_mana_cost};
fn object(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
fn target(c: &Case) {
    let mut g = game();
    let x = live(&mut g, c);
    let (ty, m) = match c.id {
        10258 => (Creature, "CBG"),
        10677 => (Creature, "CCCBB"),
        26416 => (Enchantment, "RWB"),
        27617 => (Artifact, "R"),
        _ => (Creature, "CCCB"),
    };
    fund(&mut g, m);
    let d = probe(vec![ty], vec![], vec![Generic(1)]);
    let cost = if c.id == 71969 {
        x
    } else {
        object(&mut g, &d, F)
    };
    if c.id != 10677 {
        assert!(
            actions(&g, x).is_empty(),
            "no eligible target before payment"
        );
    }
    let y = object(&mut g, &d, G);
    let k = g.object(y).unwrap().stable_id;
    aimed(&mut g, x, y);
    assert!(!g.battlefield.contains(&cost));
    assert_eq!(g.stack[0].targets, vec![Target::Object(y)]);
    assert!(g.players[0].graveyard.contains(&y));
    for _ in 0..g.stack.len() {
        resolve(&mut g);
    }
    assert!(
        g.battlefield
            .contains(&g.find_object_by_stable_id(k).unwrap())
    );
}
fn pay(c: &Case) {
    let mut g = game();
    let x = if matches!(c.id, 22485 | 40216 | 47347) {
        object(&mut g, &c.def, G)
    } else if c.id == 9054 {
        object(&mut g, &c.def, H)
    } else {
        live(&mut g, c)
    };
    match c.id {
        9054 => {
            let a = put(&mut g, F);
            let b = put(&mut g, F);
            fund(&mut g, "CCRRR");
            let action = cast(&g, x).unwrap();
            perform(&mut g, action, false);
            assert!(g.is_tapped(a) && g.is_tapped(b));
            resolve(&mut g);
            assert_eq!(g.players[1].life, 14);
        }
        13369 | 45889 => {
            fund(&mut g, if c.id == 13369 { "CB" } else { "CCCB" });
            assert!(actions(&g, x).is_empty());
            put(&mut g, G);
            act(&mut g, x);
            assert_eq!(g.exile.len(), 1);
            assert!(g.players[0].graveyard.is_empty());
            resolve(&mut g);
            let y = *g.battlefield.iter().find(|&&id| id != x).unwrap();
            assert!(g.is_tapped(y));
            assert_eq!(g.current_power(y), Some(2));
        }
        22485 | 40216 => {
            put(&mut g, L);
            put(&mut g, L);
            fund(&mut g, if c.id == 22485 { "CW" } else { "CCCCU" });
            act(&mut g, x);
            assert_eq!(g.exile.len(), 1);
            assert!(g.players[0].graveyard.is_empty());
            resolve(&mut g);
            if c.id == 22485 {
                assert!(g.object_has_ability(g.battlefield[0], &StaticAbility::flying()));
            } else {
                assert_eq!(g.players[0].hand.len(), 1);
                assert_eq!(g.players[0].graveyard.len(), 1);
            }
        }
        40397 => {
            fund(&mut g, "G");
            assert!(actions(&g, x).is_empty());
            witness(&mut g, "Grizzly Bears", "grizzly-bears");
            act(&mut g, x);
            assert_eq!(g.players[0].graveyard.len(), 2);
            assert!(g.battlefield.is_empty());
            assert_eq!(g.stack.len(), 1);
        }
        47347 => {
            fund(&mut g, "CCRW");
            assert!(actions(&g, x).is_empty());
            let y = object(&mut g, &body(vec![Subtype::Rebel]), F);
            act(&mut g, x);
            assert!(g.is_tapped(y));
            assert!(g.players[0].graveyard.contains(&x));
            gone(&mut g, y);
            resolve(&mut g);
            assert_eq!(g.battlefield.len(), 1);
        }
        50746 => {
            for _ in 0..9 {
                object(&mut g, &simple(Instant, vec![]), G);
            }
            fund(&mut g, "C");
            assert!(actions(&g, x).is_empty());
            fund(&mut g, "U");
            act(&mut g, x);
            assert_eq!(g.players[0].mana_pool.blue, 0);
            resolve(&mut g);
            assert_eq!(g.counter_count(x, PLUS), 4);
        }
        13194 => {
            let y = put(&mut g, F);
            g.set_commander(y);
            g.player_mut(A).unwrap().add_commander(y);
            let d = shared("Prodigal Sorcerer", "prodigal-sorcerer");
            let id = object(&mut g, &d, G);
            let b = object(&mut g, &d, F);
            g.remove_summoning_sickness(b);
            assert!(actions(&g, id).is_empty());
            assert_eq!(actions(&g, b).len(), 1);
            let legal = object(
                &mut g,
                &shared("Fairgrounds Patrol", "fairgrounds-patrol"),
                G,
            );
            fund(&mut g, "W");
            assert!(!actions(&g, legal).is_empty());
        }
        _ => unreachable!(),
    }
}
fn responding(c: &Case) {
    for first in [false, true] {
        let mut g = game();
        let x = live(&mut g, c);
        if c.id == 25248 {
            let y = witness(&mut g, "Serra Angel", "serra-angel");
            g.remove_summoning_sickness(y);
            let z = put(&mut g, F);
            fund(&mut g, "C");
            aimed(&mut g, y, z);
            if first {
                gone(&mut g, x);
            }
            resolve(&mut g);
            assert!(g.is_tapped(z));
            continue;
        }
        if c.id == 68310 {
            let t = witness(&mut g, "Walking Ballista", "walking-ballista");
            g.add_counters(t, PLUS, 2).unwrap();
            if first {
                aimed(&mut g, x, t);
            }
            act(&mut g, t);
            assert_eq!(g.counter_count(t, PLUS), 1);
            if !first {
                aimed(&mut g, x, t);
            }
            for _ in 0..2 {
                resolve(&mut g);
            }
            assert_eq!(g.players[1].life, 19);
            assert_eq!(g.counter_count(t, PLUS), 0);
            continue;
        }
        let y = witness(&mut g, "Prodigal Sorcerer", "prodigal-sorcerer");
        g.remove_summoning_sickness(y);
        match c.id {
            15775 | 15776 => {
                g.add_player_counters_with_source(A, CounterType::Energy, 1, None, None)
                    .unwrap();
                g.untap(x);
            }
            16787 => {
                let z = put(&mut g, F);
                assert!(
                    g.attach_object_to_target(x, ironsmith::object::AttachmentTarget::Object(z))
                );
                fund(&mut g, "CW");
            }
            19517 | 19519 => {
                fund(&mut g, "C");
                g.add_counters(x, CounterType::Brick, 3).unwrap();
            }
            _ => fund(&mut g, "CC"),
        }
        if first {
            act(&mut g, y);
        }
        let a = if matches!(c.id, 19517 | 19519) {
            at(&g, x, 1).unwrap()
        } else {
            activate(&g, x)
        };
        perform_aimed(&mut g, a, false, Some(y));
        if !first {
            act(&mut g, y);
        }
        assert_eq!(g.stack.len(), 2);
        resolve(&mut g);
        resolve(&mut g);
        assert_eq!(g.players[1].life, 19);
        g.untap(y);
        assert_eq!(actions(&g, y).is_empty(), !matches!(c.id, 47681 | 47682));
    }
}
fn equip(g: &mut GameState) -> (ObjectId, ObjectId) {
    let x = witness(g, "Bonesplitter", "bonesplitter");
    let y = put(g, F);
    fund(g, "C");
    aimed(g, x, y);
    (x, y)
}
fn counter(c: &Case) {
    let mut g = game();
    let (x, y) = equip(&mut g);
    let target = g.stack[0].target_id();
    let mut control = g.clone();
    resolve(&mut control);
    assert_eq!(control.current_power(y), Some(5));
    assert_eq!(g.current_power(y), Some(3));
    assert!(g.object(x).unwrap().attached_to.is_none());
    let ts = if matches!(c.id, 27192 | 35726 | 74951) {
        vec![]
    } else {
        vec![Target::Object(target)]
    };
    if matches!(c.id, 21255 | 35726 | 45419 | 47501) {
        put(&mut g, L);
        let s = g.create_object_from_definition(&c.def, B, F);
        let (idx, prog) = c
            .def
            .abilities
            .iter()
            .enumerate()
            .filter_map(|(i, a)| {
                if let AbilityKind::Triggered(t) = &a.kind {
                    Some((i, t.effects.clone()))
                } else {
                    None
                }
            })
            .last()
            .unwrap();
        let mut e = StackEntry::ability(s, B, prog)
            .with_ability_index(idx)
            .with_targets(ts);
        if c.id == 21255 {
            e.chosen_modes = Some(vec![0]);
        }
        g.push_to_stack(e);
    } else {
        let d = if c.id == 20318 {
            c.faces.last().unwrap()
        } else {
            &c.def
        };
        let s = g.create_object_from_definition(d, B, Zone::Stack);
        g.push_to_stack(StackEntry::new(s, B).with_targets(ts));
    }
    resolve(&mut g);
    assert!(g.stack.is_empty());
    assert!(g.object(x).unwrap().attached_to.is_none());
    assert_eq!(g.current_power(y), Some(3));
    if c.id == 21255 {
        assert_eq!(g.players[0].hand.len(), 1);
    }
    if c.id == 27192 {
        assert_eq!(g.battlefield.len(), 3);
    }
}
fn keyword(c: &Case) {
    let mut g = game();
    let x = if matches!(c.id, 29978 | 35770 | 68820 | 2547 | 17427) {
        g.create_object_from_definition(&c.def, B, F)
    } else {
        live(&mut g, c)
    };
    match c.id {
        1083 | 6369 | 46983 => {
            let y = witness(&mut g, "Echo Mage", "echo-mage");
            if c.id == 46983 {
                assert!(
                    g.attach_object_to_target(x, ironsmith::object::AttachmentTarget::Object(y))
                );
                fund(&mut g, "CCCU");
                assert!(actions(&g, y).is_empty());
                fund(&mut g, "C");
            } else {
                fund(&mut g, "C");
                assert!(actions(&g, y).is_empty());
                fund(&mut g, "U");
            }
            act(&mut g, y);
            resolve(&mut g);
            assert_eq!(g.counter_count(y, CounterType::Level), 1);
            assert_eq!(g.players[0].mana_pool.total(), u32::from(c.id != 46983));
        }
        7424 => {
            let y = witness(&mut g, "Gavony Township", "gavony-township");
            fund(&mut g, "GW");
            assert!(actions(&g, y).is_empty());
            fund(&mut g, "C");
            act(&mut g, y);
            resolve(&mut g);
            assert_eq!(g.counter_count(x, PLUS), 1);
        }
        2547 | 24753 | 23650 => {
            let y = witness(&mut g, "Loxodon Warhammer", "loxodon-warhammer");
            let z = put(&mut g, F);
            if c.id == 2547 {
                g.set_chosen_named_option(x, "Loxodon Warhammer".into());
            }
            if c.id == 23650 {
                g.set_class_level(x, 2);
            }
            fund(
                &mut g,
                match c.id {
                    2547 => "CCCC",
                    24753 => "C",
                    _ => "",
                },
            );
            assert!(actions(&g, y).is_empty());
            fund(&mut g, "C");
            aimed(&mut g, y, z);
            resolve(&mut g);
            assert_eq!(g.current_power(z), Some(6));
            assert_eq!(g.players[0].mana_pool.total(), 0);
        }
        13788 | 29978 | 35770 => {
            if c.id == 35770 {
                g.set_chosen_named_option(x, "Bonesplitter".into());
            }
            let p = g.current_power(x);
            equip(&mut g);
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            ironsmith::game_loop::put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First)
                .unwrap();
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g);
            match c.id {
                13788 => assert_eq!(g.current_power(x), Some(p.unwrap() + 1)),
                29978 => assert_eq!(g.players[0].life, 18),
                _ => assert_eq!(g.players[0].life, 17),
            }
        }
        44035 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Metal")
                .card_types(vec![Artifact])
                .with_activated(
                    TotalCost::mana(ManaCost::from_generic(1)),
                    vec![Effect::gain_life(1)],
                )
                .build();
            let y = object(&mut g, &d, F);
            let z = g.create_token_object_from_definition(&d, A, F);
            assert!(actions(&g, y).is_empty());
            act(&mut g, z);
            resolve(&mut g);
            assert_eq!(g.players[0].life, 21);
        }
        68820 => {
            g.turn.active_player = B;
            let y = witness(&mut g, "Prodigal Sorcerer", "prodigal-sorcerer");
            g.remove_summoning_sickness(y);
            assert!(actions(&g, y).is_empty());
            fund(&mut g, "C");
            act(&mut g, y);
            resolve(&mut g);
            assert_eq!(g.players[1].life, 19);
        }
        17427 => {
            g.set_chosen_named_option(x, "Grizzly Bears".into());
            let id = object(&mut g, &shared("Grizzly Bears", "grizzly-bears"), H);
            assert_eq!(calc(&g, id).mana_value(), 5);
            witness(&mut g, "Emerald Medallion", "emerald-medallion");
            assert_eq!(calc(&g, id).mana_value(), 4);
            assert_eq!(base(&g, id).mana_value(), 2);
        }
        _ => unreachable!(),
    }
}
fn price(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        match c.id {
            26389 | 73709 => {
                creature(&mut g, "Strong", 4, 5);
                creature(&mut g, "Weak", if alt { -6 } else { -2 }, 3);
                let x = object(&mut g, &c.def, H);
                assert_eq!(calc(&g, x).generic_mana_total(), if alt { 10 } else { 8 });
                assert_eq!(base(&g, x).mana_value(), 12);
            }
            75811 => {
                g.set_daytime(false);
                assert!(g.is_night());
                let x = object(&mut g, &c.def, H);
                let m = base(&g, x);
                assert_eq!(calc(&g, x), m);
                object(
                    &mut g,
                    &body(vec![if alt {
                        Subtype::Werewolf
                    } else {
                        Subtype::Wolf
                    }]),
                    F,
                );
                assert_eq!(calc(&g, x), m.reduce_generic(2));
            }
            68329 => {
                let x = live(&mut g, c);
                let id = object(&mut g, &probe(vec![Creature], vec![], vec![Generic(5)]), H);
                fund(&mut g, "CCCC");
                let a = cast(&g, id).unwrap();
                perform(&mut g, a, false);
                let t = g.stack[0].object_id;
                if alt {
                    gone(&mut g, x);
                }
                let s = g.new_object_id();
                g.push_to_stack(StackEntry::ability(
                    s,
                    B,
                    vec![Effect::counter(ironsmith::ChooseSpec::SpecificObject(t))],
                ));
                resolve(&mut g);
                assert_eq!(g.stack.is_empty(), alt);
                assert_eq!(g.players[0].mana_pool.total(), 0);
            }
            18230 | 43666 => {
                let x = live(&mut g, c);
                if c.id == 43666 {
                    g.set_chosen_creature_type(x, Subtype::Dragon);
                }
                let mut d = probe(
                    vec![Creature],
                    vec![if alt { Subtype::Dragon } else { Subtype::Elf }],
                    vec![Generic(6)],
                );
                d.alternative_casts
                    .push(ironsmith::AlternativeCastingMethod::alternative_cost(
                        "Alternate",
                        Some(ManaCost::from_symbols(vec![Generic(1), Blue])),
                        vec![],
                    ));
                let id = object(&mut g, &d, H);
                fund(&mut g, if c.id == 18230 { "U" } else { "C" });
                let a = alternate(&g, id);
                assert_eq!(a.is_some(), alt);
                if let Some(a) = a {
                    perform(&mut g, a, false);
                    assert_eq!(g.players[0].mana_pool.total(), 0);
                    assert_eq!(base(&g, g.stack[0].object_id).mana_value(), 6);
                }
            }
            43667 | 43668 => {
                let x = live(&mut g, c);
                g.set_chosen_creature_type(x, Subtype::Elf);
                let mut d = probe(
                    vec![Creature],
                    vec![if alt { Subtype::Elf } else { Subtype::Dragon }],
                    vec![Generic(4), Red, White, White],
                );
                if c.id == 43667 {
                    d.card.mana_cost = Some(ManaCost::from_pips(vec![
                        vec![Generic(2)],
                        vec![White, Blue],
                        vec![White, Blue],
                    ]));
                }
                let id = object(&mut g, &d, H);
                fund(&mut g, if c.id == 43667 { "CC" } else { "CCCCW" });
                let a = cast(&g, id);
                assert_eq!(a.is_some(), alt);
                if let Some(a) = a {
                    perform(&mut g, a, false);
                    assert_eq!(g.stack.len(), 1, "completed cast");
                    assert_eq!(g.players[0].mana_pool.total(), 0);
                }
            }
            33179 | 57709 => {
                live(&mut g, c);
                let mut d = probe(
                    vec![if c.id == 33179 { Enchantment } else { Creature }],
                    vec![],
                    if alt {
                        vec![Generic(3), White]
                    } else {
                        vec![White, White]
                    },
                );
                d.card.supertypes.push(ironsmith::Supertype::Legendary);
                let id = object(&mut g, &d, H);
                let cost = base(&g, id);
                let m = calc(&g, id);
                assert_eq!(m.reduce_generic(99), cost.reduce_generic(99));
                assert_eq!(
                    m.generic_mana_total(),
                    if !alt {
                        0
                    } else if c.id == 33179 {
                        2
                    } else {
                        1
                    }
                );
            }
            43349 => {
                live(&mut g, c);
                let bird = |cost| {
                    CardDefinitionBuilder::new(CardId::new(), "Bird")
                        .card_types(vec![Creature])
                        .power_toughness(PowerToughness::fixed(2, 2))
                        .flying()
                        .mana_cost(cost)
                        .build()
                };
                if alt {
                    let x = object(&mut g, &bird(ManaCost::from_symbols(vec![Blue])), H);
                    assert_eq!(calc(&g, x), base(&g, x));
                    fund(&mut g, "U");
                    let a = cast(&g, x).unwrap();
                    perform(&mut g, a, false);
                    resolve(&mut g);
                }
                let id = object(&mut g, &bird(ManaCost::from_generic(3)), H);
                assert_eq!(calc(&g, id).generic_mana_total(), if alt { 3 } else { 2 });
            }
            22261 => {
                live(&mut g, c);
                let mut d = probe(vec![Creature], vec![], vec![Generic(4)]);
                if alt {
                    d.abilities.push(ironsmith::Ability::static_ability(
                        StaticAbility::changeling(),
                    ));
                }
                let id = object(&mut g, &d, H);
                assert_eq!(calc(&g, id).generic_mana_total(), if alt { 2 } else { 4 });
            }
            _ => unreachable!(),
        }
    }
}
fn attack(c: &Case) {
    for i in 0..4 {
        let mut g = game();
        let id = object(&mut g, &c.def, H);
        let base = base(&g, id);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::EndCombat);
        g.turn.active_player = if i == 3 { A } else { B };
        let actor = g.turn.active_player;
        let y = g.create_object_from_definition(&body(vec![]), actor, F);
        let target = match i {
            0 => AttackTarget::Player(A),
            1 => {
                let z = extra(&mut g, CardType::Planeswalker);
                g.add_counters(z, Loyalty, 3).unwrap();
                AttackTarget::Planeswalker(z)
            }
            2 => {
                let z = g.create_object_from_definition(
                    &simple(CardType::Battle, vec![Subtype::Siege]),
                    B,
                    F,
                );
                g.set_battle_protector(z, A);
                AttackTarget::Battle(z)
            }
            _ => AttackTarget::Player(B),
        };
        let mut combat = ironsmith::CombatState::default();
        combat.attackers.push(ironsmith::AttackerInfo {
            creature: y,
            target,
        });
        g.combat = Some(combat);
        let n = match c.id {
            52704 => {
                if i == 0 {
                    2
                } else {
                    0
                }
            }
            57670 => u32::from(i == 0),
            _ => 1,
        };
        assert_eq!(
            calc(&g, id).generic_mana_total(),
            base.generic_mana_total() - n
        );
        assert_eq!(
            g.object(id)
                .unwrap()
                .mana_cost_owned()
                .unwrap()
                .mana_value(),
            base.mana_value()
        );
        if c.id == 62900 {
            fund(&mut g, "CCCCR");
            assert!(alternate(&g, id).is_none());
            assert!(cast(&g, id).is_some());
        }
    }
}
fn locked(c: &Case) {
    let mut g = game();
    let mut donor = if c.id == 66366 {
        simple(Artifact, vec![])
    } else {
        CardDefinitionBuilder::new(CardId::new(), "Donor")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .flying()
            .build()
    };
    let mut ability = CardDefinitionBuilder::new(CardId::new(), "Tap")
        .card_types(vec![Artifact])
        .taps_for(Colorless)
        .build()
        .abilities
        .remove(0);
    let AbilityKind::Activated(a) = &mut ability.kind else {
        panic!()
    };
    a.mana_cost = TotalCost::from_costs(vec![Cost::tap(), Cost::sacrifice_self()]);
    donor.abilities.push(ability);
    let x = g.create_token_object_from_definition(&donor, A, F);
    g.remove_summoning_sickness(x);
    let d = match c.id {
        40339 => {
            live(&mut g, c);
            for _ in 0..2 {
                g.create_token_object_from_definition(&body(vec![]), A, F);
            }
            probe(vec![Instant], vec![], vec![Generic(4), Red])
        }
        47282 => {
            creature(&mut g, "Anchor", 2, 8);
            c.def.clone()
        }
        66366 => {
            let t = live(&mut g, c);
            g.add_counters(t, Loyalty, 4).unwrap();
            probe(vec![Creature], vec![], vec![Generic(2)])
        }
        67112 => {
            for _ in 0..2 {
                object(
                    &mut g,
                    &CardDefinitionBuilder::new(CardId::new(), "Bird")
                        .card_types(vec![Creature])
                        .power_toughness(PowerToughness::fixed(2, 2))
                        .flying()
                        .build(),
                    F,
                );
            }
            c.def.clone()
        }
        _ => unreachable!(),
    };
    let id = object(&mut g, &d, H);
    fund(
        &mut g,
        match c.id {
            40339 => "R",
            47282 => "U",
            67112 => "UU",
            _ => "",
        },
    );
    let mut h = g.clone();
    gone(&mut h, x);
    fund(&mut h, "C");
    assert!(cast(&h, id).is_none());
    let a = cast(&g, id).expect("discount before sacrificing source");
    super::myriad::act(&mut g, A, a, &mut First).unwrap();
    assert!(!g.battlefield.contains(&x));
    assert_eq!(g.players[0].mana_pool.total(), 0);
    assert_eq!(g.stack.len(), 1);
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "target" => target(c),
        "pay" => pay(c),
        "respond" => responding(c),
        "counter" => counter(c),
        "keyword" => keyword(c),
        "price" => price(c),
        "attack" => attack(c),
        "locked" => locked(c),
        _ => unreachable!(),
    }
}
