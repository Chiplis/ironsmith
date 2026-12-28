//! Cast the spell through the priority loop so target selection, splice, and
//! per-target costs are checked before resolution.
use super::*;
use ironsmith::{
    CastingMethod, ChooseSpec, DecisionMaker, Effect, EffectContext, LegalAction, ManaCost,
    ManaSymbol, ObjectFilter, PlayerFilter, PriorityLoopState, PriorityResponse, StackEntry,
    Subtype, Supertype, Target, TriggerQueue, compute_legal_actions,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{
        BooleanContext, DecisionContext, NumberContext, SelectObjectsContext, TargetsContext,
    },
    execute_effect,
    game_loop::{
        CastStage, apply_decision_context_with_dm, apply_priority_response_with_dm,
        put_triggers_on_stack_with_dm, resolve_stack_entry, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
};
use std::sync::OnceLock;

fn donor(name: &str) -> &'static [CardDefinition] {
    static CARDS: OnceLock<std::collections::HashMap<&'static str, Vec<CardDefinition>>> =
        OnceLock::new();
    &CARDS.get_or_init(|| {
        [
            ("give-take", vec!["Give", "Take"]),
            ("wear-tear", vec!["Wear", "Tear"]),
            ("beck-call", vec!["Beck", "Call"]),
            ("brave-the-wilds", vec!["Brave the Wilds"]),
            ("troublemaker-ouphe", vec!["Troublemaker Ouphe"]),
            ("kodama-s-might", vec!["Kodama's Might"]),
        ]
        .into_iter()
        .map(|(route, names)| {
            (
                route,
                super::subject(&serde_json::json!({"route":route,"faces":names})),
            )
        })
        .collect()
    })[name]
}
fn pay(g: &mut GameState, d: &CardDefinition) {
    for pip in d.card.mana_cost.as_ref().unwrap().pips() {
        let pool = &mut g.player_mut(A).unwrap().mana_pool;
        match pip[0] {
            ManaSymbol::Generic(n) => pool.add(ManaSymbol::Colorless, n as u32),
            ManaSymbol::X => {}
            s => pool.add(s, 1),
        }
    }
}
fn extra(g: &mut GameState, cost: &str) {
    for p in cost.split('}').filter(|s| !s.is_empty()) {
        let (s, n) = match &p[1..] {
            "G" => (ManaSymbol::Green, 1),
            "B" => (ManaSymbol::Black, 1),
            "W" => (ManaSymbol::White, 1),
            "U" => (ManaSymbol::Blue, 1),
            "R" => (ManaSymbol::Red, 1),
            "X" => continue,
            n => (ManaSymbol::Colorless, n.parse().unwrap()),
        };
        g.player_mut(A).unwrap().mana_pool.add(s, n);
    }
}
#[derive(Default)]
struct Decisions {
    reveal: Option<ObjectId>,
    shown: bool,
    targets: Vec<Target>,
    bargain: bool,
}
impl DecisionMaker for Decisions {
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if c.description.starts_with("Reveal cards to splice") {
            let id = self.reveal.unwrap();
            assert!(c.candidates.iter().any(|o| o.id == id && o.legal));
            self.shown = true;
            vec![id]
        } else {
            First.decide_objects(g, c)
        }
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        c.min
    }
    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
        self.targets.clone()
    }
}

