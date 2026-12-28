//! Track public reveals, use real cost announcements, and isolate resolution of printed programs.
use super::*;
use ironsmith::{
    DecisionMaker, LegalAction, ManaCost, ManaSymbol, PriorityLoopState, PriorityResponse,
    StackEntry, Step, Subtype, Target, TriggerQueue, compute_legal_actions,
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
    public: Vec<ObjectId>,
    choose: Option<ObjectId>,
    dragons: bool,
    decline: bool,
    keys: Vec<ironsmith::ids::StableId>,
    ordered: usize,
}
impl DecisionMaker for Pay {
    fn view_cards(
        &mut self,
        g: &GameState,
        p: PlayerId,
        cards: &[ObjectId],
        ctx: &ViewCardsContext,
    ) {
        if ctx.public {
            self.keys.extend(
                cards
                    .iter()
                    .filter_map(|&x| g.object(x).map(|o| o.stable_id)),
            );
            self.public.extend_from_slice(cards);
        }
        if ctx.public && p == B {
            self.seen.extend_from_slice(cards);
        }
    }
    fn decide_order(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::OrderContext,
    ) -> Vec<ObjectId> {
        self.ordered = c.items.len();
        c.items.iter().rev().map(|x| x.0).collect()
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let [r] = c.requirements.as_slice()
            && r.legal_targets.contains(&Target::Player(B))
        {
            return vec![Target::Player(B)];
        }
        SelectFirstDecisionMaker.decide_targets(g, c)
    }
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        !self.decline && SelectFirstDecisionMaker.decide_boolean(g, c)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if self.dragons {
            return c
                .candidates
                .iter()
                .filter(|o| o.legal && g.current_has_subtype(o.id, Subtype::Dragon))
                .map(|o| o.id)
                .collect();
        }
        if let Some(x) = self.choose
            && c.candidates.iter().any(|o| o.id == x && o.legal)
        {
            return vec![x];
        }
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
use ironsmith::{
    AbilityKind, TriggerEvent,
    events::{DamageEvent, DamageTarget, EventCause},
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes,
        put_triggers_on_stack_with_dm, try_drain_pending_trigger_events,
    },
};
fn resolve(g: &mut GameState, dm: &mut dyn DecisionMaker) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete()
}
fn spell(g: &mut GameState, c: &Case, targets: Vec<Target>, x: u32) {
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.object_mut(id).unwrap().x_value = Some(x);
    let req = extract_target_requirements_from_program_with_modes(
        g,
        c.def.spell_effect.as_ref().unwrap(),
        A,
        Some(id),
        None,
    );
    if (10535..=10540).contains(&c.id) {
        assert_eq!(
            req.len(),
            1,
            "Cerebral Eruption has exactly one target opponent"
        );
    }
    for t in &targets {
        assert!(
            req.iter().any(|r| r.legal_targets.contains(t)),
            "target unavailable: {t:?}"
        );
    }
    let mut entry = StackEntry::new(id, A).with_targets(targets).with_x(x);
    entry.target_assignments = build_target_assignments(&req, &entry.targets, 0).unwrap();
    g.push_to_stack(entry);
}
const C: PlayerId = PlayerId(2);
const D: PlayerId = PlayerId(3);

