//! Distinguish a spell, its cast triggers, and independently resolving copies.
use super::*;
use ironsmith::{
    Ability, AbilityKind, ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol,
    ObjectFilter, ObjectKind, PlayerFilter, PriorityLoopState, PriorityResponse, StackEntry,
    StaticAbility, Target, TotalCost, TriggerQueue,
    costs::Cost,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, DecisionContext, SelectOptionsContext, TargetsContext},
    game_loop::{
        CastStage, apply_decision_context_with_dm as auto,
        apply_priority_response_with_dm as answer, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    grant_registry::{GrantSource, PlayFromConstraints},
    triggers::Trigger,
};
struct Decide(bool);
impl DecisionMaker for Decide {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        c.options
            .iter()
            .filter(|o| o.legal)
            .take(c.min.max(1))
            .map(|o| o.index)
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
fn grant(g: &mut GameState, id: ObjectId, p: PlayerId, zone: Zone) {
    let src = creature(g, "Permission", 1, 2);
    g.effect_store.grant_registry.grant_play_from_to_card(
        id,
        zone,
        p,
        PlayFromConstraints::default(),
        GrantSource::Effect {
            source_id: src,
            expires_end_of_turn: 2,
        },
    );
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
use ironsmith::object::AttachmentTarget;
const BF: Zone = Zone::Battlefield;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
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
    perform(g, a, 0, false);
}
fn pass(g: &mut GameState, yes: bool) -> TriggerQueue {
    let mut s = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    for _ in 0..2 {
        answer(
            g,
            &mut q,
            &mut s,
            &PriorityResponse::PriorityAction(LegalAction::PassPriority),
            &mut Decide(yes),
        )
        .unwrap();
    }
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn copy(g: &mut GameState, x: ObjectId, n: i32) -> TriggerQueue {
    let src = creature(g, "Copy", 1, 2);
    g.push_to_stack(StackEntry::ability(
        src,
        A,
        vec![Effect::copy_spell_n(ChooseSpec::SpecificObject(x), n)],
    ));
    let q = pass(g, true);
    assert_eq!(g.stack.len(), 1 + n as usize);
    assert_eq!(g.stack[0].object_id, x);
    for e in &g.stack[1..] {
        assert_eq!(g.object(e.object_id).unwrap().kind, ObjectKind::SpellCopy);
    }
    q
}
fn prior(g: &mut GameState) {
    let id = cast(g, A, &boon("Earlier", 0), 0, false);
    cancel(g, id);
}
fn watcher(g: &mut GameState) -> ObjectId {
    place(
        g,
        &CardDefinitionBuilder::new(CardId::new(), "Watcher")
            .card_types(vec![CardType::Artifact])
            .with_trigger(
                Trigger::spell_cast(None, PlayerFilter::Any),
                vec![Effect::gain_life(1)],
            )
            .build(),
    )
}
fn can(g: &mut GameState, id: ObjectId, p: PlayerId) -> bool {
    g.turn.priority_player = Some(p);
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
}
fn reply(g: &GameState, p: PlayerId) {
    let mut h = g.clone();
    let i = h.create_object_from_definition(&boon("Reply", 0), p, Zone::Hand);
    assert!(can(&mut h, i, p));
}
fn tapspell(filter: ObjectFilter) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Tap")
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::new())
        .with_spell_effect(vec![Effect::tap(ChooseSpec::target(ChooseSpec::Object(
            filter,
        )))])
        .build()
}
struct Pick {
    yes: bool,
    targets: Vec<Vec<Target>>,
    skip: usize,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, b: &BooleanContext) -> bool {
        if self.skip > 0 {
            self.skip -= 1;
            return b.can_accept;
        }
        self.yes && b.can_accept
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.targets.is_empty() {
            return First.decide_targets(g, c);
        }
        let ts = self.targets.remove(0);
        for t in &ts {
            assert!(c.requirements.iter().any(|r| r.legal_targets.contains(t)));
        }
        ts
    }
    fn decide_objects(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|a| a.legal)
            .take(if self.yes || self.skip > 0 {
                c.min.max(1)
            } else {
                c.min
            })
            .map(|a| a.id)
            .collect()
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        Decide(self.yes).decide_options(g, c)
    }
}
fn pick(g: &mut GameState, ts: Vec<Vec<Target>>) {
    resolve_stack_entry_with(
        g,
        &mut Pick {
            yes: true,
            targets: ts,
            skip: 0,
        },
    )
    .unwrap()
    .expect_complete();
}
fn hand(c: &Case) {
    let reversal = c.id > 50000;
    for allowed in [true, false] {
        let mut g = game();
        let mut b = CardDefinitionBuilder::new(CardId::new(), "Hand spell")
            .card_types(vec![CardType::Sorcery])
            .mana_cost(ManaCost::from_generic(6))
            .with_spell_effect(vec![Effect::gain_life(4)]);
        if c.id == 53708 {
            b = b
                .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::X, ManaSymbol::Red]))
                .additional_cost(TotalCost::from_cost(Cost::life(2)));
        }
        let d = match c.id {
            53706 | 42281 => {
                tapspell(ObjectFilter::creature().controlled_by(PlayerFilter::Opponent))
            }
            42284 if !allowed => named("mandate-of-peace", "Mandate of Peace"),
            _ => b.build(),
        };
        if allowed && matches!(c.id, 53706 | 42281) {
            g.create_object_from_definition(&body("Target"), B, BF);
        }
        if c.id == 53705 {
            let p = if allowed { A } else { B };
            spell(&mut g, &named("silence", "Silence"), p, vec![]);
            resolve(&mut g, true);
        }
        let x = g.create_object_from_definition(&d, B, Zone::Hand);
        let key = g.object(x).unwrap().stable_id;
        if reversal {
            spell(&mut g, &c.def, A, vec![Target::Player(B)]);
        } else {
            enter(&mut g, &c.def);
            assert_eq!(g.stack[0].targets, vec![Target::Player(B)]);
        }
        if c.id == 42279 {
            reply(&g, A);
            reply(&g, B);
        }
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(ironsmith::Step::BeginCombat);
        if c.id == 42284 {
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(ironsmith::Step::Upkeep);
        }
        if c.id == 53709 && !allowed {
            let mut h = g.clone();
            resolve_stack_entry_with(
                &mut h,
                &mut Pick {
                    yes: false,
                    skip: 1,
                    targets: vec![],
                },
            )
            .unwrap()
            .expect_complete();
            assert!(h.stack.is_empty());
            assert!(h.player(B).unwrap().hand.contains(&x));
        }
        let decline = !allowed && !matches!(c.id, 53705 | 53706 | 42281 | 42284);
        resolve_stack_entry_with(
            &mut g,
            &mut Pick {
                yes: !decline,
                skip: 0,
                targets: vec![],
            },
        )
        .unwrap()
        .expect_complete();
        assert_eq!(g.stack.len(), usize::from(allowed));
        assert_eq!(g.player(B).unwrap().hand.contains(&x), reversal || !allowed);
        if allowed {
            let top = &g.stack[0];
            assert_eq!(top.controller, A);
            if reversal {
                assert_ne!(g.object(top.object_id).unwrap().stable_id, key);
            } else {
                assert_eq!(g.object(top.object_id).unwrap().stable_id, key);
            }
            assert_eq!(
                g.cast_origin_snapshot(top.object_id).unwrap().zone,
                Zone::Hand
            );
            if c.id == 53708 {
                assert_eq!(top.x_value.unwrap_or(0), 0);
                assert_eq!(g.player(A).unwrap().life, 18);
            }
            if c.id == 42279 {
                reply(&g, A);
                reply(&g, B);
            }
            resolve(&mut g, true);
            if !matches!(c.id, 53706 | 42281) {
                assert_eq!(
                    g.player(A).unwrap().life,
                    if c.id == 53708 { 22 } else { 24 }
                );
            }
            if !reversal {
                assert!(
                    g.player(B)
                        .unwrap()
                        .graveyard
                        .contains(&g.find_object_by_stable_id(key).unwrap())
                );
            }
        } else {
            assert!(!can(&mut g, x, A));
        }
    }
}
fn chain(c: &Case) {
    let lightning = c.id < 10566;
    for paid in [false, true] {
        let mut g = game();
        let host = g.create_object_from_definition(&body("Host"), B, BF);
        let target = if lightning && c.id != 10562 {
            Target::Player(B)
        } else {
            Target::Object(host)
        };
        if lightning {
            // Preserve the cast record and target assignments for the
            // payment and the copy made during the spell's own resolution.
            let card = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, A, &c.def);
            let action = ironsmith::compute_legal_actions(&g, A).unwrap().into_iter()
                .find(|a| matches!(a, LegalAction::CastSpell { spell_id, .. } if *spell_id == card))
                .expect("spell can be announced");
            super::myriad::act(&mut g, A, action, &mut Pick {
                yes: true, targets: vec![vec![target]], skip: 0,
            }).unwrap();
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].targets, vec![target]);
        } else {
            spell(&mut g, &c.def, A, vec![target]);
        }
        if c.id == 10562 && !paid {
            g.move_object_by_effect(host, Zone::Graveyard).unwrap();
        }
        let watch = watcher(&mut g);
        let pool = &mut g.player_mut(B).unwrap().mana_pool;
        if paid || c.id == 10562 {
            if lightning {
                pool.red = 2;
            } else {
                pool.blue = 1;
                pool.colorless = 2;
            }
        }
        let q = pass(&mut g, true);
        assert!(!q.entries.iter().any(|t| t.source == watch));
        assert_eq!(g.stack.len(), usize::from(paid));
        if !paid {
            continue;
        }
        let top = &g.stack[0];
        assert_eq!(top.controller, B);
        assert_eq!(g.object(top.object_id).unwrap().kind, ObjectKind::SpellCopy);
        assert_eq!(g.player(B).unwrap().mana_pool.total(), 0);
        reply(&g, A);
        if c.id == 10567 {
            let id = top.object_id;
            mana(&mut g, "uu");
            let counter = g.create_object_from_definition(
                &named("counterspell", "Counterspell"),
                A,
                Zone::Hand,
            );
            assert!(can(&mut g, counter, A));
            cancel(&mut g, id);
        } else if c.id == 10570 {
            let p = &mut g.player_mut(B).unwrap().mana_pool;
            p.blue = 1;
            p.colorless = 2;
            resolve(&mut g, true);
            assert_eq!(g.stack.len(), 1);
        } else if lightning && c.id != 10562 {
            assert_eq!(g.player(B).unwrap().life, 17);
            let p = match top.targets[0] {
                Target::Player(p) => Some(p),
                _ => None,
            };
            resolve(&mut g, false);
            if let Some(p) = p {
                assert_eq!(g.player(p).unwrap().life, if p == B { 14 } else { 17 });
            }
        } else if !lightning {
            assert!(g.is_tapped(host));
            // Chain Stasis makes a fresh tap/untap decision for each copy.
            // The default first-option decision would choose tap twice.
            struct Untap;
            impl DecisionMaker for Untap {
                fn decide_boolean(&mut self, _: &GameState, b: &BooleanContext) -> bool {
                    b.can_accept
                }
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    if let Some(o) = c
                        .options
                        .iter()
                        .find(|o| o.legal && o.description.to_lowercase().contains("untap"))
                    {
                        vec![o.index]
                    } else {
                        Decide(true).decide_options(g, c)
                    }
                }
            }
            assert_eq!(g.stack[0].targets, vec![Target::Object(host)]);
            resolve_stack_entry_with(&mut g, &mut Untap)
                .unwrap()
                .expect_complete();
            assert!(!g.is_tapped(host));
        }
    }
}
fn watch(c: &Case) {
    let mut g = game();
    let src = place(&mut g, &c.def);
    let d = boon("Copied", 0);
    if c.id == 3868 {
        let ex = g.create_object_from_definition(&d, A, Zone::Exile);
        for yes in [false, true] {
            let mut h = g.clone();
            h.push_to_stack(StackEntry::ability(
                src,
                A,
                vec![Effect::cast_encoded_card_copy(ex)],
            ));
            let q = pass(&mut h, yes);
            assert_eq!(h.stack.len(), usize::from(yes));
            assert_eq!(
                q.entries.iter().filter(|t| t.source == src).count(),
                usize::from(yes)
            );
        }
        return;
    }
    if matches!(c.id, 6952 | 6954) {
        g.tap(src);
        let x = spell(&mut g, &d, A, vec![]);
        let q = copy(&mut g, x, 1);
        assert!(q.entries.is_empty());
        assert!(g.is_tapped(src));
        resolve(&mut g, true);
        resolve(&mut g, true);
        let p = g.calculated_power(src).unwrap();
        let id = cast(&mut g, A, &d, 0, false);
        assert_eq!(g.stack.len(), 2);
        resolve(&mut g, true);
        assert_eq!(g.stack[0].object_id, id);
        assert!(!g.is_tapped(src));
        assert_eq!(g.calculated_power(src), Some(p + 1));
        return;
    }
    let veyran = c.id >= 72879;
    let second = if veyran {
        Some(place(
            &mut g,
            &named("archmage-emeritus", "Archmage Emeritus"),
        ))
    } else {
        None
    };
    if veyran {
        let mut h = g.clone();
        cast(&mut h, A, &d, 0, false);
        for source in [src, second.unwrap()] {
            assert_eq!(h.stack.iter().filter(|e| e.object_id == source).count(), 2);
        }
    }
    let p = if c.id == 17837 { B } else { A };
    let x = spell(&mut g, &d, p, vec![]);
    let n = if matches!(c.id, 35792 | 17837 | 72880) {
        1
    } else {
        3
    };
    let mut q = copy(&mut g, x, n);
    if c.id == 17837 {
        assert_eq!(g.object(x).unwrap().owner, B);
        assert_eq!(g.object(g.stack[1].object_id).unwrap().owner, A);
        assert_eq!(g.stack[1].controller, A);
        assert!(q.entries.is_empty());
        return;
    }
    let mult = n as usize * if veyran { 2 } else { 1 };
    assert_eq!(q.entries.iter().filter(|t| t.source == src).count(), mult);
    if let Some(second) = second {
        assert_eq!(
            q.entries.iter().filter(|t| t.source == second).count(),
            mult
        );
    }
    if matches!(c.id, 35792 | 35795) {
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        for remove in [false, true] {
            let mut h = g.clone();
            if remove {
                let id = h.stack[1].object_id;
                cancel(&mut h, id);
            }
            for _ in 0..n {
                assert_eq!(h.stack.last().unwrap().object_id, src);
                resolve(&mut h, true);
            }
            assert_eq!(h.counter_count(src, PLUS), n as u32);
            assert_eq!(h.player(A).unwrap().life, 20);
        }
    }
}
fn storm(c: &Case) {
    if matches!(c.id, 19434 | 19440) {
        for n in 1..=5 {
            let mut g = game();
            for _ in 0..n {
                place(&mut g, &c.def);
            }
            let id = cast(&mut g, A, &boon("Colorless", 0), 0, false);
            assert_eq!(g.stack.len(), 1 + n * n);
            let watch = watcher(&mut g);
            for _ in 0..n * n {
                let q = pass(&mut g, true);
                assert!(!q.entries.iter().any(|t| t.source == watch));
                assert_eq!(
                    g.object(g.stack.last().unwrap().object_id).unwrap().kind,
                    ObjectKind::SpellCopy
                );
                resolve(&mut g, false);
            }
            assert_eq!(g.stack[0].object_id, id);
            assert_eq!(g.player(A).unwrap().life, 20 + (n * n) as i32);
        }
        return;
    }
    let mut g = game();
    prior(&mut g);
    let d = if c.id == 69772 {
        named("weather-the-storm", "Weather the Storm")
    } else {
        c.def.clone()
    };
    let foe = g.create_object_from_definition(&body("Other"), B, BF);
    if c.id == 73723 {
        let tmp = boon("Encoded", 0);
        let x = g.create_object_from_definition(&tmp, A, Zone::Exile);
        let who = creature(&mut g, "Encode", 2, 2);
        g.push_to_stack(StackEntry::ability(
            who,
            A,
            vec![Effect::cast_encoded_card_copy(x)],
        ));
        let _ = pass(&mut g, true);
        assert_eq!(g.stack.len(), 1);
        resolve(&mut g, true);
    }
    if matches!(c.id, 62968 | 73723) {
        let x = cast(&mut g, A, &boon("Prior", 0), 0, false);
        let _ = copy(&mut g, x, 2);
        for _ in 0..3 {
            resolve(&mut g, true);
        }
    }
    fund(&mut g, A, &d);
    let id = cast(&mut g, A, &d, 0, false);
    let k = g.object(id).unwrap().stable_id;
    if c.id == 69772 {
        assert_eq!(g.stack.len(), 2);
        let t = g.stack[1].target_id();
        spell(&mut g, &c.def, A, vec![Target::Object(t)]);
        resolve(&mut g, true);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].object_id, id);
        resolve(&mut g, true);
        assert_eq!(g.player(A).unwrap().life, 23);
        return;
    }
    if c.id != 73723 {
        cast(&mut g, A, &boon("Response", 0), 0, false);
        resolve(&mut g, true);
    }
    if c.id == 62968 {
        resolve(&mut g, true);
        assert_eq!(
            g.counter_count(g.find_object_by_stable_id(k).unwrap(), PLUS),
            3
        );
        return;
    }
    if matches!(c.id, 73723 | 73724) {
        assert_eq!(g.stack.len(), 2);
        resolve(&mut g, true);
        resolve(&mut g, true);
        assert_eq!(g.damage_on(foe), if c.id == 73723 { 4 } else { 3 });
        return;
    }
    let src = watcher(&mut g);
    let q = pass(&mut g, true);
    assert!(!q.entries.iter().any(|t| t.source == src));
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack[0].object_id, id);
    assert_eq!(
        g.object(g.stack[1].object_id).unwrap().kind,
        ObjectKind::SpellCopy
    );
    resolve(&mut g, true);
    resolve(&mut g, true);
    assert_eq!(g.player(A).unwrap().life, 27);
}
fn copied(c: &Case) {
    let echo = c.id < 20000;
    let charlatan = matches!(c.id, 41547..=41549);
    let target = matches!(c.id, 19390 | 19398 | 41548);
    for b in [false, true] {
        let mut g = game();
        let p = if b && c.id != 45611 { B } else { A };
        let x = creature(&mut g, "Left", 1, 2);
        let y = creature(&mut g, "Right", 1, 3);
        let kicked = matches!(c.id, 45611 | 75170);
        let d = if target {
            tapspell(ObjectFilter::creature())
        } else if kicked {
            named("burst-lightning", "Burst Lightning")
        } else {
            CardDefinitionBuilder::new(CardId::new(), "Symmetry")
                .card_types(vec![if b {
                    CardType::Instant
                } else {
                    CardType::Sorcery
                }])
                .with_spell_effect(vec![
                    Effect::gain_life(3),
                    Effect::lose_life_player(1, PlayerFilter::Opponent),
                ])
                .build()
        };
        let id = spell(
            &mut g,
            &d,
            p,
            if target || kicked {
                vec![Target::Object(x)]
            } else {
                vec![]
            },
        );
        if kicked {
            let mut paid = ironsmith::OptionalCostsPaid::from_costs(&d.optional_costs);
            if b {
                paid.pay_times(0, 1);
            }
            g.stack[0].optional_costs_paid = paid.clone();
            g.object_mut(id).unwrap().optional_costs_paid = paid;
        }
        let n = if echo && (b || c.id == 19398) { 2 } else { 1 };
        if c.id >= 75000 {
            spell(&mut g, &c.def, A, vec![Target::Object(id)]);
        } else {
            let src = place(&mut g, &c.def);
            g.remove_summoning_sickness(src);
            if echo {
                g.add_counters(src, CounterType::Level, if n == 2 { 4 } else { 2 })
                    .unwrap();
                mana(&mut g, "uu");
            } else if charlatan {
                mana(&mut g, "2u");
            } else {
                mana(&mut g, "2ur");
            }
            g.refresh_continuous_state().unwrap();
            let acts = ironsmith::compute_legal_actions(&g, A).unwrap();
            let action = acts
                .into_iter()
                .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==src))
                .last()
                .unwrap();
            perform(&mut g, action, 0, false);
            assert_eq!(g.stack[1].targets, vec![Target::Object(id)]);
        }
        let src = watcher(&mut g);
        if target && b {
            pick(
                &mut g,
                if n == 2 {
                    vec![vec![Target::Object(y)], vec![Target::Object(x)]]
                } else {
                    vec![vec![Target::Object(y)]]
                },
            );
        } else {
            let q = pass(&mut g, false);
            assert!(!q.entries.iter().any(|t| t.source == src));
        }
        assert_eq!(g.stack.len(), 1 + n);
        assert_eq!(g.stack[0].object_id, id);
        assert_eq!(g.stack[0].controller, p);
        let controller = if charlatan { p } else { A };
        for e in &g.stack[1..] {
            assert_eq!(e.controller, controller);
            assert_eq!(g.object(e.object_id).unwrap().kind, ObjectKind::SpellCopy);
        }
        if target {
            assert_eq!(
                g.stack[1..]
                    .iter()
                    .filter(|e| e.targets == vec![Target::Object(y)])
                    .count(),
                usize::from(b)
            );
            assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
        }
        reply(&g, A);
        reply(&g, B);
        for _ in 0..n {
            if kicked {
                assert_eq!(g.stack.last().unwrap().optional_costs_paid.was_kicked(), b);
            }
            resolve(&mut g, true);
        }
        assert_eq!(g.stack[0].object_id, id);
        if kicked {
            assert_eq!(g.damage_on(x), if b { 4 } else { 2 });
        } else if target {
            assert_eq!(g.is_tapped(y), b);
            assert_eq!(g.is_tapped(x), !b || n == 2);
        } else {
            assert_eq!(g.player(controller).unwrap().life, 20 + 3 * n as i32);
            assert_eq!(
                g.player(if controller == A { B } else { A }).unwrap().life,
                20 - n as i32
            );
        }
    }
}
fn linked(c: &Case) {
    let mut g = game();
    let d = named("tidehollow-sculler", "Tidehollow Sculler");
    // A colorless legendary artifact with Sculler's linked pair satisfies every copier's source restriction.
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Linked artifact")
        .card_types(vec![CardType::Artifact])
        .supertypes(vec![ironsmith::Supertype::Legendary]);
    for a in d.abilities.iter() {
        b = b.with_ability(a.clone());
    }
    for n in ["One", "Two"] {
        g.create_object_from_definition(&boon(n, 1), B, Zone::Hand);
    }
    let copier = if c.id != 73194 {
        let x = place(&mut g, &c.def);
        g.remove_summoning_sickness(x);
        Some(x)
    } else {
        None
    };
    if c.id == 36969 {
        creature(&mut g, "Ally", 2, 2);
        creature(&mut g, "Other", 2, 2);
    }
    let src = enter(&mut g, &b.build());
    assert_eq!(g.stack.len(), 1);
    let aim = g.stack[0].target_id();
    if let Some(x) = copier {
        mana(
            &mut g,
            match c.id {
                234 | 67342 => "1",
                36969 => "",
                65506 => "ur",
                _ => "2",
            },
        );
        if c.id == 48609 {
            g.add_counters(x, CounterType::Named("film".into()), 3)
                .unwrap();
        }
        activate(&mut g, x);
    } else {
        spell(&mut g, &c.faces[1], A, vec![Target::Object(aim)]);
    }
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack[1].targets, vec![Target::Object(aim)]);
    resolve(&mut g, false);
    assert_eq!(g.stack.len(), 2);
    assert!(g.stack.iter().all(|e| e.is_ability));
    for n in 1..=2 {
        resolve(&mut g, true);
        assert_eq!(g.exile.len(), n);
        assert_eq!(g.player(B).unwrap().hand.len(), 2 - n);
    }
    g.move_object_by_effect(src, Zone::Graveyard).unwrap();
    drain(&mut g);
    assert_eq!(g.stack.len(), 1);
    resolve(&mut g, true);
    assert!(g.exile.is_empty());
    assert_eq!(g.player(B).unwrap().hand.len(), 2);
}
fn activated(c: &Case) {
    let mut g = game();
    let src = place(&mut g, &c.def);
    if c.id >= 72752 {
        let d = CardDefinitionBuilder::new(CardId::new(), "Drain")
            .card_types(vec![CardType::Artifact])
            .with_activated(
                TotalCost::from_cost(Cost::life(2)),
                vec![Effect::gain_life(3)],
            )
            .build();
        let x = place(&mut g, &d);
        let n = g.current_abilities(x).unwrap().len();
        activate(&mut g, x);
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack[1].object_id, src);
        resolve(&mut g, true);
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.player(A).unwrap().life, 16);
        assert_ne!(g.stack[0].target_id(), g.stack[1].target_id());
        for e in &g.stack {
            assert!(e.is_ability);
            assert_eq!(
                e.source_snapshot
                    .as_ref()
                    .map(|s| s.object_id)
                    .unwrap_or(e.object_id),
                x
            );
        }
        assert_eq!(g.current_abilities(x).unwrap().len(), n);
        resolve(&mut g, true);
        resolve(&mut g, true);
        assert_eq!(g.player(A).unwrap().life, 22);
        return;
    }
    let ash = c.id < 4000;
    let cudgel = matches!(c.id, 8743 | 8744);
    let flame = c.id >= 61032;
    let other = place(&mut g, &c.def);
    let host = creature(&mut g, "Host", 1, 8);
    let same = matches!(c.id, 3852 | 8743 | 33124 | 61033);
    if cudgel && !same {
        assert!(g.attach_object_to_target(src, AttachmentTarget::Object(host)));
    }
    let push = |g: &mut GameState, x: ObjectId, t: ObjectId| {
        let o = g.object(x).unwrap();
        let (i, p) = o
            .abilities
            .iter()
            .enumerate()
            .find_map(|(i, a)| match &a.kind {
                AbilityKind::Activated(a) => Some((i, a.effects.clone())),
                _ => None,
            })
            .unwrap();
        let mut e = StackEntry::ability(x, A, p)
            .with_ability_index(i)
            .with_source_info(o.stable_id, o.name.to_string());
        if flame {
            e.targets.push(Target::Object(t));
        }
        g.push_to_stack(e);
    };
    if same {
        push(&mut g, other, host);
        resolve(&mut g, true);
        if flame {
            let gone = creature(&mut g, "Gone", 1, 1);
            push(&mut g, src, gone);
            g.move_object_by_effect(gone, Zone::Graveyard).unwrap();
            resolve(&mut g, true);
        } else {
            push(&mut g, src, host);
            let id = g.stack[0].target_id();
            cancel(&mut g, id);
            assert!(g.stack.is_empty());
        }
    }
    if c.id == 3850 {
        g.add_counters(src, PLUS, 2).unwrap();
    }
    let count: u32 = if same {
        3
    } else if matches!(c.id, 3853 | 33125 | 61034) {
        6
    } else {
        3
    };
    if c.id == 61032 {
        mana(&mut g, "2");
        activate(&mut g, src);
        assert_eq!(g.stack.len(), 1);
        reply(&g, B);
    }
    for _ in (if same || c.id == 61032 { 1 } else { 0 })..count {
        push(&mut g, src, host);
    }
    if same {
        let target = g.stack.last().unwrap().target_id();
        g.push_to_stack(StackEntry::ability(
            other,
            A,
            vec![Effect::copy_spell(ChooseSpec::SpecificObject(target))],
        ));
        resolve(&mut g, false);
        assert_eq!(g.stack.len(), 3);
    }
    let base = g.calculated_power(host).unwrap();
    for i in 1..=count {
        if cudgel && same && i == 2 {
            assert!(g.attach_object_to_target(src, AttachmentTarget::Object(host)));
        }
        if i == 4 && c.id == 33125 {
            creature(&mut g, "Late", 2, 2);
        }
        resolve(&mut g, true);
        if ash {
            let extra = if c.id == 3850 { 2 } else { 0 };
            assert_eq!(
                g.counter_count(src, PLUS),
                if i < 3 { i + extra } else { i - 3 }
            );
            assert_eq!(
                g.player(B).unwrap().life,
                if i < 3 { 20 } else { 17 - extra as i32 }
            );
            if i == 3 {
                assert_eq!(g.damage_on(src), 3 + extra);
            }
        } else if cudgel {
            assert_eq!(
                g.calculated_power(host),
                Some(base + (i * (i + 1) / 2) as i32 - i32::from(same))
            );
        } else if flame {
            assert_eq!(
                g.player(A).unwrap().mana_pool.red,
                if i < 3 { 0 } else { 8 }
            );
        } else {
            assert_eq!(g.calculated_power(host), Some(base + i as i32));
            assert_eq!(
                g.object_has_ability(host, &StaticAbility::first_strike()),
                i >= 3
            );
            if i >= 4 {
                let late = *g.battlefield.last().unwrap();
                assert!(!g.object_has_ability(late, &StaticAbility::first_strike()));
            }
        }
    }
}
fn ink(c: &Case) {
    let mut g = game();
    let src = place(&mut g, &c.def);
    let own = creature(&mut g, "Ally", 1, 3);
    let foe = g.create_object_from_definition(&body("Other"), B, BF);
    let d = if c.id == 33106 {
        named("seeds-of-strength", "Seeds of Strength")
    } else {
        tapspell(if c.id == 33104 {
            ObjectFilter::creature().controlled_by(PlayerFilter::Opponent)
        } else {
            ObjectFilter::creature()
        })
    };
    let id = g.create_object_from_definition(&d, B, Zone::Hand);
    g.turn.priority_player = Some(B);
    fund(&mut g, B, &d);
    let a = ironsmith::compute_legal_actions(&g, B)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
        .unwrap();
    let n = if c.id == 33106 { 3 } else { 1 };
    super::myriad::act(
        &mut g,
        B,
        a,
        &mut Pick {
            yes: true,
            targets: vec![vec![Target::Object(src); n]],
            skip: 0,
        },
    )
    .unwrap();
    drain(&mut g);
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack[1].object_id, src);
    resolve(&mut g, false);
    assert_eq!(g.stack.len(), if c.id == 33104 { 2 } else { 3 });
    for t in if c.id == 33104 {
        vec![own]
    } else {
        vec![own, foe]
    } {
        assert!(
            g.stack[1..]
                .iter()
                .any(|e| e.controller == A && e.targets == vec![Target::Object(t); n])
        );
    }
    while g.stack.len() > 1 {
        resolve(&mut g, true);
    }
    if c.id == 33104 {
        assert!(!g.is_tapped(own));
        resolve(&mut g, true);
        assert!(g.is_tapped(src));
    }
}
fn counter(c: &Case) {
    let mut g = game();
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Subject")
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::new())
        .with_spell_effect(vec![Effect::gain_life(1)]);
    if matches!(c.id, 45615 | 51169) {
        b = b.with_ability(Ability::static_ability(StaticAbility::uncounterable()));
    }
    if c.id == 14573 {
        b = b.flash();
    }
    let d = b.build();
    if matches!(c.id, 45615..=45617) {
        let src = place(&mut g, &c.def);
        for z in [Zone::Hand, Zone::Library, Zone::Graveyard, Zone::Exile] {
            g.create_object_from_definition(&d, A, z);
        }
        assert!(ready(&mut g, src).is_none());
        let x = spell(&mut g, &d, if c.id == 45616 { B } else { A }, vec![]);
        if c.id == 45616 {
            assert!(ready(&mut g, src).is_none());
            copy(&mut g, x, 1);
        }
        activate(&mut g, src);
        assert_eq!(g.stack.len(), if c.id == 45616 { 2 } else { 1 });
        resolve(&mut g, true);
        assert_eq!(g.counter_count(src, PLUS), 2);
        if c.id == 45616 {
            assert_eq!(g.stack[0].object_id, x);
        }
        return;
    }
    if c.id == 14573 {
        place(&mut g, &c.def);
    }
    let id = cast(&mut g, A, &d, 0, false);
    if c.id != 51169 {
        copy(&mut g, id, 1);
    }
    let target = g.stack.last().unwrap().object_id;
    if c.id == 14573 {
        cancel(&mut g, target);
        let src = creature(&mut g, "Counter", 1, 1);
        g.push_to_stack(StackEntry::ability(
            src,
            B,
            vec![Effect::counter(ChooseSpec::SpecificObject(id))],
        ));
        resolve(&mut g, true);
        assert_eq!(g.stack[0].object_id, id);
        return;
    }
    if c.id == 74376 {
        let mut h = g.clone();
        h.stack.pop();
        let x = h.create_object_from_definition(&c.def, A, Zone::Hand);
        mana(&mut h, "u");
        assert!(!can(&mut h, x, A));
        mana(&mut g, "u");
        cast(&mut g, A, &c.def, 0, false);
    } else {
        for z in [Zone::Hand, Zone::Library, Zone::Graveyard] {
            g.create_object_from_definition(&d, A, z);
        }
        spell(&mut g, &c.def, B, vec![Target::Object(target)]);
    }
    if matches!(c.id, 51169 | 51172) {
        // Explicitly select all available matching cards in each searched zone.
        struct All;
        impl DecisionMaker for All {
            fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                c.can_accept
            }
            fn decide_objects(
                &mut self,
                _: &GameState,
                c: &ironsmith::decisions::context::SelectObjectsContext,
            ) -> Vec<ObjectId> {
                c.candidates
                    .iter()
                    .filter(|o| o.legal)
                    .map(|o| o.id)
                    .take(c.max.unwrap_or(usize::MAX))
                    .collect()
            }
        }
        resolve_stack_entry_with(&mut g, &mut All)
            .unwrap()
            .expect_complete();
    } else {
        resolve(&mut g, true);
    }
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.stack[0].object_id, id);
    if c.id != 74376 {
        assert_eq!(
            g.exile
                .iter()
                .filter(|&&x| g.object(x).unwrap().name == "Subject")
                .count(),
            3
        );
    }
}
fn located(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    let id = g.create_object_from_definition(d, A, z);
    let key = g.object(id).unwrap().stable_id;
    if z == Zone::Graveyard {
        grant(g, id, A, z);
    }
    g.turn.priority_player = Some(A);
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
        .unwrap();
    perform(g, a, 0, false);
    g.find_object_by_stable_id(key).unwrap()
}
fn delayed(c: &Case) {
    let mut g = game();
    let d = boon("Original", 0);
    if c.id == 57925 {
        located(&mut g, &d, Zone::Graveyard);
        resolve(&mut g, true);
        place(&mut g, &c.def);
        located(&mut g, &d, Zone::Graveyard);
        assert_eq!(g.stack.len(), 1);
        return;
    }
    if matches!(c.id, 57020..=57024) {
        let src = enter(&mut g, &c.def);
        assert_eq!(g.stack.len(), 1);
        if c.id == 57020 {
            g.move_object_by_effect(src, Zone::Graveyard).unwrap();
        }
        resolve(&mut g, true);
    } else {
        place(&mut g, &c.def);
    }
    if c.id == 41535 {
        let d = CardDefinitionBuilder::new(CardId::new(), "Top")
            .card_types(vec![CardType::Sorcery])
            .mana_cost(ManaCost::new())
            .with_spell_effect(vec![Effect::gain_life(1)])
            .build();
        let x = g.create_object_from_definition(&d, A, Zone::Library);
        assert!(can(&mut g, x, A));
        g.turn.active_player = B;
        assert!(!can(&mut g, x, A));
        g.turn.active_player = A;
        spell(&mut g, &boon("Holding", 0), B, vec![]);
        assert!(!can(&mut g, x, A));
        return;
    }
    if matches!(c.id, 29945..=29948) {
        let grave = if c.id == 29945 {
            CardDefinitionBuilder::new(CardId::new(), "Original")
                .card_types(vec![CardType::Instant])
                .mana_cost(ManaCost::new())
                .with_spell_effect(vec![Effect::counter(ChooseSpec::target_spell())])
                .build()
        } else {
            d.clone()
        };
        let x = g.create_object_from_definition(&grave, A, Zone::Graveyard);
        if c.id == 29945 {
            let first = spell(&mut g, &boon("Other spell", 0), B, vec![]);
            let id = cast(&mut g, A, &grave, 0, false);
            assert_eq!(g.stack.len(), 3);
            assert_eq!(g.stack[1].targets, vec![Target::Object(first)]);
            assert_eq!(g.stack[2].targets, vec![Target::Object(x)]);
            pick(&mut g, vec![vec![Target::Object(id)]]);
            assert_eq!(g.stack.len(), 3);
            assert_eq!(g.stack[2].targets, vec![Target::Object(id)]);
            resolve(&mut g, true);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].object_id, first);
            return;
        }
        let id = cast(&mut g, A, &d, 0, false);
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack[1].targets, vec![Target::Object(x)]);
        if c.id == 29948 {
            cancel(&mut g, id);
            assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
        }
        if c.id == 29947 {
            let mut h = g.clone();
            resolve(&mut h, false);
            assert_eq!(h.stack.len(), 1);
            assert!(!can(&mut h, x, A));
        }
        resolve(&mut g, true);
        assert_eq!(g.stack.len(), if c.id == 29948 { 1 } else { 2 });
        return;
    }
    if c.id == 54031 {
        let mut h = g.clone();
        mana(&mut h, "gugu");
        let x = enter(&mut h, &body("Body"));
        assert_eq!(h.stack.len(), 1);
        resolve(&mut h, true);
        assert_eq!(
            h.battlefield
                .iter()
                .filter(|&&id| h.object(id).unwrap().kind == ObjectKind::Token)
                .count(),
            1
        );
        assert!(h.battlefield.contains(&x));
        assert_eq!(h.player(A).unwrap().mana_pool.total(), 2);
    }
    let shiko = c.id >= 58548;
    if shiko {
        prior(&mut g);
        g.create_object_from_definition(&d, A, Zone::Library);
    }
    let targeted = shiko || matches!(c.id, 42460 | 42464);
    let mut host = None;
    let mut alt = None;
    let id = if targeted {
        let x = creature(&mut g, "Host", 1, 2);
        host = Some(x);
        if c.id == 58554 {
            alt = Some(creature(&mut g, "Alternate", 1, 2));
        }
        let d = tapspell(if c.id == 58554 {
            ObjectFilter::creature()
        } else {
            ObjectFilter::specific(x).in_zone(BF)
        });
        let id = g.create_object_from_definition(&d, A, Zone::Hand);
        let key = g.object(id).unwrap().stable_id;
        let act = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
            .unwrap();
        super::myriad::act(
            &mut g,
            A,
            act,
            &mut Pick {
                yes: true,
                targets: vec![vec![Target::Object(x)]],
                skip: 0,
            },
        )
        .unwrap();
        drain(&mut g);
        g.find_object_by_stable_id(key).unwrap()
    } else if matches!(c.id, 41536 | 41540) {
        located(&mut g, &d, Zone::Library)
    } else if matches!(c.id, 57922..=57927) {
        located(&mut g, &d, Zone::Graveyard)
    } else if c.id == 42459 {
        let d = CardDefinitionBuilder::new(CardId::new(), "Kicked")
            .card_types(vec![CardType::Instant])
            .mana_cost(ManaCost::new())
            .kicker(TotalCost::from_cost(Cost::life(2)))
            .with_spell_effect(vec![Effect::gain_life(1)])
            .build();
        cast(&mut g, A, &d, 0, true)
    } else {
        cast(&mut g, A, &d, 0, false)
    };
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack[0].object_id, id);
    if c.id == 58548 {
        // A departed object is ignored when asking what a spell targets
        // (CR 115.9b). Keep the permanent but make it an illegal target.
        use ironsmith::continuous::{ContinuousEffect, EffectTarget, Modification};
        let x = host.unwrap();
        let source = g.new_object_id();
        g.effect_store.continuous_effects.add_effect(
            ContinuousEffect::new(source, A, EffectTarget::Specific(x),
                Modification::AddAbility(StaticAbility::shroud())).until(ironsmith::Until::Forever),
        );
        g.refresh_continuous_state().unwrap();
        assert!(g.object_has_ability(x, &StaticAbility::shroud()));
    }
    if matches!(c.id, 42460 | 42464) {
        g.move_object_by_effect(host.unwrap(), Zone::Graveyard)
            .unwrap();
    }
    if matches!(c.id, 42459..=42464) {
        mana(&mut g, "6");
    }
    if c.id == 54031 {
        mana(&mut g, "urur");
    }
    let watcher = watcher(&mut g);
    for removed in [false, true] {
        if removed && !matches!(c.id, 57021 | 57922 | 58551) {
            continue;
        }
        let mut h = g.clone();
        if removed {
            cancel(&mut h, id);
        }
        if let Some(y) = alt {
            pick(&mut h, vec![vec![Target::Object(y)]]);
        } else {
            let q = pass(&mut h, c.id != 58548);
            assert!(!q.entries.iter().any(|t| t.source == watcher));
        }
        assert_eq!(h.stack.len(), if removed { 1 } else { 2 });
        let top = h.stack.last().unwrap();
        assert_eq!(top.controller, A);
        assert_eq!(h.object(top.object_id).unwrap().kind, ObjectKind::SpellCopy);
        assert!(h.cast_origin_snapshot(top.object_id).is_none());
        if c.id == 42459 {
            assert!(top.optional_costs_paid.was_kicked());
        }
        if matches!(c.id, 42459..=42464) {
            assert_eq!(h.player(A).unwrap().mana_pool.total(), 3);
        }
        if c.id == 54031 {
            assert_eq!(h.player(A).unwrap().mana_pool.total(), 2);
        }
        if let Some(x) = host {
            assert_eq!(top.targets, vec![Target::Object(alt.unwrap_or(x))]);
            assert!(h.player(A).unwrap().hand.is_empty());
        }
        resolve(&mut h, true);
        if !removed {
            assert_eq!(h.stack[0].object_id, id);
        }
        if c.id == 58548 {
            assert!(!h.is_tapped(host.unwrap()));
        }
        if let Some(y) = alt {
            assert!(h.is_tapped(y));
            assert!(!h.is_tapped(host.unwrap()));
        }
        if !targeted {
            assert_eq!(
                h.player(A).unwrap().life,
                if c.id == 42459 { 19 } else { 21 }
            );
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "hand" => hand(c),
        "chain" => chain(c),
        "watch" => watch(c),
        "storm" => storm(c),
        "delayed" => delayed(c),
        "copy" => copied(c),
        "linked" => linked(c),
        "activated" => activated(c),
        "counter" => counter(c),
        "ink" => ink(c),
        _ => unreachable!(),
    }
}
