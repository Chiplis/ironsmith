//! Real spell announcements with a second run countering the cause before its trigger resolves.
use super::*;
use ironsmith::{
    ChooseSpec, Color, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, ObjectFilter,
    ObjectKind, PriorityLoopState, PriorityResponse, StackEntry, Subtype, Target, TotalCost,
    TriggerQueue,
    costs::Cost,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, DecisionContext, SelectOptionsContext, TargetsContext},
    game_loop::{
        CastStage, apply_decision_context_with_dm as auto,
        apply_priority_response_with_dm as answer, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    grant_registry::{GrantSource, PlayFromConstraints},
    object::AttachmentTarget,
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
        c.requirements
            .iter()
            .flat_map(|r| {
                let mut v = r.legal_targets.clone();
                v.sort_by_key(|t| match t {
                    Target::Player(p) if *p == B => 0,
                    Target::Object(id) if g.current_controller(*id) == Some(B) => 1,
                    _ => 2,
                });
                v.into_iter().take(r.min_targets.max(1))
            })
            .collect()
    }
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Decide(yes))
        .unwrap()
        .expect_complete();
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
// Priority can announce a trigger inside the final payment response.
// Apply the same target preferences there as in the explicit queue drain.
// Keep the original payment and object choices.
struct Announce;
impl DecisionMaker for Announce {
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if c.context.contains("triggered ability")
            && g.current_name(c.source).as_deref() != Some("Rhonas's Monument")
        {
            Decide(true).decide_targets(g, c)
        } else {
            First.decide_targets(g, c)
        }
    }
    fn decide_objects(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        First.decide_objects(g, c)
    }
    fn decide_number(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::NumberContext,
    ) -> u32 {
        First.decide_number(g, c)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        First.decide_options(g, c)
    }
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        First.decide_boolean(g, c)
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
        &mut Announce,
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
            answer(g, &mut q, &mut s, &r, &mut Announce)
        } else {
            auto(g, &mut q, &mut s, &ctx, &mut Announce)
        }
        .unwrap();
    }
    assert!(
        s.pending_activation.is_none()
            && s.pending_cast.is_none()
            && s.pending_method_selection.is_none()
    );
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut Announce).unwrap();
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
    let target = g
        .stack
        .iter()
        .find(|e| e.object_id == id)
        .unwrap()
        .target_id();
    let who = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        who,
        B,
        vec![Effect::counter(ChooseSpec::SpecificObject(target))],
    ));
    resolve(g, false);
    // The countered spell and its surviving on-cast trigger share a source.
    assert!(!g.stack.iter().any(|e| e.target_id() == target));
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
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn stock(g: &mut GameState) {
    for p in [A, B] {
        for _ in 0..7 {
            g.create_object_from_definition(&body("Library card"), p, Zone::Library);
        }
    }
}
fn mana(g: &mut GameState, p: PlayerId, n: u32) {
    g.player_mut(p)
        .unwrap()
        .mana_pool
        .add(ManaSymbol::Colorless, n);
}
fn hand(g: &GameState) -> usize {
    g.player(A).unwrap().hand.len()
}
fn draw(g: &GameState, n: usize) {
    assert_eq!(hand(g), n);
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| g.object(id).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn check(g: &GameState, src: ObjectId, id: ObjectId) {
    assert_eq!(g.stack.len(), 2, "one trigger above its cause");
    assert_eq!(g.stack[0].object_id, id);
    assert!(g.stack[1].is_ability);
    assert_eq!(g.stack[1].object_id, src);
}
fn response(g: &mut GameState, original: ObjectId) {
    assert_eq!(g.stack[0].object_id, original);
    let d = CardDefinitionBuilder::new(CardId::new(), "Reply")
        .card_types(vec![CardType::Artifact])
        .with_activated(TotalCost::free(), vec![Effect::gain_life(1)])
        .build();
    let ability = g.create_object_from_definition(&d, A, Zone::Battlefield);
    let id = g.create_object_from_definition(&boon("Spell response", 0), A, Zone::Hand);
    g.turn.priority_player = Some(A);
    let actions = ironsmith::compute_legal_actions(g, A).unwrap();
    assert!(
        actions
            .iter()
            .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
    );
    assert!(
        actions
            .iter()
            .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==ability))
    );
}
fn make_spell(c: &Case, g: &mut GameState, variant: bool) -> CardDefinition {
    use CardType::*;
    if c.id == 74148 {
        static PAIR: std::sync::OnceLock<Vec<CardDefinition>> = std::sync::OnceLock::new();
        let faces = PAIR.get_or_init(|| {
            subject(
                &json!({"route":"bonecrusher-giant-stomp","faces":["Bonecrusher Giant","Stomp"]}),
            )
        });
        for f in faces {
            g.register_linked_face_definition(f);
        }
        return faces[0].clone();
    }
    let ty = match c.id {
        3416 | 20648 | 41850 | 70226 => Enchantment,
        27961 | 27963 | 55352 => Artifact,
        11387 | 20545 | 21096 | 27235 | 29784 | 30150 | 36397 | 37494 | 38243 | 46553 | 48153
        | 51254 | 53800 | 53801 | 54636 | 56152 | 59626 | 59636 | 60142 | 72179 | 72182 => Creature,
        _ => Instant,
    };
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Cast witness").card_types(vec![ty]);
    if ty == Creature {
        b = b.power_toughness(PowerToughness::fixed(
            if c.id == 56152 {
                if variant { 7 } else { 4 }
            } else {
                2
            },
            4,
        ));
    }
    if ty == Instant {
        b = b.with_spell_effect(vec![Effect::gain_life(5)]);
    }
    let cost = match c.id {
        2188 => ManaCost::from_symbols(vec![ManaSymbol::White, ManaSymbol::Blue]),
        14775 | 16953 => ManaCost::from_symbols(vec![ManaSymbol::Blue]),
        26302 | 41302 | 41894 | 72906 | 76815 | 76816 => {
            ManaCost::from_symbols(vec![ManaSymbol::X])
        }
        48153 => ManaCost::from_generic(7),
        37494 => ManaCost::from_generic(if variant { 7 } else { 5 }),
        68429 | 76604 => ManaCost::from_generic(5),
        76279 => ManaCost::from_generic(3),
        _ => ManaCost::from_generic(1),
    };
    b = b.mana_cost(cost);
    b = match c.id {
        11387 | 72179 | 72182 => b.subtypes(vec![Subtype::Wizard]),
        20545 => b.subtypes(vec![Subtype::Merfolk]),
        38243 => b.subtypes(vec![Subtype::Elf]),
        54636 => b.subtypes(vec![if variant {
            Subtype::Dragon
        } else {
            Subtype::Kobold
        }]),
        55352 => b.subtypes(vec![Subtype::Spacecraft]),
        58176 => b.supertypes(vec![ironsmith::Supertype::Legendary]),
        60142 => b.flash(),
        29784 => b.infect(),
        55158 => b.kicker(TotalCost::from_cost(Cost::life(2))),
        _ => b,
    };
    b.build()
}
fn watch(c: &Case, variant: bool) {
    let mut g = game();
    stock(&mut g);
    let ally = creature(&mut g, "Ally", 2, 3);
    let foe = g.create_object_from_definition(&body("Opponent"), B, Zone::Battlefield);
    let src = if c.id == 27235 {
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(id, A));
        resolve(&mut g, true);
        id
    } else {
        g.create_object_from_definition(
            if c.id == 30722 { &c.faces[1] } else { &c.def },
            A,
            Zone::Battlefield,
        )
    };
    let key = g.object(src).map(|o| o.stable_id);
    let p = if matches!(c.id, 14764 | 14775 | 18216 | 30721 | 30722) {
        B
    } else {
        A
    };
    let mut spare = None;
    match c.id {
        14764 => assert!(g.attach_object_to_target(src, AttachmentTarget::Player(B))),
        14775 | 16953 => g.set_chosen_color(src, Color::Blue),
        11387 | 72179 | 72182 => g.set_chosen_creature_type(src, Subtype::Wizard),
        32446 => {
            g.add_counters(src, CounterType::Doom, 1).unwrap();
        }
        6953 if variant => {
            g.tap(src);
        }
        36814 => {
            g.tap(src);
            g.remove_summoning_sickness(src);
        }
        36397 => {
            g.tap(foe);
        }
        30150 | 42316 => {
            spare = Some(g.create_object_from_definition(&body("Old hand"), A, Zone::Hand));
        }
        _ => {}
    }
    let d = make_spell(c, &mut g, variant);
    if c.id == 47725 {
        let mut h = g.clone();
        let card = h.create_object_from_definition(&d, A, Zone::Hand);
        assert!(
            !ironsmith::compute_legal_actions(&h, A)
                .unwrap()
                .iter()
                .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==card))
        );
    }
    let x = d.card.mana_cost.as_ref().unwrap().has_x();
    if x {
        mana(&mut g, p, 3);
    } else {
        fund(&mut g, p, &d);
    }
    let id = cast(&mut g, p, &d, if x { 3 } else { 0 }, c.id == 55158);
    check(&g, src, id);
    if matches!(c.id, 29784 | 32446 | 55158) || c.id == 56152 && !variant {
        assert_eq!(
            g.stack[1].targets,
            vec![Target::Player(B)],
            "trigger must target B before resolution"
        );
    }
    if matches!(c.id, 21096 | 55352) {
        assert_eq!(
            g.stack[1].targets,
            vec![Target::Object(foe)],
            "trigger must target the creature controlled by B"
        );
    }
    if c.id == 76815 {
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        assert_eq!(g.counter_count(src, PLUS), 0);
    }
    if c.id == 53801 {
        assert_eq!(g.stack[1].targets, vec![Target::Object(ally)]);
    }
    for remove in [false, true] {
        let mut h = g.clone();
        if remove {
            cancel(&mut h, id);
        }
        match c.id {
            20545 | 21096 | 39952 => mana(&mut h, A, 1),
            54636 => mana(&mut h, A, 2),
            38243 => h.player_mut(A).unwrap().mana_pool.green = 1,
            _ => {}
        }
        resolve(&mut h, true);
        assert_eq!(h.stack.len(), usize::from(!remove));
        if !remove {
            assert_eq!(h.stack[0].object_id, id);
        }
        let a = h.player(A).unwrap();
        let b = h.player(B).unwrap();
        match c.id {
            2188 => assert_eq!(a.life, 22),
            3416 | 11387 | 20648 | 26302 | 27235 | 30721 | 38243 | 39952 | 41850 | 66839
            | 68429 | 70226 | 72179 | 72182 => draw(&h, 1),
            30722 => draw(&h, 2),
            6953 | 17665 => {
                assert_eq!(
                    h.calculated_power(src),
                    g.calculated_power(src).map(|n| n + 1)
                );
                assert!(!h.is_tapped(src));
            }
            14764 => assert_eq!(h.counter_count(src, CounterType::Named("spite".into())), 1),
            14775 => assert_eq!(b.life, 19),
            16953 | 74148 => assert_eq!(h.counter_count(src, PLUS), 1),
            18014 => assert!(
                a.hand
                    .contains(&h.find_object_by_stable_id(key.unwrap()).unwrap())
            ),
            18216 | 20545 | 27093 | 46553 | 47725 | 49316 | 54636 | 76604 => {
                let ts = tokens(&h);
                assert_eq!(ts.len(), 1);
                if c.id == 54636 {
                    assert_eq!(h.calculated_power(ts[0]), Some(if variant { 2 } else { 4 }));
                }
                if c.id == 76604 {
                    assert_eq!(h.calculated_power(ts[0]), Some(4));
                    assert_eq!(b.life, 20);
                }
            }
            21096 => assert!(!h.battlefield.contains(&foe)),
            27961 | 64325 => assert_eq!(h.counter_count(src, CounterType::Charge), 1),
            27963 => assert_eq!(a.life, 21),
            29784 => assert_eq!(b.poison_counters, 1),
            30150 | 42316 => {
                draw(&h, 1);
                assert!(!a.hand.contains(&spare.unwrap()));
            }
            32446 => {
                assert_eq!(b.life, 19);
                assert_eq!(h.counter_count(src, CounterType::Doom), 2);
            }
            36397 => {
                assert_eq!(g.stack[1].targets, vec![Target::Object(foe)]);
                if !remove {
                    resolve(&mut h, true);
                }
                // The restriction is active only during the named player's
                // next untap step. Also verify that it wears off afterward.
                for player in [B, A, B] {
                    h.next_turn();
                    assert_eq!(h.turn.active_player, player);
                    h.turn.phase = Phase::Beginning;
                    h.turn.step = Some(ironsmith::Step::Untap);
                    ironsmith::turn::execute_untap_step(&mut h);
                    assert_eq!(h.is_tapped(foe), h.turn.turn_number < g.turn.turn_number + 3);
                }
            }
            36814 => {
                assert!(!h.is_tapped(src));
                if !remove {
                    response(&mut h, id);
                }
            }
            37494 => {
                if variant {
                    draw(&h, 3)
                } else {
                    assert_eq!(tokens(&h).len(), 2)
                }
            }
            41302 => assert!(!h.can_be_blocked(src)),
            41894 => {
                let ts = tokens(&h);
                assert_eq!(ts.len(), 1);
                assert_eq!(h.calculated_power(ts[0]), Some(3));
            }
            48153 => assert_eq!(a.life, 24),
            51254 => assert_eq!(h.counter_count(src, CounterType::Quest), 1),
            53800 | 53801 => {
                assert_eq!(h.calculated_power(ally), Some(4));
                assert!(!h.battlefield.contains(&id));
            }
            55158 => assert_eq!(b.life, 19),
            55352 => assert_eq!(h.counter_count(foe, PLUS), 1),
            56152 => {
                assert_eq!(b.life, 16);
                assert_eq!(h.damage_on(foe), if variant { 4 } else { 0 });
            }
            58176 => {
                draw(&h, 1);
                assert_eq!(a.life, 19);
            }
            59626 | 59636 => assert!(!h.battlefield.contains(&src)),
            60142 => {
                draw(&h, 1);
                assert_eq!(b.life, 19);
                if !remove {
                    response(&mut h, id);
                }
            }
            61536 => {
                assert_eq!(h.counter_count(src, CounterType::Charge), 1);
                assert_eq!(b.life, 19);
            }
            72906 => assert_eq!(b.life, 17),
            76279 => assert_eq!((a.life, b.life), (22, 18)),
            76815 | 76816 => assert_eq!(h.counter_count(src, PLUS), 2),
            _ => unreachable!(),
        }
    }
}
fn tap(id: ObjectId) -> Effect {
    Effect::tap(ChooseSpec::target(ChooseSpec::Object(
        ObjectFilter::specific(id).in_zone(Zone::Battlefield),
    )))
}
fn activate(g: &mut GameState, p: PlayerId, cost: TotalCost, e: Effect) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Activator")
        .card_types(vec![CardType::Artifact])
        .with_activated(cost, vec![e])
        .build();
    let source = g.create_object_from_definition(&d, p, Zone::Battlefield);
    g.turn.priority_player = Some(p);
    perform(
        g,
        LegalAction::ActivateAbility {
            source,
            ability_index: 0,
        },
        0,
        false,
    );
    source
}
fn target(c: &Case, ability: bool, enemy: bool) {
    let mut g = game();
    stock(&mut g);
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let key = g.object(src).unwrap().stable_id;
    let p = if matches!(
        c.id,
        21507 | 40094 | 42151 | 46612 | 56492 | 58196 | 67869 | 68369 | 75125
    ) {
        B
    } else {
        A
    };
    let t = if matches!(c.id, 15232 | 29866 | 58340) || enemy {
        g.create_object_from_definition(&body("Enemy"), B, Zone::Battlefield)
    } else if matches!(c.id, 58196 | 75125) {
        creature(&mut g, "Witness", 2, 4)
    } else {
        src
    };
    let victim = if c.id == 56492 {
        Some(g.create_object_from_definition(&body("Reprisal"), B, Zone::Battlefield))
    } else {
        None
    };
    if c.id == 29866 {
        g.tap(src);
    }
    let id = if ability {
        activate(&mut g, p, TotalCost::free(), tap(t))
    } else if matches!(c.id, 18744 | 37430) {
        static AURA: std::sync::OnceLock<CardDefinition> = std::sync::OnceLock::new();
        let d = AURA
            .get_or_init(|| subject(&json!({"route":"pacifism","faces":["Pacifism"]})).remove(0));
        fund(&mut g, A, d);
        cast(&mut g, A, d, 0, false)
    } else {
        let d = CardDefinitionBuilder::new(CardId::new(), "Tap")
            .card_types(vec![CardType::Instant])
            .mana_cost(ManaCost::new())
            .with_spell_effect(vec![tap(t), Effect::gain_life(1)])
            .build();
        cast(&mut g, p, &d, 0, false)
    };
    check(&g, src, id);
    assert_eq!(g.stack[0].targets, vec![Target::Object(t)]);
    for remove in [false, true] {
        let mut h = g.clone();
        if remove {
            cancel(&mut h, id);
            assert_eq!(h.stack.len(), 1);
        }
        resolve(&mut h, true);
        assert_eq!(h.stack.len(), usize::from(!remove));
        match c.id {
            38386 if enemy => assert_eq!(h.damage_on(t), g.calculated_power(src).unwrap() as u32),
            8603 | 15232 | 38386 => assert_eq!(h.counter_count(src, PLUS), 1),
            11744 => assert_eq!(h.exile.len(), 1),
            18744 | 40094 | 54942 | 67869 => {
                let ts = tokens(&h);
                assert_eq!(ts.len(), 1);
                assert_eq!(h.is_tapped(ts[0]), c.id == 40094);
                assert_eq!(
                    h.calculated_power(ts[0]),
                    Some(match c.id {
                        18744 => 3,
                        54942 => 0,
                        _ => 1,
                    })
                );
            }
            23040 | 21507 | 37824 | 48684 => {
                assert_eq!(
                    h.object(h.find_object_by_stable_id(key).unwrap())
                        .unwrap()
                        .zone,
                    match c.id {
                        23040 => Zone::Library,
                        21507 => Zone::Exile,
                        _ => Zone::Graveyard,
                    }
                );
                if c.id == 37824 && !remove {
                    resolve(&mut h, true);
                    assert_eq!(h.player(p).unwrap().life, 20);
                }
            }
            29866 => assert!(!h.is_tapped(src)),
            37430 | 42151 | 46612 | 58196 => draw(&h, 1),
            56492 => assert!(!h.battlefield.contains(&victim.unwrap())),
            58340 => assert_eq!(h.counter_count(t, CounterType::Bounty), 1),
            68369 => assert_eq!(h.player(B).unwrap().life, 17),
            75125 => assert_eq!(h.calculated_power(t), Some(5)),
            _ => unreachable!(),
        }
    }
}
fn sacrifice(c: &Case, ability: bool, during: bool) {
    let mut g = game();
    stock(&mut g);
    let p = if c.id == 66044 { B } else { A };
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let ally = creature(&mut g, "Ally", 2, 2);
    let fodder = g.create_object_from_definition(&body("Fodder"), p, Zone::Battlefield);
    let key = g.object(fodder).unwrap().stable_id;
    let f = ObjectFilter::specific(fodder).in_zone(Zone::Battlefield);
    let cost = if during {
        TotalCost::free()
    } else {
        TotalCost::from_cost(Cost::sacrifice(f.clone()))
    };
    let e = if during {
        Effect::sacrifice(f, 1)
    } else {
        Effect::gain_life(5)
    };
    let id = if ability {
        activate(&mut g, p, cost, e)
    } else {
        let d = CardDefinitionBuilder::new(CardId::new(), "Sacrifice")
            .card_types(vec![CardType::Instant])
            .mana_cost(ManaCost::new())
            .additional_cost(cost)
            .with_spell_effect(vec![e])
            .build();
        cast(&mut g, p, &d, 0, false)
    };
    if during {
        assert_eq!(g.stack.len(), 1);
        assert!(g.battlefield.contains(&fodder));
        let mut q = TriggerQueue::new();
        pass(&mut g, &mut q);
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Decide(true)).unwrap();
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].object_id, src);
    } else {
        check(&g, src, id);
    }
    if matches!(c.id, 30109 | 41370) {
        assert_eq!(g.stack.last().unwrap().targets, vec![Target::Player(B)]);
    }
    assert!(!g.battlefield.contains(&fodder));
    for remove in [false, true] {
        if remove && (during || c.id != 49672) {
            continue;
        }
        let mut h = g.clone();
        if remove {
            cancel(&mut h, id);
        }
        if c.id == 36510 {
            h.player_mut(A).unwrap().mana_pool.blue = 1;
        }
        resolve(&mut h, true);
        assert_eq!(h.stack.len(), usize::from(!during && !remove));
        match c.id {
            25395 => assert_eq!(tokens(&h).len(), 1),
            30109 | 41370 | 49672 => {
                assert_eq!(h.player(B).unwrap().life, 19);
                if c.id == 49672 {
                    assert_eq!(h.player(A).unwrap().life, 21);
                }
            }
            36510 => draw(&h, 1),
            66044 => {
                let back = h.find_object_by_stable_id(key).unwrap();
                assert!(h.battlefield.contains(&back));
                assert_eq!(h.current_controller(back), Some(A));
            }
            _ => {
                assert_eq!(h.counter_count(src, PLUS), 1);
                match c.id {
                    9832 => assert_eq!(h.player(A).unwrap().life, 21),
                    37447 => draw(&h, 1),
                    41392 => assert_eq!(h.counter_count(ally, PLUS), 1),
                    _ => {}
                }
            }
        }
    }
}
fn pass(g: &mut GameState, q: &mut TriggerQueue) {
    let mut s = PriorityLoopState::new(g.players_in_game());
    for _ in 0..2 {
        answer(
            g,
            q,
            &mut s,
            &PriorityResponse::PriorityAction(LegalAction::PassPriority),
            &mut Decide(true),
        )
        .unwrap();
    }
}
fn history(c: &Case) {
    let mut g = game();
    stock(&mut g);
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    let p = if matches!(c.id, 40676 | 57636) { B } else { A };
    let d = boon("Early", 0);
    if c.id == 2980 {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let id = cast(&mut g, A, &d, 0, false);
        cancel(&mut g, id);
        let second = g.create_object_from_definition(&d, A, Zone::Hand);
        assert!(
            !ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .iter()
                .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==second))
        );
        return;
    }
    let first = cast(&mut g, p, &d, 0, false);
    cancel(&mut g, first);
    if !matches!(c.id, 1773 | 40676) {
        let next = cast(&mut g, p, &d, 0, false);
        if c.id != 57634 {
            cancel(&mut g, next);
        }
    }
    let (src, id) = if c.id == 74720 {
        fund(&mut g, A, &c.def);
        let id = cast(&mut g, A, &c.def, 0, false);
        (id, id)
    } else {
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        (src, cast(&mut g, p, &d, 0, false))
    };
    let n = g.stack.len();
    assert_eq!(n, if c.id == 57634 { 3 } else { 2 });
    assert_eq!(g.stack[n - 2].object_id, id);
    assert!(g.stack[n - 1].is_ability);
    assert_eq!(g.stack[n - 1].object_id, src);
    assert_eq!(g.stack[n - 1].controller, A);
    if matches!(c.id, 9756 | 57634..=57636) {
        assert_eq!(g.stack[n - 1].targets, vec![Target::Player(B)]);
    }
    for remove in [false, true] {
        let mut h = g.clone();
        if remove {
            cancel(&mut h, id);
        }
        resolve(&mut h, true);
        match c.id {
            912 | 913 => assert_eq!(h.player(A).unwrap().life, 23),
            1773 | 40676 => {
                draw(&h, 1);
                if !remove && c.id == 40676 {
                    response(&mut h, id);
                }
            }
            9756 => {
                assert_eq!(h.counter_count(src, PLUS), 1);
                assert_eq!(
                    h.player(B).unwrap().life,
                    20 - h.calculated_power(src).unwrap()
                );
            }
            57634..=57636 => assert_eq!(h.player(B).unwrap().life, 17),
            72119 => assert_eq!(h.object(src).unwrap().name.to_string(), "Spitfire Bastion"),
            74720 => {
                assert_eq!(h.stack.len(), 2 + usize::from(!remove));
                for _ in 0..2 {
                    assert_ne!(h.stack.last().unwrap().object_id, id);
                    resolve(&mut h, true);
                }
                assert_eq!(h.player(A).unwrap().life, 26);
            }
            _ => unreachable!(),
        }
        if !remove {
            assert_eq!(h.stack.last().unwrap().object_id, id);
        }
    }
}
fn located(
    g: &mut GameState,
    p: PlayerId,
    owner: PlayerId,
    d: &CardDefinition,
    z: Zone,
    commander: bool,
) -> ObjectId {
    let id = g.create_object_from_definition(d, owner, z);
    if commander {
        g.set_as_commander(id, p);
    }
    if z != Zone::Hand {
        grant(g, id, p, z);
    }
    let stable = g.object(id).unwrap().stable_id;
    g.turn.priority_player = Some(p);
    let action = ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
        .expect("spell from permitted zone");
    perform(g, action, 0, false);
    g.find_object_by_stable_id(stable).unwrap()
}
fn remote(c: &Case) {
    let mut g = game();
    stock(&mut g);
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let p = if c.id == 26535 { B } else { A };
    let owner = if matches!(c.id, 45585 | 71906) { B } else { p };
    let z = match c.id {
        3776 | 9093 | 44819 | 57288 | 66393 => Zone::Graveyard,
        29944 | 29946 => Zone::Hand,
        _ => Zone::Exile,
    };
    let d = if c.id == 66393 {
        CardDefinitionBuilder::new(CardId::new(), "Chosen")
            .card_types(vec![CardType::Instant])
            .mana_cost(ManaCost::new())
            .with_spell_effect(vec![tap(src)])
            .build()
    } else {
        boon("Remote", 0)
    };
    let old = if z == Zone::Hand {
        let id = g.create_object_from_definition(&d, A, Zone::Graveyard);
        Some(g.object(id).unwrap().stable_id)
    } else {
        None
    };
    let id = located(&mut g, p, owner, &d, z, false);
    check(&g, src, id);
    if c.id == 9093 {
        assert_eq!(g.stack[1].targets, vec![Target::Player(B)]);
    }
    if c.id == 66393 {
        assert!(tokens(&g).is_empty());
        assert_eq!(g.stack[0].targets, vec![Target::Object(src)]);
    }
    for remove in [false, true] {
        let mut h = g.clone();
        if remove {
            cancel(&mut h, id);
        }
        resolve(&mut h, true);
        match c.id {
            3776 => assert_eq!(h.player(A).unwrap().life, 17),
            9093 => assert_eq!(h.player(B).unwrap().life, 18),
            26535 | 57288 | 72404 => {
                draw(&h, 1);
                if !remove && c.id == 26535 {
                    response(&mut h, id);
                }
            }
            29944 | 29946 => {
                let key = old.unwrap();
                assert_eq!(
                    h.stack.last().unwrap().object_id,
                    h.find_object_by_stable_id(key).unwrap()
                );
                resolve(&mut h, true);
                assert_eq!(h.player(A).unwrap().life, 21);
                assert!(
                    h.player(A)
                        .unwrap()
                        .graveyard
                        .contains(&h.find_object_by_stable_id(key).unwrap())
                );
            }
            44819 | 45585 | 71906 => {
                assert_eq!(h.counter_count(src, PLUS), 1);
                if c.id == 44819 {
                    draw(&h, 1);
                }
            }
            54547 => {
                assert_eq!(tokens(&h).len(), 1);
                assert!(
                    h.battlefield
                        .iter()
                        .any(|&id| h.counter_count(id, PLUS) == 1)
                );
            }
            66393 => {
                assert_eq!(tokens(&h).len(), 1);
                if !remove {
                    assert_eq!(h.stack[0].targets, vec![Target::Object(src)]);
                }
            }
            71769 => assert_eq!(h.player(A).unwrap().life, 22),
            _ => unreachable!(),
        }
        assert_eq!(h.stack.len(), usize::from(!remove));
        if !remove {
            assert_eq!(h.stack[0].object_id, id);
        }
    }
}
fn itself(c: &Case) {
    let mut g = game();
    stock(&mut g);
    let foe = g.create_object_from_definition(&body("Victim"), B, Zone::Battlefield);
    if c.id == 16408 {
        g.create_object_from_definition(&c.def, A, Zone::Graveyard);
    }
    if c.id == 50488 {
        let mut h = g.clone();
        let id = h.create_object_from_definition(&c.def, A, Zone::Hand);
        h.move_object_by_effect(id, Zone::Battlefield).unwrap();
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut h, &mut q).unwrap();
        put_triggers_on_stack_with_dm(&mut h, &mut q, &mut First).unwrap();
        assert!(h.stack.is_empty());
    }
    fund(&mut g, A, &c.def);
    let id = cast(&mut g, A, &c.def, 0, false);
    check(&g, id, id);
    for remove in [false, true] {
        let mut h = g.clone();
        if remove {
            cancel(&mut h, id);
        }
        resolve(&mut h, true);
        assert_eq!(h.stack.len(), usize::from(!remove));
        match c.id {
            16408 => assert_eq!(
                h.battlefield
                    .iter()
                    .filter(|&&o| h.object(o).unwrap().name == c.def.card.name)
                    .count(),
                1 + usize::from(remove)
            ),
            37498 => draw(&h, 4),
            50488 => assert_eq!(tokens(&h).len(), 6),
            70890 => assert!(!h.battlefield.contains(&foe)),
            _ => unreachable!(),
        }
    }
}
fn through_priority(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    pass(g, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut Decide(true)).unwrap();
}
fn other(c: &Case, variant: bool) {
    let mut g = game();
    if c.id == 45714 {
        g.create_object_from_definition(&boon("Cascade", 1), A, Zone::Library);
        fund(&mut g, A, &c.def);
        let id = cast(&mut g, A, &c.def, 0, false);
        check(&g, id, id);
        resolve(&mut g, true);
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack[0].object_id, id);
        resolve(&mut g, true);
        assert_eq!(g.player(A).unwrap().life, 21);
        through_priority(&mut g);
        assert_eq!(g.stack.len(), 1);
        resolve(&mut g, true);
        assert_eq!(g.player(B).unwrap().life, 18);
        return;
    }
    let z = match c.id {
        59842 => Zone::Graveyard,
        70795 | 37481 => {
            if variant {
                Zone::Hand
            } else {
                Zone::Graveyard
            }
        }
        _ => Zone::Battlefield,
    };
    let src = g.create_object_from_definition(&c.def, A, z);
    let key = g.object(src).unwrap().stable_id;
    let p = if c.id == 74110 || c.id == 67109 && variant {
        B
    } else {
        A
    };
    let mut d = boon("Original", 3);
    let mut old = None;
    let mut victim = None;
    match c.id {
        50988 | 50989 if c.id == 50988 || !variant => {
            old = Some(g.create_object_from_definition(&d, A, Zone::Graveyard));
        }
        50989 => {
            g.add_counters(src, CounterType::Quest, 2).unwrap();
        }
        52088 | 52094 | 64033 => {
            g.create_object_from_definition(
                &boon("Follow-up", if variant { 3 } else { 2 }),
                A,
                Zone::Library,
            );
        }
        59842 => {
            d = body("Commander");
        }
        26835 => {
            stock(&mut g);
            d = boon("Expensive", 6);
            g.remove_summoning_sickness(src);
            ironsmith::special_actions::perform_activate_mana_ability(
                &mut g, A, src, 0, &mut First,
            )
            .unwrap();
        }
        70795 | 37481 => {
            victim = Some(g.create_object_from_definition(&body("Opponent"), B, Zone::Battlefield));
            d = CardDefinitionBuilder::new(CardId::new(), "Eldrazi")
                .card_types(vec![CardType::Creature])
                .subtypes(vec![Subtype::Eldrazi])
                .mana_cost(ManaCost::from_generic(7))
                .power_toughness(PowerToughness::fixed(7, 7))
                .build();
        }
        10644 => {
            g.add_counters(src, CounterType::Charge, 3).unwrap();
            if variant {
                d = CardDefinitionBuilder::new(CardId::new(), "Sacrifice Chalice")
                    .card_types(vec![CardType::Instant])
                    .mana_cost(ManaCost::from_generic(3))
                    .additional_cost(TotalCost::from_cost(Cost::sacrifice(
                        ObjectFilter::specific(src).in_zone(Zone::Battlefield),
                    )))
                    .with_spell_effect(vec![Effect::gain_life(1)])
                    .build();
            }
        }
        _ => {}
    }
    if c.id == 26835 {
        mana(&mut g, A, 5);
    } else {
        fund(&mut g, p, &d);
    }
    let id = located(&mut g, p, p, &d, Zone::Hand, c.id == 59842);
    if variant && matches!(c.id, 10644 | 70795 | 37481) {
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].object_id, id);
        if c.id == 10644 {
            assert!(!g.battlefield.contains(&src));
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().life, 21);
        }
        return;
    }
    if c.id == 26835 {
        assert_eq!(g.stack.len(), 2);
        assert!(g.stack[1].is_ability);
        assert_eq!(g.stack[0].object_id, id);
    } else {
        check(&g, src, id);
    }
    if c.id == 10644 {
        g.move_object_by_effect(src, Zone::Graveyard).unwrap();
        resolve(&mut g, true);
        assert!(g.stack.is_empty());
        assert_eq!(g.player(A).unwrap().life, 20);
        return;
    }
    if c.id == 50988 {
        g.move_object_by_effect(old.unwrap(), Zone::Exile).unwrap();
    }
    if c.id == 74110 && variant {
        mana(&mut g, B, 2);
    }
    for remove in [false, true] {
        if remove && matches!(c.id, 74110 | 67109 | 37481) {
            continue;
        }
        let mut h = g.clone();
        if remove {
            cancel(&mut h, id);
        }
        match c.id {
            64033 => {
                // Select the optional revealed card (the generic Decide
                // implementation defaults to the minimum of zero).
                resolve_stack_entry_with(&mut h, &mut First)
                    .unwrap()
                    .expect_complete();
            }
            70795 => {
                through_priority(&mut h);
                assert_eq!(h.stack.len(), usize::from(!remove) + 1);
                resolve(&mut h, true);
            }
            _ => resolve(&mut h, true),
        }
        match c.id {
            50988 | 50989 if old.is_some() => {
                assert_eq!(h.counter_count(src, CounterType::Quest), 1)
            }
            52088 if variant => draw(&h, 1),
            74110 if variant => assert_eq!(h.player(B).unwrap().mana_pool.total(), 0),
            50989 | 74110 | 52088 | 52094 | 64033 => {
                assert_eq!(h.stack.len(), usize::from(!remove) + 1);
                let top = h.stack.last().unwrap();
                assert_ne!(top.object_id, id);
                assert_eq!(top.controller, A);
                resolve(&mut h, true);
                assert_eq!(h.player(A).unwrap().life, 21);
                assert_eq!(h.player(B).unwrap().life, 20);
            }
            59842 => assert!(
                h.battlefield
                    .contains(&h.find_object_by_stable_id(key).unwrap())
            ),
            26835 => draw(&h, 1),
            70795 => {
                assert_eq!(h.player(B).unwrap().hand.len(), 1);
                assert!(!h.battlefield.contains(&victim.unwrap()));
            }
            37481 => {
                assert_eq!(h.damage_on(victim.unwrap()), 5);
                assert!(!h.battlefield.contains(&id));
                let k = h.object(id).unwrap().stable_id;
                resolve(&mut h, true);
                let permanent = h.find_object_by_stable_id(k).unwrap();
                assert!(h.battlefield.contains(&permanent));
                assert_eq!(h.damage_on(permanent), 0);
                continue;
            }
            67109 => {
                let opponent = if p == A { B } else { A };
                assert_eq!(g.stack[1].targets, vec![Target::Player(opponent)]);
                assert_eq!(h.player(opponent).unwrap().life, 17);
                assert_eq!(h.player(p).unwrap().life, 20);
            }
            _ => unreachable!(),
        }
        assert_eq!(h.stack.len(), usize::from(!remove));
        if !remove {
            assert_eq!(h.stack[0].object_id, id);
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "spell" => {
            watch(c, false);
            if matches!(c.id, 6953 | 37494 | 54636 | 56152) {
                watch(c, true);
            }
        }
        "target" => {
            target(c, false, false);
            if c.id == 38386 {
                target(c, false, true);
            }
            if matches!(
                c.id,
                21507
                    | 29866
                    | 40094
                    | 42151
                    | 46612
                    | 48684
                    | 56492
                    | 58196
                    | 58340
                    | 67869
                    | 68369
            ) {
                target(c, true, false);
            }
        }
        "sacrifice" => {
            for ability in [false, true] {
                sacrifice(c, ability, false);
                if matches!(c.id, 9832 | 25395 | 41370) {
                    sacrifice(c, ability, true);
                }
            }
        }
        "history" => history(c),
        "remote" => remote(c),
        "itself" => itself(c),
        "other" => {
            other(c, false);
            if matches!(c.id, 50989 | 52088 | 74110 | 70795 | 37481 | 67109 | 10644) {
                other(c, true);
            }
        }
        _ => unreachable!(),
    }
}
