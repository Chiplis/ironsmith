//! Reachability, resolution and side effects of spells which counter other spells.
use super::*;
use ironsmith::{
    ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, ObjectKind,
    PriorityLoopState, PriorityResponse, StackEntry, Subtype, Target, TotalCost, TriggerQueue,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, DecisionContext, SelectOptionsContext, TargetsContext},
    game_loop::{
        CastStage, apply_decision_context_with_dm as auto,
        apply_priority_response_with_dm as answer, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
struct Decide(bool);
impl DecisionMaker for Decide {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(confirm) = c
            .options
            .iter()
            .find(|o| o.legal && o.description == "Confirm payment")
        {
            if self.0 {
                return vec![confirm.index];
            }
            if let Some(decline) = c
                .options
                .iter()
                .find(|o| o.legal && o.index != confirm.index)
            {
                return vec![decline.index];
            }
        }
        c.options
            .iter()
            .filter(|o| o.legal)
            .take(c.min.max(1))
            .map(|o| o.index)
            .collect()
    }
    fn decide_objects(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|i| i.legal)
            .take(if self.0 {
                c.max.unwrap_or(c.candidates.len())
            } else {
                c.min
            })
            .map(|i| i.id)
            .collect()
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        First.decide_targets(g, c)
    }
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Decide(yes))
        .unwrap()
        .expect_complete();
}
fn drain(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn fund(g: &mut GameState, p: PlayerId, d: &CardDefinition) {
    for pip in d.card.mana_cost.as_ref().unwrap().pips() {
        let (mana, n) = match pip[0] {
            ManaSymbol::Generic(x) => (ManaSymbol::Colorless, u32::from(x)),
            other => (other, 1),
        };
        g.player_mut(p).unwrap().mana_pool.add(mana, n);
    }
}
fn perform(g: &mut GameState, a: LegalAction, x: u32, kick: bool, targets: &[Target]) {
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
        let response = if !targets.is_empty() && matches!(&ctx, DecisionContext::Targets(_)) {
            Some(PriorityResponse::Targets(targets.to_vec()))
        } else if matches!(&ctx,DecisionContext::Number(n) if n.is_x_value) {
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
fn cast(
    g: &mut GameState,
    p: PlayerId,
    d: &CardDefinition,
    x: u32,
    kick: bool,
    targets: &[Target],
) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Hand);
    let stable = g.object(id).unwrap().stable_id;
    g.turn.priority_player = Some(p);
    let action = ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .expect("payable spell");
    perform(g, action, x, kick, targets);
    let id = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(id).unwrap().zone, Zone::Stack);
    id
}
fn boon(name: &str, n: u32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::from_generic(n))
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build()
}
fn body(name: &str) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 3))
        .mana_cost(ManaCost::from_generic(1))
        .build()
}
use super::myriad::fund as mana;
const BF: Zone = Zone::Battlefield;

