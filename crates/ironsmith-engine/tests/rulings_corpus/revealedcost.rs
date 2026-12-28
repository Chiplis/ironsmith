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
    repeat: bool,
    subtype: Option<&'static str>,
    decisions: Vec<(usize, i32)>,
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
        if self.repeat {
            self.decisions
                .push((g.player(A).unwrap().hand.len(), g.player(A).unwrap().life));
            return self.decisions.len() == 1;
        }
        !self.decline && c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if self.decline && c.min == 0 {
            return vec![];
        }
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
        for key in [self.subtype.unwrap_or("Elf"), "behold"] {
            if let Some(o) = c.options.iter().find(|o| {
                o.legal
                    && (o.description == key
                        || key == "behold" && o.description.to_lowercase().contains(key))
            }) {
                return vec![o.index];
            }
        }
        SelectFirstDecisionMaker.decide_options(g, c)
    }
}
fn perform(g: &mut GameState, a: LegalAction, optional: bool) -> Pay {
    perform_as(g, a, optional, None)
}
fn perform_as(
    g: &mut GameState,
    a: LegalAction,
    optional: bool,
    subtype: Option<&'static str>,
) -> Pay {
    let mut dm = Pay {
        subtype,
        ..Default::default()
    };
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
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes,
        try_drain_pending_trigger_events,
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
fn ability(g: &GameState, s: ObjectId, trig: bool, index: usize) -> StackEntry {
    let (i, p) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Triggered(t) if trig => Some((i, t.effects)),
            AbilityKind::Activated(a) if !trig => Some((i, a.effects)),
            _ => None,
        })
        .nth(index)
        .unwrap();
    let o = g.object(s).unwrap();
    StackEntry::ability(s, A, p)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
}
use ironsmith::{
    CardType::{Artifact, Creature, Instant, Land},
    ChooseSpec, Effect,
};
fn shared(name: &str, route: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn printed(g: &mut GameState, c: &Case, trigger: bool, n: usize, t: Vec<Target>) -> ObjectId {
    let s = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let e = ability(g, s, trigger, n).with_targets(t);
    g.push_to_stack(e);
    s
}
fn counter(g: &mut GameState) {
    let x = g.stack.last().unwrap().object_id;
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        src,
        B,
        vec![Effect::counter(ChooseSpec::SpecificObject(x))],
    ));
    resolve(g, &mut Pay::default());
    assert!(g.stack.is_empty());
}
// Champion exiles its payment and Sarkhan beholds on entry. Exercise
// the general hand-reveal duration rule with those specific cards as
// payments for a different spell whose cost leaves them in hand.
fn duration(c: &Case) {
    let mut g = game();
    let pair = [0, 1].map(|_| g.create_object_from_definition(&c.def, A, Zone::Hand));
    let spell = g.create_object_from_definition(
        &shared("Celestial Reunion", "celestial-reunion"),
        A,
        Zone::Hand,
    );
    fund(&mut g, "CG");
    let a = cast(&g, spell).unwrap();
    let kind = match c.id {
        10687 => "Kithkin",
        10692 => "Elemental",
        10699 => "Goblin",
        10717 => "Elf",
        10721 => "Merfolk",
        56158 => "Human",
        _ => unreachable!(),
    };
    perform_as(&mut g, a, true, Some(kind));
    for id in pair {
        assert!(exposed(&g, id));
    }
    counter(&mut g);
    for id in pair {
        assert!(g.player(A).unwrap().hand.contains(&id));
        assert!(!exposed(&g, id));
    }
}
fn champion(c: &Case) {
    let (sub, cost) = match c.id {
        10685 | 10687 => (Subtype::Kithkin, "CCCW"),
        10690 | 10692 => (Subtype::Elemental, "CCCR"),
        10697 | 10699 => (Subtype::Goblin, "CCCB"),
        10715 | 10717 => (Subtype::Elf, "CCCG"),
        _ => (Subtype::Merfolk, "CCCU"),
    };
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    fund(&mut g, cost);
    assert!(cast(&g, id).is_none());
    let x = g.create_object_from_definition(&body(vec![sub]), A, Zone::Hand);
    let key = g.object(x).unwrap().stable_id;
    announce(&mut g, id, false);
    let ex = g.find_object_by_stable_id(key).unwrap();
    assert!(g.exile.contains(&ex));
    assert!(!g.is_face_down(ex));
    counter(&mut g);
    assert!(g.exile.contains(&ex));
    assert!(!g.is_face_down(ex));
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    assert!(q.entries.is_empty());
}
fn behold(c: &Case) {
    let mut g = game();
    let mut dm = Pay::default();
    match c.id {
        10450 | 10451 => {
            let d = body(vec![Subtype::Elf]);
            let pair = [0, 1].map(|_| g.create_object_from_definition(&d, A, Zone::Hand));
            let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, "CG");
            if c.id == 10450 {
                g.reveal_hand_this_turn(A);
                assert!(g.hand_revealed_by_effect(A));
            }
            let t = g.create_object_from_definition(&d, A, Zone::Library);
            let key = g.object(t).unwrap().stable_id;
            announce(&mut g, id, true);
            for x in pair {
                assert!(exposed(&g, x) || g.physical_card_viewable_by(x, B));
            }
            resolve(&mut g, &mut dm);
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(key).unwrap())
            );
            for x in pair {
                assert_eq!(
                    exposed(&g, x) || g.physical_card_viewable_by(x, B),
                    c.id == 10450
                );
            }
        }
        36799 | 36801 | 36802 | 36809 => {
            for count in 0..=3 {
                let mut g = game();
                let id = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
                fund(&mut g, "CR");
                creature(&mut g, "Target", 3, 4);
                let mut false_card = body(vec![]);
                false_card.card.name = "Elemental Creator".into();
                g.create_object_from_definition(&false_card, A, Zone::Hand);
                let mut hand = vec![];
                for j in 0..3 {
                    assert!(cast(&g, id).is_none(), "need three distinct Elementals");
                    let in_hand = j < count;
                    let e = g.create_object_from_definition(
                        &body(vec![Subtype::Elemental]),
                        A,
                        if in_hand {
                            Zone::Hand
                        } else {
                            Zone::Battlefield
                        },
                    );
                    if in_hand {
                        hand.push(e);
                    }
                }
                if c.id == 36799 {
                    g.reveal_hand_this_turn(A);
                    assert!(g.hand_revealed_by_effect(A));
                }
                announce(&mut g, id, false);
                for &e in &hand {
                    assert!(exposed(&g, e));
                }
                resolve(&mut g, &mut dm);
                for e in hand {
                    assert!(!exposed(&g, e));
                }
                assert_eq!(g.battlefield.len(), 5 - count);
            }
        }
        56157 | 20156 => {
            let subtype = if c.id == 56157 {
                Subtype::Dragon
            } else {
                Subtype::Elf
            };
            let x = g.create_object_from_definition(&body(vec![subtype]), A, Zone::Hand);
            g.reveal_hand_this_turn(A);
            assert!(g.hand_revealed_by_effect(A));
            if c.id == 20156 {
                g.create_object_from_definition(&shared("Forest", "forest"), A, Zone::Library);
                let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                let a = activate(&g, id);
                perform(&mut g, a, false);
            } else {
                printed(&mut g, c, true, 0, vec![]);
            }
            resolve(&mut g, &mut dm);
            assert!(g.player(A).unwrap().hand.contains(&x));
            if c.id == 56157 {
                assert_eq!(g.battlefield.len(), 2);
            } else {
                assert_eq!(g.battlefield.len(), 1);
                assert!(!g.is_tapped(g.battlefield[0]));
            }
        }
        65206 => {
            let x = g.create_object_from_definition(&c.def, A, Zone::Hand);
            let key = g.object(x).unwrap().stable_id;
            fund(&mut g, "CCCC");
            let a = activate(&g, x);
            perform(&mut g, a, false);
            assert!(exposed(&g, x));
            let mut h = g.clone();
            h.move_object_by_effect(x, Zone::Exile).unwrap();
            resolve(&mut h, &mut dm);
            assert!(h.battlefield.is_empty());
            assert!(h.exile.contains(&h.find_object_by_stable_id(key).unwrap()));
            resolve(&mut g, &mut dm);
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(key).unwrap())
            );
            assert!(!exposed(&g, x));
        }
        _ => {
            let x = g.create_object_from_definition(&c.def, A, Zone::Hand);
            let target = card(&mut g, A, Zone::Battlefield, 2);
            match c.id {
                17363 => {
                    fund(&mut g, "CU");
                    let t = card(&mut g, B, Zone::Stack, 2);
                    g.push_to_stack(StackEntry::new(t, B));
                    g.player_mut(B)
                        .unwrap()
                        .mana_pool
                        .add(ManaSymbol::Colorless, 2);
                }
                47316 => {
                    fund(&mut g, "CW");
                    g.turn.phase = Phase::Combat;
                    g.turn.step = Some(Step::DeclareAttackers);
                    let mut combat = ironsmith::CombatState::default();
                    combat.attackers.push(ironsmith::AttackerInfo {
                        creature: target,
                        target: ironsmith::AttackTarget::Player(B),
                    });
                    g.combat = Some(combat);
                }
                _ => {
                    fund(&mut g, "CR");
                    g.turn.phase = Phase::Combat;
                    g.turn.step = Some(Step::BeginCombat);
                    assert!(cast(&g, x).is_none());
                }
            }
            let d = g.create_object_from_definition(&body(vec![Subtype::Dragon]), A, Zone::Hand);
            announce(&mut g, x, true);
            assert!(exposed(&g, d));
            g.move_object_by_effect(d, Zone::Graveyard).unwrap();
            resolve(&mut g, &mut dm);
            match c.id {
                17363 => assert!(g.stack.is_empty()),
                47316 => {
                    assert_eq!(g.damage_on(target), 5);
                    assert_eq!(g.player(A).unwrap().life, 22);
                }
                _ => assert_eq!(g.damage_on(target), 4),
            }
        }
    }
}
fn dragon(c: &Case) {
    for present in [true, false] {
        for reveal in [false, true] {
            let mut g = game();
            let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
            let k = g.object(id).unwrap().stable_id;
            fund(&mut g, "CW");
            let dm = announce(&mut g, id, false);
            assert!(dm.public.is_empty());
            let d = body(vec![Subtype::Dragon]);
            let hand = g.create_object_from_definition(&d, A, Zone::Hand);
            if present {
                g.create_object_from_definition(&d, A, Zone::Battlefield);
            }
            let mut dm = Pay {
                decline: !reveal,
                ..Default::default()
            };
            resolve(&mut g, &mut dm);
            let body = g.find_object_by_stable_id(k).unwrap();
            assert!(g.battlefield.contains(&body));
            assert!(g.stack.is_empty());
            assert_eq!(
                g.counter_count(body, CounterType::PlusOnePlusOne),
                u32::from(present || reveal)
            );
            if !present {
                assert_eq!(dm.public.contains(&hand), reveal);
            }
        }
    }
}
fn hidden(c: &Case) {
    let mut g = game();
    for _ in 0..3 {
        card(
            &mut g,
            A,
            if c.id == 34287 {
                Zone::Library
            } else {
                Zone::Hand
            },
            2,
        );
    }
    if c.id != 34287 {
        for p in [A, B] {
            for _ in 0..7 {
                card(&mut g, p, Zone::Library, 2);
            }
        }
    }
    match c.id {
        32288 => spell(&mut g, c, vec![], 0),
        32877 => {
            printed(&mut g, c, true, 0, vec![Target::Player(A)]);
        }
        34287 => {
            printed(&mut g, c, true, 0, vec![]);
        }
        _ => {
            printed(&mut g, c, false, 0, vec![]);
        }
    }
    let mut dm = Pay::default();
    resolve(&mut g, &mut dm);
    assert_eq!(g.exile.len(), 3);
    assert!(dm.public.is_empty());
    for &x in &g.exile {
        assert!(g.is_face_down(x));
        for p in [A, B] {
            assert!(!g.can_player_look_at_face_down_exiled_card(x, p));
        }
    }
}
fn seer(c: &Case) {
    for pay in [true, false] {
        let mut g = game();
        let x = creature(&mut g, "Recipient", 3, 3);
        let t = match c.id {
            8645 => {
                let s = card(&mut g, B, Zone::Stack, 1);
                g.push_to_stack(StackEntry::new(s, B));
                vec![Target::Object(s)]
            }
            35014 => vec![],
            _ => vec![Target::Object(x)],
        };
        printed(&mut g, c, false, 0, t);
        let mut dm = Pay {
            decline: !pay,
            ..Default::default()
        };
        resolve(&mut g, &mut dm);
        assert!(dm.public.is_empty());
        assert_eq!(g.player(A).unwrap().life, 20);
        assert_eq!(g.current_power(x), Some(3));
        assert_eq!(g.current_toughness(x), Some(3));
        assert_eq!(g.damage_on(x), 0);
        if c.id == 8645 {
            assert_eq!(g.stack.len(), usize::from(pay));
        }
    }
}
fn hand(c: &Case) {
    let mut g = game();
    let mut dm = Pay::default();
    let x = card(&mut g, B, Zone::Hand, 3);
    let t = vec![Target::Player(B)];
    match c.id {
        17294 => {
            let s = printed(&mut g, c, true, 0, t);
            let n = g
                .object(s)
                .unwrap()
                .mana_cost_owned()
                .unwrap()
                .pips()
                .iter()
                .filter(|p| p.contains(&ManaSymbol::Black))
                .count();
            for _ in 0..5 {
                card(&mut g, B, Zone::Hand, 2);
            }
            g.create_object_from_definition(
                &probe("Extra", Creature, vec![ManaSymbol::Black]),
                A,
                Zone::Battlefield,
            );
            resolve(&mut g, &mut dm);
            dm.public.sort();
            dm.public.dedup();
            assert_eq!(dm.public.len(), n + 1);
            assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
        }
        18532 => {
            let y = card(&mut g, B, Zone::Graveyard, 3);
            land(&mut g, B, Zone::Hand, Subtype::Forest);
            land(&mut g, B, Zone::Graveyard, Subtype::Island);
            let keys = [x, y].map(|id| g.object(id).unwrap().stable_id);
            spell(&mut g, c, t, 0);
            resolve(&mut g, &mut dm);
            for k in keys {
                assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
            }
        }
        31755 | 52650 => {
            spell(&mut g, c, t, 0);
            let late = creature(&mut g, "Late recipient", 1, 1);
            dm.decline = c.id == 52650;
            dm.choose = Some(late);
            resolve(&mut g, &mut dm);
            assert!(dm.public.contains(&x));
            assert_eq!(g.player(B).unwrap().hand.contains(&x), dm.decline);
            assert_eq!(
                g.counter_count(late, CounterType::PlusOnePlusOne),
                if dm.decline { 2 } else { 1 }
            );
        }
        42222 => {
            let spell = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, "CCB");
            creature(&mut g, "Colorless", 2, 2);
            let y = g.create_object_from_definition(
                &probe("Blue", Instant, vec![ManaSymbol::Blue]),
                B,
                Zone::Hand,
            );
            announce(&mut g, spell, false);
            resolve(&mut g, &mut dm);
            for id in [x, y] {
                assert!(dm.public.contains(&id));
                assert!(g.player(B).unwrap().hand.contains(&id));
            }
        }
        63422 => {
            spell(&mut g, c, vec![], 0);
            let y = card(&mut g, A, Zone::Hand, 1);
            let key = g.object(y).unwrap().stable_id;
            resolve(&mut g, &mut dm);
            assert!(dm.public.contains(&x));
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(key).unwrap())
            );
            assert!(g.player(B).unwrap().hand.contains(&x));
            assert!(!exposed(&g, x));
        }
        72009 => {
            let s = printed(&mut g, c, true, 0, vec![]);
            g.move_object_by_effect(s, Zone::Graveyard).unwrap();
            resolve(&mut g, &mut dm);
            assert!(dm.public.contains(&x));
            assert!(g.player(B).unwrap().hand.contains(&x));
            assert!(g.exile.is_empty());
        }
        _ => unreachable!(),
    }
}
fn library(c: &Case) {
    let counts: &[usize] = match c.id {
        1706 => &[6],
        2141 => &[1, 2, 6],
        18021 => &[1, 3, 9],
        33232 => &[5],
        39450 => &[4],
        54215 | 59410 => &[0, 1],
        _ => &[1, 2],
    };
    for &n in counts {
        let mut g = game();
        let mut dm = Pay::default();
        for i in 0..(if matches!(c.id, 54215 | 59410) { 1 } else { n }) {
            if c.id == 1706 || c.id == 33232 && i == 0 || c.id == 54215 && n == 1 {
                land(&mut g, A, Zone::Library, Subtype::Forest);
            } else {
                card(&mut g, A, Zone::Library, 1);
            }
        }
        match c.id {
            18021 => {
                printed(&mut g, c, false, 2, vec![]);
            }
            33232 => {
                printed(&mut g, c, false, 0, vec![]);
            }
            39450 => {
                use ironsmith::events::{DamageEvent, DamageTarget, EventCause};
                let s = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                let e = ability(&g, s, true, 0).with_triggering_event(
                    TriggerEvent::new_with_provenance(
                        DamageEvent::with_cause(
                            s,
                            DamageTarget::Player(B),
                            4,
                            true,
                            EventCause::combat_damage(s),
                        ),
                        Default::default(),
                    ),
                );
                g.push_to_stack(e);
                g.move_object_by_effect(s, Zone::Graveyard).unwrap();
            }
            54215 | 59410 => {
                printed(&mut g, c, true, 0, vec![]);
                if c.id == 59410 && n == 1 {
                    land(&mut g, A, Zone::Graveyard, Subtype::Cave);
                }
                dm.decline = c.id == 54215 && n == 1;
            }
            _ => spell(&mut g, c, vec![], 0),
        }
        resolve(&mut g, &mut dm);
        let p = g.player(A).unwrap();
        match c.id {
            1706 => {
                assert_eq!(p.hand.len(), 6);
                assert!(g.exile.is_empty());
            }
            2141 | 43322 | 63187 => {
                let keep = n.min(if c.id == 2141 { 2 } else { 1 });
                assert_eq!(p.hand.len(), keep);
                assert_eq!(p.graveyard.len(), n - keep + 1);
                assert!(p.library.is_empty());
            }
            18021 => {
                assert_eq!(p.hand.len(), n.min(3));
                assert_eq!(p.library.len(), n.saturating_sub(3));
            }
            33232 => {
                assert_eq!(p.hand.len(), 1);
                assert!(g.current_has_card_type(p.hand[0], Land));
            }
            39450 => {
                assert_eq!(p.hand.len(), 1);
                assert_eq!(p.library.len(), 3);
            }
            40453 => {
                assert_eq!(g.exile.len(), 1);
                assert_eq!(p.hand.len(), n - 1);
                assert!(p.library.is_empty());
            }
            54215 => {
                assert_eq!(p.hand.len(), 1, "land = {}", n == 1);
                assert!(dm.public.is_empty());
            }
            59410 => {
                assert_eq!(p.hand.len(), n);
                assert_eq!(p.library.len(), 1 - n);
            }
            _ => unreachable!(),
        }
    }
}
fn ad(c: &Case) {
    let mut g = game();
    g.player_mut(A).unwrap().life = 2;
    for _ in 0..3 {
        card(&mut g, A, Zone::Library, 3);
    }
    spell(&mut g, c, vec![], 0);
    let mut dm = Pay {
        repeat: true,
        ..Default::default()
    };
    resolve(&mut g, &mut dm);
    assert_eq!(dm.decisions, vec![(1, -1), (2, -4)]);
    assert_eq!(g.player(A).unwrap().life, -4);
    assert_eq!(g.player(A).unwrap().hand.len(), 2);
}
fn evoke(c: &Case) {
    for legal in [true, false] {
        let mut g = game();
        g.turn.phase = Phase::Beginning;
        g.turn.step = Some(Step::Upkeep);
        let s = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let d = if c.id == 75138 {
            shared("Shatter", "shatter")
        } else {
            shared("Fling", "fling")
        };
        let x = g.create_object_from_definition(&d, A, Zone::Hand);
        let donor = if legal {
            Some(g.create_object_from_definition(
                &probe(
                    "Suitable",
                    if c.id == 75138 { Artifact } else { Creature },
                    vec![ManaSymbol::Generic(2)],
                ),
                A,
                Zone::Battlefield,
            ))
        } else {
            None
        };
        let e = ability(&g, s, true, 0).with_triggering_event(TriggerEvent::new_with_provenance(
            ironsmith::events::BeginningOfUpkeepEvent::new(A),
            Default::default(),
        ));
        g.push_to_stack(e);
        resolve(&mut g, &mut Pay::default());
        assert_eq!(g.player(A).unwrap().hand.contains(&x), !legal);
        assert_eq!(g.stack.len(), usize::from(legal));
        if legal && c.id == 75140 {
            assert!(!g.battlefield.contains(&donor.unwrap()));
        }
    }
}
fn god(c: &Case) {
    for big in [false, true] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        g.remove_summoning_sickness(src);
        let d = CardDefinitionBuilder::new(CardId::new(), "Big")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(5, 5))
            .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Green]))
            .build();
        let x = g.create_object_from_definition(&d, A, if big { Zone::Hand } else { Zone::Stack });
        if !big {
            g.push_to_stack(StackEntry::new(x, A));
        }
        let a = abilities(&g, src).into_iter().next().unwrap();
        let dm = perform(&mut g, a, false);
        assert_eq!(dm.public.contains(&x), big);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), u32::from(big));
        if big {
            announce(&mut g, x, false);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "champion" => champion(c),
        "shared:duration" => duration(c),
        "behold" => behold(c),
        "dragon" => dragon(c),
        "hidden" => hidden(c),
        "seer" => seer(c),
        "hand" => hand(c),
        "library" => library(c),
        "ad" => ad(c),
        "evoke" => evoke(c),
        "god" => god(c),
        _ => unreachable!(),
    }
}