fn cast(g: &mut GameState, id: ObjectId, fused: bool, dm: &mut Decisions) -> Result<(), String> {
    let action=compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..} if *spell_id==id&&matches!(casting_method.origin_method(),CastingMethod::Fuse)==fused)).ok_or("spell unavailable")?;
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut queue = TriggerQueue::new();
    let mut progress = apply_priority_response_with_dm(
        g,
        &mut queue,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        dm,
    )
    .map_err(|e| format!("{e:?}"))?;
    for _ in 0..28 {
        if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
            return Ok(());
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            return Err("missing decision".into());
        };
        let response = if let Some(m) = &state.pending_method_selection {
            Some(PriorityResponse::CastingMethodChoice(
                m.available_methods
                    .iter()
                    .position(|x| matches!(x.method.origin_method(), CastingMethod::Fuse) == fused)
                    .unwrap(),
            ))
        } else if state
            .pending_cast
            .as_ref()
            .is_some_and(|p| p.stage == CastStage::ChoosingOptionalCosts)
        {
            Some(PriorityResponse::OptionalCosts(if dm.bargain {
                vec![(0, 1)]
            } else {
                vec![]
            }))
        } else if matches!(&ctx, DecisionContext::Number(n) if n.is_x_value) {
            Some(PriorityResponse::XValue(0))
        } else if matches!(&ctx, DecisionContext::Targets(_)) {
            assert!(
                dm.reveal.is_none() || dm.shown,
                "targets announced before splice"
            );
            Some(PriorityResponse::Targets(dm.targets.clone()))
        } else {
            None
        };
        progress = if let Some(response) = response {
            apply_priority_response_with_dm(g, &mut queue, &mut state, &response, dm)
        } else {
            apply_decision_context_with_dm(g, &mut queue, &mut state, &ctx, dm)
        }
        .map_err(|e| match &ctx {
            DecisionContext::Targets(t) => format!(
                "{e:?} for {:?}, requirements {:?}",
                dm.targets,
                t.requirements
                    .iter()
                    .map(|r| (r.min_targets, r.max_targets, &r.legal_targets))
                    .collect::<Vec<_>>()
            ),
            _ => format!("{e:?}"),
        })?;
    }
    panic!("unbounded spell proposal")
}

fn body(g: &mut GameState, p: PlayerId, z: Zone) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Support")
        .card_types(vec![
            CardType::Creature,
            CardType::Artifact,
            CardType::Enchantment,
        ])
        .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Black]]))
        .power_toughness(PowerToughness::fixed(3, 4))
        .build();
    g.create_object_from_definition(&d, p, z)
}
fn strive(c: &Case, k: &str, cost: &str) {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    let x = body(&mut g, A, Zone::Battlefield);
    let y = body(&mut g, A, Zone::Battlefield);
    let pair = if c.name == "Call the Coppercoats" {
        [Target::Player(B), Target::Player(PlayerId(2))]
    } else {
        [Target::Object(x), Target::Object(y)]
    };
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    if k == "free" {
        let offer = Effect::may_cast_matching_spell_without_paying_mana_cost(
            PlayerFilter::You,
            ObjectFilter::nonland(),
            Zone::Hand,
        );
        for n in [1, 2] {
            let mut test = g.clone();
            if n == 2 {
                extra(&mut test, cost);
            }
            let mut dm = Decisions {
                targets: pair[..n].to_vec(),
                ..Default::default()
            };
            execute_effect(&mut test, &offer, &mut EffectContext::new(x, A, &mut dm)).unwrap();
            assert_eq!(test.stack.len(), 1);
            assert_eq!(test.stack[0].targets, dm.targets);
            assert_eq!(
                test.player(A).unwrap().mana_pool.total(),
                0,
                "extra targets must be paid"
            );
        }
    } else {
        pay(&mut g, &c.def);
        for n in 0..=2 {
            let mut test = g.clone();
            if n == 2 {
                extra(&mut test, cost);
            }
            let mut dm = Decisions {
                targets: pair[..n].to_vec(),
                ..Default::default()
            };
            cast(&mut test, id, false, &mut dm).unwrap();
            assert_eq!(test.stack[0].targets, dm.targets);
            let obj = test.stack[0].object_id;
            assert_eq!(
                ironsmith::UnifiedObjectSnapshot::from_object_id(&test, obj)
                    .unwrap()
                    .mana_value(),
                c.def.card.mana_cost.as_ref().unwrap().mana_value()
            );
            assert_eq!(test.player(A).unwrap().mana_pool.total(), 0);
        }
        extra(&mut g, cost);
        let mut dm = Decisions {
            targets: vec![pair[0], pair[0]],
            ..Default::default()
        };
        let result = cast(&mut g, id, false, &mut dm);
        assert!(
            result.is_err() || g.stack.is_empty(),
            "repeated strive target was accepted"
        );
    }
}