fn table() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
    g.set_random_seed(810);
    g.enable_two_headed_giant(vec![vec![A, B], vec![C, D]])
        .unwrap();
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    assert_eq!(pools(&g), [30; 4]);
    assert!(g.are_opponents(A, C) && g.are_opponents(A, D) && !g.are_opponents(A, B));
    g
}
fn pools(g: &GameState) -> [i32; 4] {
    [A, B, C, D].map(|p| g.player(p).unwrap().life)
}
fn probe(name: &str, t: CardType, cost: Vec<ManaSymbol>) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![t])
        .power_toughness(PowerToughness::fixed(4, 7))
        .mana_cost(ManaCost::from_symbols(cost))
        .build()
}
fn card(g: &mut GameState, p: PlayerId, z: Zone, n: u8) -> ObjectId {
    g.create_object_from_definition(
        &probe("Probe", CardType::Creature, vec![ManaSymbol::Generic(n)]),
        p,
        z,
    )
}
fn land(g: &mut GameState, p: PlayerId, z: Zone, sub: Subtype) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Land")
        .card_types(vec![CardType::Land])
        .subtypes(vec![sub])
        .build();
    g.create_object_from_definition(&d, p, z)
}
fn ability(g: &mut GameState, c: &Case, targets: Vec<Target>) -> ObjectId {
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let act = matches!(
        c.id,
        1561 | 57541 | 31139..=31141 | 72757 | 22331 | 59360 | 34797 | 27600 | 27601 | 71126
    );
    let programs = c
        .def
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Activated(x) if act => Some(x.effects.clone()),
            AbilityKind::Triggered(x) if !act => Some(x.effects.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    let prog = if matches!(c.id, 34797 | 70259 | 70260 | 70264 | 70267) {
        programs.last()
    } else {
        programs.first()
    }
    .expect("printed ability")
    .clone();
    g.push_to_stack(StackEntry::ability(id, A, prog).with_targets(targets));
    id
}
fn exposed(g: &GameState, id: ObjectId) -> bool {
    g.hand_card_has_active_reveal(id)
        || g.stack.iter().any(|e| {
            e.tagged_objects
                .get(&ironsmith::tag::TagKey::from(
                    ironsmith::effects::PUBLIC_REVEALED_TAG,
                ))
                .is_some_and(|t| t.iter().any(|o| o.object_id == id && o.zone == Zone::Hand))
        })
}
fn pay(c: &Case) {
    let mut g = game();
    if c.id == 37958 {
        let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
        card(&mut g, A, Zone::Hand, 2);
        g.reveal_hand_this_turn(A);
        assert!(g.hand_revealed_by_effect(A));
        let x = land(&mut g, A, Zone::Hand, Subtype::Forest);
        assert!(cast(&g, id).is_none());
        g.move_object_by_effect(x, Zone::Library).unwrap();
        announce(&mut g, id, false);
        assert_eq!(g.stack.len(), 1);
        return;
    }
    if matches!(c.id, 32354 | 32355) {
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        fund(&mut g, "C");
        card(&mut g, A, Zone::Hand, 1);
        card(&mut g, A, Zone::Hand, 2);
        assert!(abilities(&g, id).is_empty());
        let red = probe("Red", CardType::Instant, vec![ManaSymbol::Red]);
        let x = g.create_object_from_definition(&red, A, Zone::Hand);
        assert!(abilities(&g, id).is_empty());
        let y = g.create_object_from_definition(&red, A, Zone::Hand);
        let a = activate(&g, id);
        let dm = perform(&mut g, a, false);
        assert!(dm.seen.contains(&x) && dm.seen.contains(&y));
        if c.id == 32355 {
            assert!(exposed(&g, x) && exposed(&g, y));
            g.move_object_by_effect(x, Zone::Graveyard).unwrap();
            card(&mut g, A, Zone::Library, 4);
            resolve(&mut g, &mut Pay::default());
            assert_eq!(g.player(A).unwrap().hand.len(), 4);
            assert!(!exposed(&g, y));
        }
        return;
    }
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let target = card(&mut g, B, Zone::Battlefield, 3);
    fund(
        &mut g,
        match c.id {
            9286 | 9287 => "CCCCCC",
            10994 | 10995 => "CCG",
            _ => "CCC",
        },
    );
    assert!(cast(&g, id).is_none());
    let x = card(&mut g, A, Zone::Hand, 4);
    let y = card(&mut g, A, Zone::Hand, 4);
    let dm = announce(&mut g, id, false);
    let shown = [x, y]
        .into_iter()
        .filter(|o| dm.seen.contains(o))
        .collect::<Vec<_>>();
    assert_eq!(shown.len(), 1);
    for remove in [false, true] {
        let mut h = g.clone();
        if matches!(c.id, 9286 | 68763 | 10995) {
            assert!(exposed(&h, shown[0]));
        }
        if remove {
            h.move_object_by_effect(shown[0], Zone::Graveyard).unwrap();
        }
        if c.id == 68762 && remove {
            h.add_counters(target, CounterType::PlusOnePlusOne, 1)
                .unwrap();
        }
        let key = h.object(target).unwrap().stable_id;
        resolve(&mut h, &mut Pay::default());
        if matches!(c.id, 10994 | 10995) {
            assert_eq!(h.damage_on(target), 4);
        } else {
            let now = h.find_object_by_stable_id(key).unwrap();
            assert_eq!(
                h.object(now).unwrap().zone,
                if c.id == 68762 && remove {
                    Zone::Battlefield
                } else {
                    Zone::Exile
                }
            );
        }
        assert!(!exposed(&h, shown[0]));
    }
}
fn scent(c: &Case) {
    for n in 0..=2 {
        let mut g = game();
        let target = creature(&mut g, "Recipient", 4, 7);
        let mut t = vec![Target::Object(target)];
        if c.id == 56577 {
            let spell = card(&mut g, B, Zone::Stack, 1);
            g.push_to_stack(StackEntry::new(spell, B));
            t = vec![Target::Object(spell)];
            g.player_mut(B)
                .unwrap()
                .mana_pool
                .add(ManaSymbol::Colorless, 1);
        }
        if c.id == 56580 {
            t.clear();
        }
        spell(&mut g, c, t, 0);
        let pip = symbol(b"URGWB"[c.id - 56577]);
        let shown: Vec<_> = (0..n)
            .map(|_| {
                g.create_object_from_definition(
                    &probe("Color", CardType::Instant, vec![pip]),
                    A,
                    Zone::Hand,
                )
            })
            .collect();
        let other = card(&mut g, A, Zone::Hand, 4);
        let mut dm = Pay::default();
        resolve(&mut g, &mut dm);
        assert!(shown.iter().all(|x| dm.public.contains(x)));
        assert!(!dm.public.contains(&other));
        match c.id {
            56577 => assert_eq!(g.stack.is_empty(), n > 1),
            56578 => assert_eq!(g.damage_on(target), n as u32),
            56579 => assert_eq!(g.current_power(target), Some(4 + n)),
            56580 => assert_eq!(g.player(A).unwrap().life, 20 + 2 * n),
            56581 => assert_eq!(g.current_power(target), Some(4 - n)),
            _ => panic!(),
        }
    }
}
fn seen(dm: &Pay, old: ObjectId, now: ObjectId) -> bool {
    dm.public.contains(&old) || dm.public.contains(&now)
}
fn parley(c: &Case) {
    for land_first in [true, false] {
        let mut g = game();
        let src = if matches!(c.id, 55003 | 57526) {
            spell(&mut g, c, vec![], 0);
            None
        } else {
            Some(ability(&mut g, c, vec![]))
        };
        if c.id == 57528 {
            g.move_object_by_effect(src.unwrap(), Zone::Graveyard)
                .unwrap();
        }
        let mut expected = vec![];
        for p in [A, B] {
            card(&mut g, p, Zone::Library, 7);
            let top = if land_first && p == A {
                land(&mut g, p, Zone::Library, Subtype::Swamp)
            } else {
                card(&mut g, p, Zone::Library, 3)
            };
            expected.push((p, top, g.object(top).unwrap().stable_id));
        }
        let mut dm = Pay::default();
        resolve(&mut g, &mut dm);
        for (p, top, key) in expected {
            let now = g.find_object_by_stable_id(key).unwrap();
            assert!(g.player(p).unwrap().hand.contains(&now));
            assert!(seen(&dm, top, now));
            assert_eq!(g.player(p).unwrap().library.len(), 1);
        }
        let n = if land_first { 1 } else { 2 };
        match c.id {
            1913 | 57527 => assert_eq!(
                g.counter_count(src.unwrap(), CounterType::PlusOnePlusOne),
                n
            ),
            57528 => assert!(g.battlefield.is_empty()),
            57541 => assert_eq!(g.player(A).unwrap().life, 20 + n as i32),
            1561 => assert_eq!(g.player(B).unwrap().life, 17),
            _ => {}
        }
    }
}
fn value(c: &Case) {
    use ManaSymbol::*;
    let eruption = (10535..=10540).contains(&c.id);
    let prophet = c.name == "Twilight Prophet";
    for test in [false, true] {
        let mut g = if c.id == 70264 { table() } else { game() };
        let who = if eruption { B } else { A };
        let (top, mv) = if test && matches!(c.id, 10280 | 55110 | 70267) {
            let defs =
                super::subject(&serde_json::json!({"route":"wear-tear","faces":["Wear","Tear"]}));
            for d in &defs {
                g.register_linked_face_definition(d);
            }
            (
                g.create_object_from_definition(&defs[0], who, Zone::Library),
                3,
            )
        } else if test && matches!(c.id, 10536 | 15385 | 47731 | 55108 | 70259) {
            (
                g.create_object_from_definition(
                    &probe("X spell", CardType::Instant, vec![X, Blue, Black]),
                    who,
                    Zone::Library,
                ),
                2,
            )
        } else if test && matches!(c.id, 10279 | 10535 | 10537 | 15386 | 47732 | 55109 | 70260) {
            (land(&mut g, who, Zone::Library, Subtype::Swamp), 0)
        } else {
            (
                g.create_object_from_definition(
                    &probe("Spell", CardType::Instant, vec![Generic(2), Green, Red]),
                    who,
                    Zone::Library,
                ),
                4,
            )
        };
        let key = g.object(top).unwrap().stable_id;
        let mut dm = Pay::default();
        if eruption {
            let victim = card(&mut g, B, Zone::Battlefield, 2);
            spell(&mut g, c, vec![Target::Player(B)], 0);
            let fizzles = c.id == 10538 && test;
            if fizzles {
                let ley = super::subject(
                    &serde_json::json!({"route":"leyline-of-sanctity","faces":["Leyline of Sanctity"]}),
                );
                g.create_object_from_definition(&ley[0], B, Zone::Battlefield);
            }
            resolve(&mut g, &mut dm);
            assert_eq!(dm.public.contains(&top), !fizzles);
            assert_eq!(g.player(B).unwrap().library.last(), Some(&top));
            let damage = if fizzles { 0 } else { mv };
            assert_eq!(g.damage_on(victim), damage as u32);
            assert_eq!(g.player(B).unwrap().life, 20 - damage);
            assert_eq!(g.player(A).unwrap().hand.len(), usize::from(mv == 0));
            assert_eq!(g.player(A).unwrap().graveyard.len(), usize::from(mv != 0));
            continue;
        }
        if prophet {
            g.grant_citys_blessing(A);
        }
        let saddled = c.id == 10277 && test;
        if matches!(c.name.as_str(), "Caustic Bronco" | "Ruin Raider") {
            let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            let raider = c.name == "Ruin Raider";
            let x = if raider {
                creature(&mut g, "Attacker", 1, 2)
            } else {
                src
            };
            if saddled {
                g.set_saddled_until_end_of_turn(src);
            }
            g.remove_summoning_sickness(x);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            let mut q = TriggerQueue::new();
            ironsmith::apply_attacker_declarations(
                &mut g,
                &mut ironsmith::CombatState::default(),
                &mut q,
                &[ironsmith::AttackerDeclaration {
                    creature: x,
                    target: ironsmith::AttackTarget::Player(B),
                }],
            )
            .unwrap();
            if raider {
                g.turn.phase = Phase::Ending;
                g.turn.step = Some(Step::End);
                ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
            }
            q.entries.retain(|e| e.source == src);
            assert_eq!(q.entries.len(), 1);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
            if c.id == 10277 {
                g.move_object_by_effect(src, Zone::Graveyard).unwrap();
            }
        } else {
            ability(&mut g, c, vec![]);
        }
        resolve(&mut g, &mut dm);
        let now = g.find_object_by_stable_id(key).unwrap();
        assert!(seen(&dm, top, now));
        assert!(g.player(A).unwrap().hand.contains(&now));
        if c.id == 70264 {
            assert_eq!(pools(&g), [30 + mv, 30 + mv, 30 - 2 * mv, 30 - 2 * mv]);
        } else {
            assert_eq!(
                g.player(A).unwrap().life,
                if prophet {
                    20 + mv
                } else if saddled {
                    20
                } else {
                    20 - mv
                }
            );
            assert_eq!(
                g.player(B).unwrap().life,
                if prophet || saddled { 20 - mv } else { 20 }
            );
        }
    }
}
fn hand(c: &Case) {
    for small in [false, true] {
        let mut g = game();
        let mut dm = Pay::default();
        if c.id == 50056 {
            ability(&mut g, c, vec![]);
            if !small {
                let x =
                    g.create_object_from_definition(&body(vec![Subtype::Dinosaur]), A, Zone::Hand);
                dm.choose = Some(x);
            }
            resolve(&mut g, &mut dm);
            assert_eq!(g.player(A).unwrap().life, if small { 20 } else { 22 });
            continue;
        }
        let hand: Vec<_> = (0..if small { 1 } else { 2 })
            .map(|_| card(&mut g, B, Zone::Hand, 2))
            .collect();
        let targets = vec![Target::Player(B)];
        match c.id {
            459 => {
                let id = ability(&mut g, c, targets);
                if small {
                    g.move_object_by_effect(id, Zone::Graveyard).unwrap();
                }
            }
            4923 => {
                for _ in 0..3 {
                    g.create_object_from_definition(
                        &body(vec![Subtype::Ally]),
                        A,
                        Zone::Battlefield,
                    );
                }
                ability(&mut g, c, targets);
            }
            42480 => {
                for _ in 0..3 {
                    land(&mut g, A, Zone::Battlefield, Subtype::Swamp);
                }
                spell(&mut g, c, targets, 0);
            }
            72757 => {
                ability(&mut g, c, targets);
                resolve(&mut g, &mut dm);
                assert!(g.player(B).unwrap().hand.is_empty());
                assert_eq!(g.exile.len(), hand.len());
                assert!(g.exile.iter().all(|&id| !g.is_face_down(id)));
                assert!(!dm.public.iter().any(|x| hand.contains(x)));
                continue;
            }
            50726 => {
                g.reveal_hand_this_turn(B);
                card(&mut g, B, Zone::Library, 1);
                let top = card(&mut g, B, Zone::Library, 4);
                let choice = if small { top } else { hand[0] };
                let key = g.object(choice).unwrap().stable_id;
                dm.choose = Some(choice);
                spell(&mut g, c, targets, 0);
                resolve(&mut g, &mut dm);
                assert_eq!(
                    g.player(B).unwrap().library.first().copied(),
                    g.find_object_by_stable_id(key)
                );
                continue;
            }
            _ => spell(&mut g, c, targets, 0),
        }
        resolve(&mut g, &mut dm);
        let count = if c.id == 459 {
            usize::from(!small)
        } else {
            hand.len()
        };
        assert_eq!(hand.iter().filter(|x| dm.public.contains(x)).count(), count);
        let lost = if c.id == 45697 { count } else { count.min(1) };
        assert_eq!(g.player(B).unwrap().graveyard.len(), lost);
        assert_eq!(g.player(B).unwrap().hand.len(), hand.len() - lost);
    }
}
fn hit(c: &Case) {
    if c.id == 4101 {
        for n in [5, 6] {
            let mut g = game();
            let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            for i in 1..=n {
                card(&mut g, A, Zone::Hand, i);
            }
            g.reveal_hand_this_turn(A);
            assert!(g.hand_revealed_by_effect(A));
            damage_trigger(&mut g, src, 1);
            resolve(&mut g, &mut Pay::default());
            assert_eq!(g.player(B).unwrap().has_lost, n == 6);
        }
        return;
    }
    if c.id == 31141 {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        g.remove_summoning_sickness(id);
        fund(&mut g, "CCCB");
        let a = activate(&g, id);
        perform(&mut g, a, false);
        assert_eq!(g.stack[0].targets, [Target::Player(B)]);
        resolve(&mut g, &mut Pay::default());
        assert_eq!(g.player(B).unwrap().life, 18);
        return;
    }
    let mut repeats = 0;
    let samples = if matches!(c.id, 31139 | 41791) { 48 } else { 1 };
    for seed in 1..=samples {
        let mut g = game();
        g.set_random_seed(seed);
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let hand = [
            card(&mut g, B, Zone::Hand, 1),
            card(&mut g, B, Zone::Hand, 2),
        ];
        let mut previous = None;
        for amount in [1, 5] {
            if c.id < 40000 {
                let prog = c
                    .def
                    .abilities
                    .iter()
                    .find_map(|x| match &x.kind {
                        AbilityKind::Activated(a) => Some(a.effects.clone()),
                        _ => None,
                    })
                    .unwrap();
                g.push_to_stack(
                    StackEntry::ability(src, A, prog).with_targets(vec![Target::Player(B)]),
                );
            } else {
                damage_trigger(&mut g, src, amount);
            }
            let mut dm = Pay::default();
            resolve(&mut g, &mut dm);
            let shown = hand
                .into_iter()
                .filter(|x| dm.public.contains(x))
                .collect::<Vec<_>>();
            assert_eq!(shown.len(), 1);
            assert!(!exposed(&g, shown[0]));
            assert_eq!(g.player(B).unwrap().hand.len(), 2);
            if previous == Some(shown[0]) {
                repeats += 1;
            }
            previous = Some(shown[0]);
        }
    }
    if samples > 1 {
        // Fixed-seed sample detects both exclusion of the last card and forced repeats.
        assert!(repeats > 0 && repeats < samples);
    }
}
fn damage_trigger(g: &mut GameState, src: ObjectId, n: u32) {
    let e = TriggerEvent::new_with_provenance(
        DamageEvent::with_cause(
            src,
            DamageTarget::Player(B),
            n,
            true,
            EventCause::combat_damage(src),
        ),
        Default::default(),
    );
    let mut q = TriggerQueue::new();
    q.entries.extend(ironsmith::check_triggers(g, &e));
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pay::default()).unwrap();
}
fn draw(c: &Case) {
    for land_top in [false, true] {
        let mut g = game();
        let other = card(&mut g, A, Zone::Hand, 1);
        let top = if c.id == 76407 {
            card(&mut g, A, Zone::Library, if land_top { 3 } else { 2 })
        } else if land_top {
            land(&mut g, A, Zone::Library, Subtype::Island)
        } else {
            g.create_object_from_definition(
                &probe("Other", CardType::Instant, vec![ManaSymbol::Blue]),
                A,
                Zone::Library,
            )
        };
        let key = g.object(top).unwrap().stable_id;
        let mut dm = Pay {
            decline: c.id == 76407,
            ..Default::default()
        };
        let track = matches!(c.id, 69335 | 69336);
        let src = if track {
            spell(&mut g, c, vec![], 0);
            None
        } else {
            Some(ability(&mut g, c, vec![]))
        };
        let loyalty = if c.id == 34797 {
            let x = src.unwrap();
            g.add_counters(x, CounterType::Loyalty, 3).unwrap();
            g.counter_count(x, CounterType::Loyalty)
        } else {
            0
        };
        resolve(&mut g, &mut dm);
        let now = g.find_object_by_stable_id(key).unwrap();
        assert!(dm.keys.contains(&key) || seen(&dm, top, now));
        assert!(!dm.public.contains(&other));
        if c.id == 34797 {
            assert_eq!(
                g.counter_count(src.unwrap(), CounterType::Loyalty),
                loyalty - u32::from(!land_top)
            );
        }
        let expected = if track && !land_top {
            Zone::Library
        } else if matches!(c.id, 59360 | 22331) && !land_top {
            Zone::Graveyard
        } else {
            Zone::Hand
        };
        assert_eq!(g.object(now).unwrap().zone, expected);
        if expected == Zone::Library {
            assert_eq!(g.player(A).unwrap().library.last(), Some(&top));
        }
    }
}
fn reflex(c: &Case) {
    for success in [false, true] {
        let mut g = game();
        let blast = c.id < 10000;
        let mut witness = vec![];
        if blast {
            if success {
                witness.push(card(&mut g, A, Zone::Library, 4));
            }
            land(&mut g, A, Zone::Library, Subtype::Island);
            spell(&mut g, c, vec![], 0);
        } else {
            // Resolve the Siege so it enters with its defense counters,
            // protector and actual zone-change event.
            let siege = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(siege, A));
            resolve(&mut g, &mut Pay::default());
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert_eq!(q.entries.len(), 1, "one Siege enters trigger");
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Pay::default()).unwrap();
            if success {
                for _ in 0..2 {
                    witness.push(g.create_object_from_definition(
                        &body(vec![Subtype::Dragon]),
                        A,
                        Zone::Hand,
                    ));
                }
            }
        }
        assert!(
            g.stack
                .last()
                .expect("untargeted original ability")
                .targets
                .is_empty()
        );
        let mut dm = Pay::default();
        dm.dragons = !blast && success;
        resolve(&mut g, &mut dm);
        assert!(witness.iter().all(|x| dm.public.contains(x)));
        assert_eq!(g.player(B).unwrap().life, 20);
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
        if blast && !success {
            assert!(g.stack.is_empty());
            continue;
        }
        assert_eq!(
            g.stack
                .last()
                .expect("reflexive trigger, including zero Dragons")
                .targets,
            [Target::Player(B)]
        );
        if blast {
            assert!(g.player(A).unwrap().library.contains(&witness[0]));
        }
        resolve(&mut g, &mut dm);
        assert_eq!(g.player(B).unwrap().life, if success { 16 } else { 18 });
    }
}
fn library(c: &Case) {
    for found in [false, true] {
        let mut g = game();
        let mut dm = Pay::default();
        let mill = matches!(c.id, 5050 | 5051 | 71126 | 42227);
        let who = if mill { B } else { A };
        let belcher = matches!(c.id, 27600 | 27601);
        let all_lands = matches!(c.id, 22112 | 22114 | 69641 | 69642);
        let mut revealed = vec![];
        let mut rest = 0;
        if mill || belcher || all_lands {
            if found {
                card(&mut g, who, Zone::Library, 1);
                rest = 1;
                if all_lands {
                    revealed.push(card(&mut g, who, Zone::Library, 4));
                } else {
                    revealed.push(land(&mut g, who, Zone::Library, Subtype::Island));
                }
            }
            if c.id == 42227 {
                for _ in 0..3 {
                    revealed.push(land(&mut g, who, Zone::Library, Subtype::Swamp));
                }
            }
            for _ in 0..2 {
                revealed.push(if all_lands {
                    land(&mut g, who, Zone::Library, Subtype::Forest)
                } else {
                    card(&mut g, who, Zone::Library, 1)
                });
            }
        } else {
            revealed.push(land(&mut g, A, Zone::Library, Subtype::Island));
            revealed.push(card(&mut g, A, Zone::Library, 1));
            if found {
                revealed.push(card(&mut g, A, Zone::Library, 3));
            }
        }
        let target = vec![Target::Player(B)];
        match c.id {
            5050 | 5051 | 71126 => {
                ability(&mut g, c, target);
            }
            41799 => {
                ability(&mut g, c, vec![]);
            }
            42227 | 22112 | 22114 => spell(&mut g, c, target, 0),
            27600 | 27601 => {
                let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                fund(&mut g, "CCC");
                let a = activate(&g, id);
                let paid = perform(&mut g, a, false);
                assert!(paid.public.is_empty());
                assert_eq!(g.stack.last().unwrap().targets, [Target::Player(B)]);
            }
            _ => spell(&mut g, c, vec![], 0),
        }
        resolve(&mut g, &mut dm);
        assert!(
            revealed.iter().all(|x| dm.public.contains(x)),
            "every card must be exposed"
        );
        let p = g.player(who).unwrap();
        if mill {
            assert_eq!(p.library.len(), rest);
            assert_eq!(p.graveyard.len(), revealed.len());
        } else if belcher {
            assert_eq!(g.player(B).unwrap().life, 18);
            assert_eq!(p.library.len(), rest + revealed.len());
            if !found {
                assert_eq!(dm.ordered, 2);
            }
        } else {
            match c.id {
                22112 | 22114 => {
                    assert_eq!(g.player(B).unwrap().life, if found { 16 } else { 20 });
                    assert_eq!(p.hand.len(), usize::from(found));
                    assert_eq!(p.library.len(), 2 + rest);
                    if !found {
                        assert_eq!(dm.ordered, 2);
                    }
                }
                69641 | 69642 => {
                    assert_eq!(p.hand.len(), revealed.len());
                    assert_eq!(p.library.len(), rest);
                }
                5760 => {
                    assert!(p.library.is_empty());
                    assert_eq!(p.hand.len(), revealed.len() - 1);
                    assert_eq!(p.graveyard.len(), 2);
                }
                23002 => {
                    assert_eq!(p.library.len(), 1);
                    assert_eq!(p.hand.len(), revealed.len() - 1);
                }
                41799 => {
                    assert_eq!(p.library.len(), revealed.len() - 1);
                    assert_eq!(p.hand.len(), 1);
                }
                _ => panic!(),
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "value" => value(c),
        "pay" => pay(c),
        "parley" => parley(c),
        "hand" => hand(c),
        "draw" => draw(c),
        "scent" => scent(c),
        "hit" => hit(c),
        "reflex" => reflex(c),
        "library" => library(c),
        _ => panic!(),
    }
}