fn named(route: &str, name: &str) -> CardDefinition {
    thread_local! {static CACHE:std::cell::RefCell<std::collections::HashMap<String,CardDefinition>>=Default::default();}
    CACHE.with(|v| {
        v.borrow_mut()
            .entry(route.to_owned())
            .or_insert_with(|| subject(&json!({"route":route,"faces":[name]})).remove(0))
            .clone()
    })
}
fn place(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, BF)
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, p).with_targets(ts));
    id
}
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let id = spell(g, d, A, vec![]);
    let k = g.object(id).unwrap().stable_id;
    resolve(g, true);
    drain(g);
    g.find_object_by_stable_id(k).unwrap()
}
fn ready(g: &mut GameState, x: ObjectId) -> Option<LegalAction> {
    g.turn.priority_player = Some(A);
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
}
fn activate(g: &mut GameState, x: ObjectId) {
    let a = ready(g, x).expect("legal activation");
    perform(g, a, 0, false, &[]);
}
fn can(g: &mut GameState, id: ObjectId, p: PlayerId) -> bool {
    g.turn.priority_player = Some(p);
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
}
const GY: Zone = Zone::Graveyard;
const EX: Zone = Zone::Exile;
fn put(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
fn sorcery(name: &str, n: u32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Sorcery])
        .mana_cost(ManaCost::from_generic(n))
        .with_spell_effect(vec![Effect::gain_life(2)])
        .build()
}
fn empty(g: &GameState) {
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
}
use Target::{Object as O, Player as P};
const LIB: Zone = Zone::Library;
fn land() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Island probe")
        .card_types(vec![CardType::Land])
        .build()
}
fn find(g: &GameState, z: Zone, n: &str) -> ObjectId {
    g.objects_in_zone(z)
        .into_iter()
        .find(|id| g.current_name(*id).as_deref() == Some(n))
        .unwrap_or_else(|| panic!("{n} missing in {z:?}"))
}
fn action(g: &mut GameState, id: ObjectId, x: u32, mana: bool) {
    g.turn.priority_player = Some(A);
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| match a {
            LegalAction::ActivateManaAbility { source, .. } => mana && *source == id,
            LegalAction::ActivateAbility { source, .. } => !mana && *source == id,
            _ => false,
        })
        .last()
        .expect("activation available");
    perform(g, a, x, false, &[]);
}
fn cancel(g: &mut GameState, id: ObjectId) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        src,
        B,
        vec![Effect::counter(ChooseSpec::SpecificObject(id))],
    ));
    resolve(g, false);
    assert!(!g.stack.iter().any(|e| e.object_id == id && !e.is_ability));
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| g.object(id).unwrap().kind == ObjectKind::Token)
        .collect()
}
const HAND: Zone = Zone::Hand;
fn remains(g: &GameState, id: ObjectId) -> bool {
    g.stack.iter().any(|e| !e.is_ability && e.object_id == id)
}
fn build(n: i32, st: Subtype) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![st])
        .power_toughness(PowerToughness::fixed(n, 6))
        .mana_cost(ManaCost::from_generic(1))
        .flying()
        .build()
}
fn respond(g: &mut GameState, c: &Case, ts: &[Target]) {
    fund(g, A, &c.def);
    cast(g, A, &c.def, 0, false, ts);
}
fn unless(c: &Case) {
    let mut g = game();
    let tax = match c.id {
        14258 | 11502 | 13560 | 51766 => 2,
        53549 | 42363 | 47576 | 55561 | 61643 => 3,
        15664 | 39432 | 24444 | 46431 => 4,
        28869 | 48509 | 53268 | 61333 => 0,
        _ => 1,
    };
    let mut ts = vec![];
    match c.id {
        15664 | 39432 => {
            for _ in 0..2 {
                place(&mut g, &build(2, Subtype::Bird));
            }
        }
        55561 => {
            place(&mut g, &build(2, Subtype::Wizard));
        }
        53268 => {
            ts.push(O(creature(&mut g, "Absent", 2, 3)));
        }
        11502 | 13560 | 51766 => {
            put(&mut g, &land(), GY);
        }
        50532 => {
            mana(&mut g, "1uw");
            let probe = put(&mut g, &c.def, HAND);
            assert!(!can(&mut g, probe, A));
        }
        _ => {}
    }
    put(&mut g, &land(), LIB);
    let id = spell(&mut g, &boon("Original", 3), B, vec![]);
    ts.push(O(id));
    match c.id {
        61643 | 61644 => {
            let src = place(&mut g, &c.def);
            activate(&mut g, src);
        }
        50531 | 50532 => {
            mana(&mut g, "1uw");
            cast(&mut g, A, &c.def, 0, true, &ts);
        }
        53268 | 42363 | 47576 => {
            mana(
                &mut g,
                match c.id {
                    53268 => "3gu",
                    42363 => "3ur",
                    _ => "3wu",
                },
            );
            cast(&mut g, A, &c.def, 3, false, &ts);
        }
        _ => respond(&mut g, c, &ts),
    }
    assert_eq!(g.stack.len(), 2);
    match c.id {
        53268 => {
            let O(v) = ts[0] else { unreachable!() };
            g.move_object_by_effect(v, GY).unwrap();
        }
        61333 => {
            let mut h = g.clone();
            creature(&mut h, "Larger", 4, 4);
            h.player_mut(B).unwrap().mana_pool.colorless = 4;
            resolve(&mut h, true);
            assert!(remains(&h, id));
            assert_eq!(h.player(B).unwrap().mana_pool.total(), 0);
        }
        11502 | 13560 | 51766 => {
            put(&mut g, &land(), GY);
        }
        _ => {}
    }
    for pay in [true, false] {
        let mut h = g.clone();
        h.player_mut(B).unwrap().mana_pool.colorless = tax;
        resolve(&mut h, pay);
        assert_eq!(remains(&h, id), pay, "offered {tax}, accepted {pay}");
        assert_eq!(
            h.player(B).unwrap().mana_pool.total(),
            if pay { 0 } else { tax as u32 }
        );
        match c.id {
            241 | 14258 | 24444 | 50531 | 50532 => {
                let t = tokens(&h);
                assert_eq!(t.len(), 1);
                assert_eq!(h.current_controller(t[0]), Some(A));
                assert_eq!(
                    h.current_power(t[0]),
                    Some(if matches!(c.id, 14258 | 24444) { 2 } else { 1 })
                );
                if c.id == 241 {
                    assert!(h.current_has_subtype(t[0], Subtype::Scion));
                }
            }
            46431 => assert_eq!(h.player(A).unwrap().life, 24),
            47576 => assert_eq!(h.player(A).unwrap().life, 23),
            42363 => assert_eq!(h.player(B).unwrap().life, 17),
            17400 | 28869 | 55215 | 55561 => assert_eq!(h.player(A).unwrap().hand.len(), 1),
            _ => {}
        }
    }
}
fn ion(g: &mut GameState, id: ObjectId, p: PlayerId, protected: bool) {
    let d = named("ionize", "Ionize");
    let other = if p == A { B } else { A };
    fund(g, other, &d);
    let life = g.player(p).unwrap().life;
    cast(g, other, &d, 0, false, &[O(id)]);
    assert_eq!(g.stack.last().unwrap().targets, vec![O(id)]);
    resolve(g, false);
    assert_eq!(g.player(p).unwrap().life, life - 2);
    assert_eq!(remains(g, id), protected);
}
fn immune(c: &Case) {
    if c.id == 5101 {
        for n in [4, 5] {
            let mut g = game();
            place(
                &mut g,
                &named("sphere-of-resistance", "Sphere of Resistance"),
            );
            mana(&mut g, if n == 4 { "5r" } else { "6r" });
            let id = cast(&mut g, A, &c.def, n, false, &[P(B)]);
            empty(&g);
            g.player_mut(B).unwrap().mana_pool.colorless = 1;
            ion(&mut g, id, A, n == 5);
        }
        return;
    }
    let mut g = game();
    let control = spell(&mut g, &body("Control"), B, vec![]);
    ion(&mut g, control, B, false);
    let ts = if matches!(c.id, 12436 | 39163) {
        vec![O(place(&mut g, &named("savannah-lions", "Savannah Lions")))]
    } else {
        vec![]
    };
    let id = spell(&mut g, &c.def, B, ts);
    if c.id == 56800 {
        put(&mut g, &body("Alternate"), HAND);
        spell(&mut g, &named("desertion", "Desertion"), A, vec![O(id)]);
        resolve(&mut g, true);
        assert!(remains(&g, id));
        assert!(g.battlefield.is_empty());
        let mut h = g.clone();
        spell(
            &mut h,
            &named("fold-into-aether", "Fold into Aether"),
            A,
            vec![O(id)],
        );
        h.create_object_from_definition(&body("Offered"), B, HAND);
        resolve(&mut h, true);
        find(&h, HAND, "Offered");
    }
    ion(&mut g, id, B, true);
    if c.id == 61379 {
        resolve(&mut g, true);
        for n in [4, 5] {
            let v = spell(&mut g, &build(n, Subtype::Bird), B, vec![]);
            ion(&mut g, v, B, n >= 5);
        }
    }
}
fn continuous(c: &Case) {
    let mut g = game();
    let kind = build(3, Subtype::Human);
    match c.id {
        8096 | 8097 | 72421 => {
            let x = spell(&mut g, &kind, A, vec![]);
            let d = c.faces.last().unwrap();
            let src = spell(&mut g, d, A, vec![]);
            let mut h = g.clone();
            ion(&mut h, if c.id == 72421 { src } else { x }, A, false);
            put(&mut g, &land(), LIB);
            resolve(&mut g, false);
            ion(&mut g, x, A, true);
        }
        11230 | 16771 => {
            let src = spell(&mut g, &c.def, A, vec![]);
            ion(&mut g, src, A, false);
            place(&mut g, &c.def);
            let x = spell(&mut g, &kind, A, vec![]);
            ion(&mut g, x, A, true);
        }
        14572 => {
            let src = place(&mut g, &c.def);
            let d = CardDefinitionBuilder::new(CardId::new(), "Flash")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(2, 3))
                .mana_cost(ManaCost::from_generic(2))
                .flash()
                .build();
            mana(&mut g, "1");
            let x = cast(&mut g, A, &d, 0, false, &[]);
            empty(&g);
            ion(&mut g.clone(), x, A, true);
            g.move_object_by_effect(src, GY).unwrap();
            ion(&mut g, x, A, false);
        }
        17822 | 17823 => {
            let x = enter(&mut g, &c.def);
            activate(&mut g, x);
            resolve(&mut g, true);
            mana(&mut g, "1");
            for _ in 0..2 {
                let id = cast(&mut g, A, &kind, 0, false, &[]);
                ion(&mut g, id, A, true);
                resolve(&mut g, false);
            }
        }
        25584 | 61582 => {
            place(&mut g, &c.def);
            for p in [A, B] {
                let x = spell(&mut g, &kind, p, vec![]);
                ion(&mut g, x, p, true);
            }
            if c.id == 61582 {
                let src = place(
                    &mut g,
                    &named("traveling-philosopher", "Traveling Philosopher"),
                );
                g.push_to_stack(StackEntry::ability(src, A, vec![Effect::gain_life(2)]));
                let d = named("stifle", "Stifle");
                fund(&mut g, B, &d);
                let target = g.stack.last().unwrap().target_id();
                cast(&mut g, B, &d, 0, false, &[O(target)]);
                resolve(&mut g, false);
                assert!(g.stack.last().unwrap().is_ability);
            }
        }
        56364..=56366 => {
            let n = if c.id == 56364 { 2 } else { 1 };
            for _ in 0..n {
                let x = spell(&mut g, &c.def, A, vec![]);
                ion(&mut g, x, A, true);
                resolve(&mut g, false);
            }
            let id = if c.id == 56366 {
                place(&mut g, &named("garruk-s-horde", "Garruk's Horde"));
                let v = put(&mut g, &kind, LIB);
                g.turn.priority_player = Some(A);
                mana(&mut g, "1");
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==v))
                    .unwrap();
                perform(&mut g, a, 0, false, &[]);
                g.stack[0].object_id
            } else {
                mana(&mut g, "1");
                cast(&mut g, A, &kind, 0, false, &[])
            };
            ion(&mut g, id, A, true);
            resolve(&mut g, false);
            let v = find(&g, BF, "Witness");
            assert_eq!(g.counter_count(v, CounterType::PlusOnePlusOne), n);
            let id = spell(&mut g, &kind, A, vec![]);
            ion(&mut g, id, A, false);
        }
        61380 | 61381 => {
            place(&mut g, &c.def);
            place(&mut g, &named("glorious-anthem", "Glorious Anthem"));
            let id = spell(&mut g, &build(4, Subtype::Human), A, vec![]);
            ion(&mut g, id, A, false);
            for _ in 0..5 {
                put(&mut g, &land(), HAND);
            }
            let id = spell(&mut g, &named("maro", "Maro"), A, vec![]);
            ion(&mut g, id, A, true);
        }
        _ => unreachable!(),
    }
}
fn cavern(c: &Case) {
    let d = CardDefinitionBuilder::new(CardId::new(), "Shape")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .with_ability(ironsmith::Ability::static_ability(
            ironsmith::StaticAbility::changeling(),
        ))
        .mana_cost(ManaCost::new())
        .kicker(TotalCost::mana(ManaCost::from_generic(1)))
        .build();
    for use_it in [false, true] {
        let mut g = game();
        let src = enter(&mut g, &c.def);
        if use_it {
            action(&mut g, src, 0, true);
        } else {
            mana(&mut g, "1");
        }
        let id = cast(&mut g, A, &d, 0, true, &[]);
        empty(&g);
        ion(&mut g, id, A, use_it);
    }
}
fn target(c: &Case) {
    for remove in [false, true] {
        let mut g = game();
        for _ in 0..2 {
            put(&mut g, &land(), LIB);
        }
        let land_only = c.id == 65646;
        let player = matches!(c.id, 47474 | 50704);
        let v = if land_only {
            place(&mut g, &land())
        } else {
            creature(&mut g, "Recipient", 2, 3)
        };
        let d = if land_only {
            named("stone-rain", "Stone Rain")
        } else {
            named("forked-bolt", "Forked Bolt")
        };
        let ts = if land_only {
            vec![O(v)]
        } else {
            vec![if player { P(A) } else { P(B) }, O(v)]
        };
        let id = spell(&mut g, &d, B, ts);
        if c.id == 59450 {
            let src = place(&mut g, &c.def);
            mana(&mut g, "u");
            activate(&mut g, src);
        } else {
            respond(&mut g, c, &[O(id)]);
        }
        if remove {
            g.move_object_by_effect(v, GY).unwrap();
        }
        resolve(&mut g, false);
        let fail = remove && !player;
        assert_eq!(remains(&g, id), fail);
        if matches!(c.id, 12797 | 65646) {
            assert_eq!(
                g.player(A).unwrap().hand.len(),
                if fail {
                    0
                } else if land_only {
                    2
                } else {
                    1
                }
            );
        }
    }
}
fn partial(c: &Case) {
    for variant in 0..=2 {
        let mut g = game();
        let id = spell(
            &mut g,
            &boon("Original", 2),
            if c.id == 50910 { A } else { B },
            vec![],
        );
        match c.id {
            17976 => {
                let x = spell(&mut g, &boon("Later", 1), B, vec![]);
                respond(&mut g, c, &[O(id), O(x)]);
                if variant == 1 {
                    cancel(&mut g, x);
                } else if variant == 2 {
                    cancel(&mut g, id);
                }
                resolve(&mut g, false);
                assert!(g.stack.is_empty());
            }
            39679 | 39680 | 50909 | 50910 => {
                let hand = c.id < 40000;
                if hand {
                    let mut h = g.clone();
                    fund(&mut h, A, &c.def);
                    let probe = put(&mut h, &c.def, HAND);
                    assert!(!can(&mut h, probe, A));
                }
                let x = put(&mut g, &body("Second"), if hand { BF } else { GY });
                respond(&mut g, c, &[O(id), O(x)]);
                assert_eq!(g.stack.last().unwrap().targets, vec![O(id), O(x)]);
                if variant == 1 {
                    g.move_object_by_effect(x, EX).unwrap();
                } else if variant == 2 {
                    cancel(&mut g, id);
                }
                resolve(&mut g, true);
                assert!(g.stack.is_empty());
                find(
                    &g,
                    if variant == 1 {
                        EX
                    } else if hand {
                        HAND
                    } else {
                        LIB
                    },
                    "Second",
                );
                find(&g, GY, "Original");
            }
            53768 => {
                respond(&mut g, c, &[O(id)]);
                assert_eq!(g.stack.last().unwrap().targets, vec![O(id)]);
                let v = place(&mut g, &land());
                g.tap(v);
                resolve(&mut g, true);
                assert!(!g.is_tapped(v));
                assert!(g.stack.is_empty());
            }
            71432 => {
                let x = creature(&mut g, "Leading", 1, 2);
                respond(&mut g, c, &[O(id)]);
                if variant == 1 {
                    g.move_object_by_effect(x, EX).unwrap();
                } else if variant == 2 {
                    g.create_object_from_definition(&body("Tie"), B, BF);
                }
                resolve(&mut g, true);
                assert_eq!(remains(&g, id), variant != 0);
            }
            _ => unreachable!(),
        }
    }
}
fn creature_response(c: &Case) {
    let mut g = game();
    if matches!(c.id, 22590 | 52544 | 69509 | 2605) {
        if c.id == 2605 {
            for _ in 0..8 {
                g.create_object_from_definition(&land(), B, GY);
            }
            spell(&mut g, &boon("Wrong", 0), B, vec![]);
        }
        if c.id == 52544 {
            creature(&mut g, "Suspect", 2, 2);
        }
        let mut h = g.clone();
        fund(&mut h, A, &c.def);
        let id = put(&mut h, &c.def, HAND);
        assert!(!can(&mut h, id, A));
    }
    if c.id == 73855 {
        fund(&mut g, A, &c.def);
        cast(&mut g, A, &c.def, 0, false, &[]);
        resolve(&mut g, false);
        drain(&mut g);
        assert!(g.stack.is_empty());
        find(&g, BF, &c.name);
        return;
    }
    let d = match c.id {
        21385 => {
            g.create_object_from_definition(&named("glorious-anthem", "Glorious Anthem"), B, BF);
            build(4, Subtype::Bird)
        }
        21387 => {
            for _ in 0..5 {
                g.create_object_from_definition(&land(), B, HAND);
            }
            named("maro", "Maro")
        }
        16708 | 16709 => named("myojin-of-cryptic-dreams", "Myojin of Cryptic Dreams"),
        _ => body("Original"),
    };
    let id = if matches!(c.id, 16708 | 16709) {
        g.turn.active_player = B;
        fund(&mut g, B, &d);
        cast(&mut g, B, &d, 0, false, &[])
    } else {
        spell(&mut g, &d, if c.id == 24613 { A } else { B }, vec![])
    };
    if c.id == 18283 {
        let src = enter(&mut g, &c.def);
        assert_eq!(g.stack.last().unwrap().targets, vec![O(id)]);
        g.move_object_by_effect(src, EX).unwrap();
    } else {
        if c.id == 24613 {
            put(&mut g, &body("Replacement"), HAND);
        }
        respond(&mut g, c, &[O(id)]);
    }
    resolve(&mut g, true);
    assert!(!remains(&g, id));
    match c.id {
        16708 | 16709 => {
            let v = find(&g, BF, &d.card.name);
            assert_eq!(g.current_controller(v), Some(A));
            assert_eq!(g.counter_count(v, CounterType::Indestructible), 0);
            assert!(g.player(B).unwrap().graveyard.is_empty());
        }
        21385 | 21387 => assert_eq!(
            g.player(B).unwrap().life,
            if c.id == 21385 { 16 } else { 15 }
        ),
        24613 => {
            find(&g, BF, "Replacement");
        }
        63960 => {
            let t = tokens(&g);
            assert_eq!(t.len(), 1);
            assert_eq!(g.current_controller(t[0]), Some(A));
        }
        22590 => assert_eq!(g.player(A).unwrap().life, 25),
        _ => {}
    }
}
fn conditional(c: &Case) {
    for n in [1, 2] {
        let mut g = game();
        if c.id == 13533 {
            place(&mut g, &c.def);
            let d = named("blaze", "Blaze");
            put(&mut g, &d, LIB);
            g.turn.active_player = B;
            g.player_mut(B).unwrap().mana_pool.red = 1;
            g.player_mut(B).unwrap().mana_pool.colorless = n - 1;
            let x = cast(&mut g, B, &d, n as u32 - 1, false, &[P(A)]);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, true);
            assert_eq!(remains(&g, x), n != 1);
        } else if c.id == 17408 {
            let x = spell(&mut g, &boon("Original", 2), B, vec![]);
            mana(&mut g, "2uu");
            cast(&mut g, A, &c.def, n as u32, false, &[O(x)]);
            resolve(&mut g, true);
            assert_eq!(remains(&g, x), n != 2);
        } else {
            let d = CardDefinitionBuilder::new(CardId::new(), "Kicked")
                .card_types(vec![CardType::Instant])
                .mana_cost(ManaCost::from_generic(1))
                .kicker(TotalCost::mana(ManaCost::from_generic(2)))
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            g.player_mut(B).unwrap().mana_pool.colorless = 3;
            let x = cast(&mut g, B, &d, 0, n == 2, &[]);
            mana(&mut g, "1u");
            cast(&mut g, A, &c.def, 1, false, &[O(x)]);
            resolve(&mut g, true);
            assert!(!remains(&g, x));
        }
    }
}
fn remove(c: &Case) {
    let mut g = game();
    if matches!(c.id, 29315..=29318) {
        let d = named("ionize", "Ionize");
        let mut ordinary = game();
        let original = spell(&mut ordinary, &sorcery("Original", 1), B, vec![]);
        fund(&mut ordinary, A, &d);
        cast(&mut ordinary, A, &d, 0, false, &[O(original)]);
        resolve(&mut ordinary, false);
        assert_eq!(ordinary.player(B).unwrap().life, 18);
        assert_eq!(ordinary.player(B).unwrap().graveyard.len(), 1);
        place(&mut g, &c.def);
        let id = spell(&mut g, &sorcery("Original", 1), B, vec![]);
        fund(&mut g, A, &d);
        cast(&mut g, A, &d, 0, false, &[O(id)]);
        for accept in [false, true] {
            let mut h = g.clone();
            resolve(&mut h, accept);
            assert!(!remains(&h, id));
            assert_eq!(h.player(B).unwrap().life, 18,
                "Ionize must damage the original controller (accept={accept}, A life={}, stack={})",
                h.player(A).unwrap().life, h.stack.len());
            assert!(h.player(B).unwrap().graveyard.is_empty());
            if accept {
                assert_eq!(h.stack.len(), 1);
                assert_eq!(h.stack[0].controller, A);
                resolve(&mut h, false);
                assert_eq!(h.player(A).unwrap().life, 22);
            } else {
                let ex = find(&h, EX, "Original");
                mana(&mut h, "1");
                assert!(!can(&mut h, ex, A));
            }
        }
        return;
    }
    let shell = matches!(c.id, 58358 | 58359);
    let x = g.create_object_from_definition(&named("banefire", "Banefire"), B, Zone::Stack);
    g.object_mut(x).unwrap().x_value = Some(5);
    g.push_to_stack(StackEntry::new(x, B).with_x(5).with_targets(vec![P(A)]));
    if shell {
        let src = place(&mut g, &c.def);
        mana(&mut g, "3");
        let mut h = g.clone();
        h.stack[0].targets = vec![P(B)];
        // Sacrifice-and-cast is a distinct activation that needs no target.
        let first = |g: &mut GameState| {
            g.turn.priority_player = Some(A);
            ironsmith::compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index:0,..} if *source==src))
        };
        assert!(first(&mut h).is_none());
        let a = first(&mut g).expect("can exile spell targeting controller");
        perform(&mut g, a, 0, false, &[O(x)]);
    } else if c.id == 68636 {
        spell(&mut g, &c.def, A, vec![]);
    } else {
        for _ in 0..2 {
            put(&mut g, &land(), LIB);
        }
        let mut ts = vec![O(x)];
        if c.id == 35202 {
            ts.push(P(B));
        }
        spell(&mut g, c.faces.last().unwrap(), A, ts);
    }
    resolve(&mut g, false);
    assert!(!remains(&g, x));
    assert_eq!(
        g.player(A).unwrap().life,
        if c.id == 35202 { 24 } else { 20 }
    );
    find(
        &g,
        if shell || c.id == 68636 { EX } else { HAND },
        "Banefire",
    );
}
fn search(c: &Case) {
    let mut g = game();
    let d = boon("Original", 2);
    let id = match c.id {
        66224 | 68481 => {
            let pair = subject(
                &json!({"route":"flamescroll-celebrant-revel-in-silence","faces":["Flamescroll Celebrant","Revel in Silence"]}),
            );
            for f in &pair {
                g.register_linked_face_definition(f);
            }
            for _ in 0..5 {
                g.create_object_from_definition(&pair[0], B, LIB);
            }
            let v = g.create_object_from_definition(&pair[0], B, HAND);
            g.player_mut(B).unwrap().mana_pool.white = 2;
            g.turn.priority_player = Some(B);
            let a=ironsmith::compute_legal_actions(&g,B).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..} if *spell_id==v&&matches!(casting_method.origin_method(),ironsmith::CastingMethod::SplitOtherHalf))).unwrap();
            perform(&mut g, a, 0, false, &[]);
            let id = g.stack[0].object_id;
            assert_eq!(g.current_name(id).as_deref(), Some("Revel in Silence"));
            id
        }
        34233 => {
            put(&mut g, &land(), GY);
            put(&mut g, &body("Artifact creature"), GY);
            let v = sorcery("Original", 1);
            put(&mut g, &v, LIB);
            spell(&mut g, &v, A, vec![])
        }
        68482 | 68483 => {
            for _ in 0..6 {
                g.create_object_from_definition(&d, B, LIB);
            }
            if c.id == 68482 {
                spell(&mut g, &d, B, vec![])
            } else {
                spell(
                    &mut g,
                    &named("volcanic-fallout", "Volcanic Fallout"),
                    B,
                    vec![],
                )
            }
        }
        _ => {
            if c.id == 66223 {
                g.create_object_from_definition(&d, B, LIB);
            }
            spell(&mut g, &d, B, vec![])
        }
    };
    respond(&mut g, c, &[O(id)]);
    resolve(&mut g, true);
    assert_eq!(remains(&g, id), c.id == 68483);
    match c.id {
        17461 => {
            find(&g, EX, "Original");
            assert!(g.player(B).unwrap().graveyard.is_empty());
        }
        66223 | 34233 => assert_eq!(g.objects_in_zone(EX).len(), 2),
        66224 => {
            find(&g, GY, "Flamescroll Celebrant");
            assert!(g.objects_in_zone(EX).is_empty());
        }
        68481 => {
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].controller, B);
            find(&g, GY, "Flamescroll Celebrant");
        }
        68482 => {
            assert!(g.stack.is_empty());
            assert!(g.objects_in_zone(EX).is_empty());
            assert_eq!(
                g.player(B).unwrap().library.len() + g.player(B).unwrap().graveyard.len(),
                7
            );
        }
        68483 => {
            assert_eq!(g.stack.len(), 2);
            assert_eq!(
                g.current_name(g.stack[1].object_id).as_deref(),
                Some("Original")
            );
            assert!((1..=3).contains(&g.player(B).unwrap().graveyard.len()));
        }
        _ => unreachable!(),
    }
}
fn oncast(c: &Case) {
    match c.id {
        45898 | 52700 => {
            let mut g = game();
            place(&mut g, &c.def);
            put(&mut g, &land(), LIB);
            let x = cast(&mut g, A, &boon("Original", 0), 0, false, &[]);
            assert_eq!(g.stack.len(), 2);
            cancel(&mut g, x);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        42276 | 42278 => {
            for same in [false, true] {
                let mut g =
                    GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
                g.turn.active_player = A;
                g.turn.phase = Phase::FirstMain;
                g.turn.turn_number = 2;
                g.turn.step = None;
                let id = put(&mut g, &c.def, HAND);
                for p in [B, PlayerId(2), PlayerId(3)] {
                    cast(
                        &mut g,
                        if same { B } else { p },
                        &boon("Earlier", 0),
                        0,
                        false,
                        &[],
                    );
                }
                assert_eq!(g.stack.len(), 3);
                assert_eq!(can(&mut g, id, A), same);
            }
        }
        _ => {
            let mut g = game();
            let victim = creature(&mut g, "Recipient", 2, 8);
            let (d, ts) = if c.id == 31718 {
                place(&mut g, &c.def);
                mana(&mut g, "3u");
                (body("Relic"), vec![])
            } else {
                g.add_player_counters_with_source(A, CounterType::Energy, 3, None, None)
                    .unwrap();
                mana(&mut g, "1r");
                (c.def.clone(), vec![O(victim)])
            };
            let x = cast(&mut g, A, &d, 0, true, &ts);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, false);
            assert_eq!(g.stack.len(), 2);
            let other = g.stack[1].object_id;
            assert_eq!(g.object(other).unwrap().kind, ObjectKind::SpellCopy);
            for (gone, kept) in [(x, other), (other, x)] {
                let mut h = g.clone();
                cancel(&mut h, gone);
                assert!(remains(&h, kept));
                resolve(&mut h, false);
                if c.id == 52939 {
                    assert_eq!(h.damage_on(victim), 3);
                } else {
                    find(&h, BF, "Relic");
                    assert_eq!(tokens(&h).len(), usize::from(kept == other));
                }
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "unless" => unless(c),
        "immune" => immune(c),
        "continuous" => continuous(c),
        "mana" => cavern(c),
        "target" => target(c),
        "partial" => partial(c),
        "creature" => creature_response(c),
        "conditional" => conditional(c),
        "remove" => remove(c),
        "search" => search(c),
        "cast" => oncast(c),
        _ => unreachable!(),
    }
}