fn splice(c: &Case, k: &str, price: &str, n: u32) {
    let mut g = game();
    let host = &donor("kodama-s-might")[0];
    let x = creature(&mut g, "First target", 2, 3);
    let y = body(&mut g, A, Zone::Battlefield);
    let opp = body(&mut g, B, Zone::Battlefield);
    let grave = CardDefinitionBuilder::new(CardId::new(), "Fallen legend")
        .card_types(vec![CardType::Creature])
        .supertypes(vec![Supertype::Legendary])
        .power_toughness(PowerToughness::fixed(1, 2))
        .build();
    let fallen = g.create_object_from_definition(&grave, A, Zone::Graveyard);
    let main = g.create_object_from_definition(host, A, Zone::Hand);
    let splicer = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let mut targets = vec![Target::Object(x)];
    if n == 2 {
        for _ in 0..2 {
            let land = CardDefinitionBuilder::new(CardId::new(), "Land")
                .card_types(vec![CardType::Land])
                .build();
            targets.push(Target::Object(g.create_object_from_definition(
                &land,
                A,
                Zone::Battlefield,
            )));
        }
    } else if n == 1 {
        targets.push(match c.name.as_str() {
            "Dampen Thought" => Target::Player(B),
            "Goryo's Vengeance" | "Soulless Revival" => Target::Object(fallen),
            _ => Target::Object(y),
        })
    }
    pay(&mut g, host);
    extra(&mut g, price);
    let mut dm = Decisions {
        reveal: Some(splicer),
        targets,
        ..Default::default()
    };
    cast(&mut g, main, false, &mut dm).unwrap();
    assert!(dm.shown);
    assert_eq!(g.stack.len(), 1);
    let entry = &g.stack[0];
    assert_eq!(entry.targets, dm.targets);
    assert_eq!(
        entry.spliced_cards,
        vec![g.object(splicer).unwrap().stable_id]
    );
    assert!(g.player(A).unwrap().hand.contains(&splicer));
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    let spell = entry.object_id;
    if k == "counter" || k == "ritual" {
        g.push_to_stack(StackEntry::ability(
            opp,
            B,
            vec![Effect::counter(ChooseSpec::SpecificObject(spell))],
        ));
        resolve_stack_entry(&mut g).unwrap();
        assert!(g.stack.is_empty() && g.player(A).unwrap().hand.contains(&splicer));
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    } else if k == "illegal" {
        for target in dm.targets {
            match target {
                Target::Object(victim) => {
                    g.move_object_by_effect(victim, Zone::Exile).unwrap();
                }
                Target::Player(B) => {
                    let d = super::subject(
                        &serde_json::json!({"route":"leyline-of-sanctity","faces":["Leyline of Sanctity"]}),
                    );
                    g.create_object_from_definition(&d[0], B, Zone::Battlefield);
                    for _ in 0..4 {
                        body(&mut g, B, Zone::Library);
                    }
                }
                _ => unreachable!(),
            }
        }
        body(&mut g, A, Zone::Library);
        let old = g.battlefield.clone();
        resolve_stack_entry(&mut g).unwrap();
        assert_eq!(g.battlefield, old);
        assert!(g.stack.is_empty());
        if c.name == "Dampen Thought" {
            assert_eq!(g.player(B).unwrap().library.len(), 4);
        }
        assert_eq!(g.player(A).unwrap().life, 20);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        assert!(!g.is_tapped(opp));
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
        assert!(g.player(A).unwrap().hand.contains(&splicer));
    }
}
// Madness casts inside a resolving trigger, so the XValue answer is supplied
// through the nested cast's NumberContext. Only the fixed colored pips are funded.
struct Madness {
    announced: bool,
}
impl DecisionMaker for Madness {
    fn decide_number(&mut self, g: &GameState, c: &NumberContext) -> u32 {
        if c.is_x_value {
            assert!(!self.announced, "X requested again after announcing zero");
            self.announced = true;
            assert_eq!(c.min, 0);
            0
        } else {
            First.decide_number(g, c)
        }
    }
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        First.decide_boolean(g, c)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        First.decide_objects(g, c)
    }
    fn decide_options(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        First.decide_options(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        First.decide_targets(g, c)
    }
}
fn madness(c: &Case, k: &str, cost: &str) {
    let mut g = game();
    g.turn.active_player = B;
    let src = creature(&mut g, "Outlet", 2, 5);
    body(&mut g, A, Zone::Graveyard);
    let victim = body(&mut g, B, Zone::Battlefield);
    if c.name == "Murderous Compulsion" {
        g.tap(victim);
    }
    for _ in 0..3 {
        body(&mut g, A, Zone::Library);
    }
    if matches!(c.name.as_str(), "Broken Concentration" | "Circular Logic") {
        let d = CardDefinitionBuilder::new(CardId::new(), "Pending")
            .card_types(vec![CardType::Sorcery])
            .with_spell_effect(vec![Effect::gain_life(1)])
            .build();
        let s = g.create_object_from_definition(&d, B, Zone::Stack);
        g.push_to_stack(StackEntry::new(s, B));
    }
    let hand = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let key = g.object(hand).unwrap().stable_id;
    extra(&mut g, cost);
    g.push_to_stack(StackEntry::ability(src, A, vec![Effect::discard(1)]));
    resolve_stack_entry_with(&mut g, &mut First)
        .unwrap()
        .expect_complete();
    let ex = g.find_object_by_stable_id(key).unwrap();
    assert!(g.is_madness_exiled(ex) && g.exile.contains(&ex));
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    assert!(g.stack.last().unwrap().is_ability);
    if cost.contains("{X}") {
        resolve_stack_entry_with(&mut g, &mut Madness { announced: false })
            .unwrap()
            .expect_complete();
    } else {
        resolve_stack_entry_with(&mut g, &mut First)
            .unwrap()
            .expect_complete();
    }
    let spell = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(g.stack.last().expect("madness spell").object_id, spell);
    assert_eq!(g.object(spell).unwrap().zone, Zone::Stack);
    if cost.contains("{X}") {
        assert_eq!(g.stack.last().unwrap().x_value, Some(0));
    }
    assert_eq!(g.turn.active_player, B);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    if k == "madness" {
        let mut countered = g.clone();
        countered.push_to_stack(StackEntry::ability(
            src,
            B,
            vec![Effect::counter(ChooseSpec::SpecificObject(spell))],
        ));
        resolve_stack_entry(&mut countered).unwrap();
        assert_eq!(
            countered
                .object(countered.find_object_by_stable_id(key).unwrap())
                .unwrap()
                .zone,
            Zone::Graveyard
        );
        resolve_stack_entry_with(&mut g, &mut First)
            .unwrap()
            .expect_complete();
        let expected = if c
            .def
            .card
            .card_types
            .iter()
            .any(|t| matches!(t, CardType::Instant | CardType::Sorcery))
        {
            Zone::Graveyard
        } else {
            Zone::Battlefield
        };
        assert_eq!(
            g.object(g.find_object_by_stable_id(key).unwrap())
                .unwrap()
                .zone,
            expected
        );
    }
}

fn bargain(c: &Case) {
    let spell = if c.name == "Brave the Wilds" {
        &c.def
    } else {
        &donor("brave-the-wilds")[0]
    };
    let permanent = if matches!(
        c.name.as_str(),
        "Tenacious Tomeseeker" | "Troublemaker Ouphe" | "Agatha's Champion"
    ) {
        &c.def
    } else {
        &donor("troublemaker-ouphe")[0]
    };
    let mut g = game();
    let food = CardDefinitionBuilder::new(CardId::new(), "Payment")
        .card_types(vec![CardType::Artifact])
        .build();
    let offering = g.create_object_from_definition(&food, A, Zone::Battlefield);
    let mut p = g.clone();
    let creature = p.create_object_from_definition(permanent, A, Zone::Hand);
    pay(&mut p, permanent);
    cast(
        &mut p,
        creature,
        false,
        &mut Decisions {
            bargain: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(p.stack[0].targets.is_empty());
    assert!(!p.battlefield.contains(&offering));
    resolve_stack_entry(&mut p).unwrap();
    assert!(
        p.battlefield
            .iter()
            .any(|&id| p.current_name(id).as_deref() == Some(permanent.card.name.as_str()))
    );
    let s = g.create_object_from_definition(spell, A, Zone::Hand);
    pay(&mut g, spell);
    let mut normal = g.clone();
    cast(&mut normal, s, false, &mut Decisions::default()).unwrap();
    assert!(normal.stack[0].targets.is_empty() && normal.battlefield.contains(&offering));
    let mut no_land = g.clone();
    let mut yes = Decisions {
        bargain: true,
        ..Default::default()
    };
    let r = cast(&mut no_land, s, false, &mut yes);
    assert!(
        r.is_err() || no_land.battlefield.contains(&offering),
        "bargain with no legal land"
    );
    let land = CardDefinitionBuilder::new(CardId::new(), "Forest")
        .card_types(vec![CardType::Land])
        .supertypes(vec![Supertype::Basic])
        .subtypes(vec![Subtype::Forest])
        .build();
    let target = g.create_object_from_definition(&land, A, Zone::Battlefield);
    let library = g.create_object_from_definition(&land, A, Zone::Library);
    yes.targets = vec![Target::Object(target)];
    cast(&mut g, s, false, &mut yes).unwrap();
    assert_eq!(g.stack[0].targets, yes.targets);
    assert!(!g.battlefield.contains(&offering));
    g.move_object_by_effect(target, Zone::Exile).unwrap();
    resolve_stack_entry_with(&mut g, &mut First)
        .unwrap()
        .expect_complete();
    assert!(g.player(A).unwrap().library.contains(&library));
    assert!(g.player(A).unwrap().hand.is_empty());
}

fn colors(faces: &[CardDefinition]) {
    let mut g = game();
    for d in faces {
        g.register_linked_face_definition(d);
    }
    let (a, b) = (&faces[0], &faces[1]);
    let expected = a.card.colors().union(b.card.colors());
    assert!(expected.count() > 1);
    for z in [Zone::Hand, Zone::Graveyard, Zone::Library] {
        let id = g.create_object_from_definition(a, A, z);
        assert_eq!(g.current_colors(id), Some(expected));
    }
    for d in faces {
        let id = g.create_object_from_definition(d, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(id, A));
        assert_eq!(g.current_colors(id), Some(d.card.colors()));
    }
    let id = g.create_object_from_definition(a, A, Zone::Stack);
    g.object_mut(id).unwrap().apply_fused_split_spell_overlay(b);
    g.push_to_stack(StackEntry::new(id, A).with_casting_method(CastingMethod::Fuse));
    assert_eq!(g.current_colors(id), Some(expected));
}
fn fused(c: &Case, k: &str) {
    if matches!(k, "mono" | "multi") {
        colors(&c.faces);
        let witness = donor(if k == "multi" {
            "beck-call"
        } else {
            "give-take"
        });
        assert!(
            witness
                .iter()
                .all(|d| (d.card.colors().count() > 1) == (k == "multi"))
        );
        colors(witness);
        return;
    }
    let faces = if c.scenario.starts_with("shared:") {
        donor(if k == "partial" {
            "wear-tear"
        } else {
            "give-take"
        })
    } else {
        &c.faces
    };
    let mut g = game();
    for d in faces {
        g.register_linked_face_definition(d);
        pay(&mut g, d);
    }
    let id = g.create_object_from_definition(&faces[0], A, Zone::Hand);
    let mut dm = Decisions::default();
    let mut subject = None;
    match k {
        "partial" => {
            for ty in [CardType::Artifact, CardType::Enchantment] {
                let d = CardDefinitionBuilder::new(CardId::new(), "Victim")
                    .card_types(vec![ty])
                    .build();
                dm.targets
                    .push(Target::Object(g.create_object_from_definition(
                        &d,
                        B,
                        Zone::Battlefield,
                    )));
            }
        }
        "toil" => {
            for _ in 0..2 {
                body(&mut g, B, Zone::Library);
            }
            dm.targets = vec![Target::Player(B); 2];
        }
        "give" | "same" | "turn" => {
            for _ in 0..3 {
                body(&mut g, A, Zone::Library);
            }
            let x = creature(&mut g, "Both halves", 2, 4);
            dm.targets = vec![Target::Object(x); 2];
            subject = Some(x);
        }
        "flesh" => {
            let grave = body(&mut g, B, Zone::Graveyard);
            let x = creature(&mut g, "Dealer", 2, 4);
            dm.targets = vec![
                Target::Object(grave),
                Target::Object(x),
                Target::Object(x),
                Target::Player(B),
            ];
            subject = Some(x);
        }
        "catch" => {
            let x = creature(&mut g, "Acquired", 2, 4);
            g.set_current_controller(x, B).unwrap();
            dm.targets.push(Target::Object(x));
            subject = Some(x);
        }
        "break" => {
            let mut last = None;
            for _ in 0..8 {
                last = Some(body(&mut g, B, Zone::Library));
            }
            subject = last;
            dm.targets.push(Target::Player(B));
        }
        "beck" => {
            for _ in 0..4 {
                body(&mut g, A, Zone::Library);
            }
        }
        "alive" => {}
        _ => panic!("invalid split scenario"),
    }
    cast(&mut g, id, true, &mut dm).unwrap();
    assert_eq!(g.stack.len(), 1);
    assert!(matches!(
        g.stack[0].casting_method.origin_method(),
        CastingMethod::Fuse
    ));
    assert_eq!(g.stack[0].targets, dm.targets);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    if k == "same" {
        return;
    }
    if k == "partial" {
        for mask in 0..4 {
            let mut test = g.clone();
            let mut keys = Vec::new();
            for (i, target) in dm.targets.iter().enumerate() {
                let Target::Object(obj) = *target else {
                    unreachable!()
                };
                keys.push(test.object(obj).unwrap().stable_id);
                if mask & (1 << i) != 0 {
                    test.move_object_by_effect(obj, Zone::Exile).unwrap();
                }
            }
            resolve_stack_entry(&mut test).unwrap();
            assert!(test.stack.is_empty());
            for (i, key) in keys.into_iter().enumerate() {
                assert_eq!(
                    test.object(test.find_object_by_stable_id(key).unwrap())
                        .unwrap()
                        .zone,
                    if mask & (1 << i) != 0 {
                        Zone::Exile
                    } else {
                        Zone::Graveyard
                    }
                );
            }
        }
        return;
    }
    if k == "beck" {
        let mut q = TriggerQueue::new();
        let mut state = PriorityLoopState::new(g.players_in_game());
        for _ in 0..2 {
            apply_priority_response_with_dm(
                &mut g,
                &mut q,
                &mut state,
                &PriorityResponse::PriorityAction(LegalAction::PassPriority),
                &mut First,
            )
            .unwrap();
        }
        ironsmith::game_loop::advance_priority_with_dm(&mut g, &mut q, &mut First).unwrap();
        assert_eq!(g.battlefield.len(), 4);
        assert_eq!(g.stack.len(), 4);
        for _ in 0..4 {
            resolve_stack_entry_with(&mut g, &mut First)
                .unwrap()
                .expect_complete();
        }
        assert_eq!(g.player(A).unwrap().hand.len(), 4);
        return;
    }
    resolve_stack_entry_with(&mut g, &mut First)
        .unwrap()
        .expect_complete();
    match k {
        "give" => {
            assert_eq!(
                g.counter_count(subject.unwrap(), CounterType::PlusOnePlusOne),
                0
            );
            assert_eq!(g.player(A).unwrap().hand.len(), 3);
        }
        "toil" => {
            assert_eq!(g.player(B).unwrap().hand.len(), 2);
            assert_eq!(g.player(B).unwrap().life, 16);
        }
        "alive" => {
            assert_eq!(g.battlefield.len(), 1);
            assert_eq!(g.player(A).unwrap().life, 22);
        }
        "flesh" => {
            assert_eq!(
                g.counter_count(subject.unwrap(), CounterType::PlusOnePlusOne),
                3
            );
            assert_eq!(g.player(B).unwrap().life, 15);
        }
        "turn" => {
            ironsmith::apply_state_based_actions(&mut g).unwrap();
            assert!(!g.battlefield.contains(&subject.unwrap()));
        }
        "catch" => {
            assert!(g.battlefield.is_empty());
            assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
        }
        "break" => {
            assert_eq!(g.battlefield.len(), 1);
            assert_eq!(g.current_controller(g.battlefield[0]), Some(A));
            assert_eq!(g.player(B).unwrap().graveyard.len(), 7);
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    let mut parts = c.scenario.trim_start_matches("shared:").split(':');
    let key = parts.next().unwrap();
    match key {
        "timing" | "madness" => madness(c, key, parts.next().unwrap()),
        "strive" | "free" | "value" => strive(c, key, parts.next().unwrap()),
        "splice" | "ritual" | "illegal" | "counter" => splice(
            c,
            key,
            parts.next().unwrap(),
            parts.next().unwrap().parse().unwrap(),
        ),
        "bargain" => bargain(c),
        _ => fused(c, key),
    }
}
