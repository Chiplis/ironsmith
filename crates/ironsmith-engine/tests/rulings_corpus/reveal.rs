//! Public hand reveals, payment boundaries and ordered draws.
use super::*;
use ironsmith::{
    AbilityKind,
    CardType::*,
    ChooseSpec, DecisionMaker, Effect, EffectContext, EffectExecutor, LegalAction, ManaCost,
    ManaSymbol, ObjectId, PriorityLoopState, PriorityResponse, StackEntry, Step, Subtype,
    Supertype, TagKey, Target, TriggerQueue, TurnAction, TurnRunner, TurnRunnerState,
    compute_legal_actions,
    decision::{GameProgress, SelectFirstDecisionMaker as First},
    decisions::context::{
        BooleanContext, PartitionContext, SelectObjectsContext, SelectOptionsContext,
        TextInputContext, ViewCardsContext,
    },
    effects::{DrawCardsEffect, PUBLIC_REVEALED_TAG},
    game_loop::{
        CastStage, apply_decision_context_with_dm, apply_priority_response_with_dm,
        build_target_assignments, extract_target_requirements_from_program_with_modes,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    static_abilities::StaticAbilityId as Keyword,
};
fn fill(g: &mut GameState, p: PlayerId, z: Zone, t: CardType) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Probe")
        .card_types(vec![t])
        .mana_cost(ManaCost::new())
        .build();
    g.create_object_from_definition(&d, p, z)
}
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
#[derive(Default)]
struct Watch {
    views: Vec<(PlayerId, Vec<ObjectId>)>,
    before: Option<(String, ObjectId)>,
    sizes: Vec<usize>,
    choose: Option<ObjectId>,
}
impl DecisionMaker for Watch {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_text(&mut self, _: &GameState, _: &TextInputContext) -> String {
        "Lightning Bolt".into()
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(x) = self.choose
            && c.candidates.iter().any(|o| o.legal && o.id == x)
        {
            return vec![x];
        }
        First.decide_objects(g, c)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.description.to_lowercase().contains("behold"))
        {
            return vec![o.index];
        }
        First.decide_options(g, c)
    }
    fn view_cards(
        &mut self,
        _: &GameState,
        _: PlayerId,
        cards: &[ObjectId],
        ctx: &ViewCardsContext,
    ) {
        if ctx.public && ctx.zone == Zone::Hand {
            self.views.push((ctx.subject, cards.to_vec()))
        }
    }
    fn decide_partition(&mut self, g: &GameState, ctx: &PartitionContext) -> Vec<ObjectId> {
        self.sizes.push(ctx.cards.len());
        if let Some((name, id)) = &self.before {
            match name.as_str() {
                "Fated Retribution" => assert!(!g.battlefield.contains(id)),
                "Glimpse the Sun God" => assert!(g.is_tapped(*id)),
                "Fated Return" => assert_eq!(g.battlefield.len(), 1),
                "Sea God's Revenge" => assert_eq!(g.player(B).unwrap().hand.len(), 1),
                "Dissolve" | "Stymied Hopes" => {
                    assert!(!g.stack.iter().any(|s| s.object_id == *id))
                }
                "Battlewise Hoplite" => {
                    assert_eq!(g.counter_count(*id, CounterType::PlusOnePlusOne), 1)
                }
                _ => {}
            }
        }
        vec![ctx.cards[0].0]
    }
}
fn hand(c: &Case) {
    for target in [A, B] {
        let mut g = game();
        let land = fill(&mut g, target, Zone::Hand, Land);
        let plain = CardDefinitionBuilder::new(CardId::new(), "Plains")
            .card_types(vec![Land])
            .supertypes(vec![Supertype::Basic])
            .subtypes(vec![Subtype::Plains])
            .build();
        g.create_object_from_definition(&plain, target, Zone::Hand);
        fill(&mut g, target, Zone::Hand, Instant);
        fill(&mut g, target, Zone::Hand, Instant);
        let ids = g.player(target).unwrap().hand.to_vec();
        spell(&mut g, c, vec![Target::Player(target)], 0);
        let mut dm = Watch::default();
        resolve(&mut g, &mut dm);
        assert!(
            dm.views.iter().any(|(p, xs)| *p == target
                && xs.len() == ids.len()
                && ids.iter().all(|x| xs.contains(x))),
            "expected a public view of every card of {target:?}, got {:?}",
            dm.views
        );
        if c.name == "Encroach" {
            assert!(!g.player(target).unwrap().hand.contains(&land));
            assert_eq!(g.player(target).unwrap().hand.len(), 3)
        }
        if c.name == "Search Warrant" {
            assert_eq!(g.player(A).unwrap().life, 24)
        }
    }
}
fn offer(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|x| matches!(x,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}
fn payment(c: &Case, kind: Option<&str>) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let pip = match c.name.as_str() {
        "Caustic Exhale" | "Champion of the Weird" | "Mudbutton Cursetosser" => ManaSymbol::Black,
        "Kinsbaile Aspirant" | "Champion of the Clachan" | "Osseous Exhale" => ManaSymbol::White,
        "Champions of the Shoal" | "Silvergill Mentor" | "Dispelling Exhale" => ManaSymbol::Blue,
        "Lys Alana Dignitary" | "Champions of the Perfect" | "Piercing Exhale" => ManaSymbol::Green,
        _ => ManaSymbol::Red,
    };
    // Only fund the printed base cost for behold-or-pay spells.
    let mana = match c.name.as_str() {
        "Caustic Exhale" | "Kinsbaile Aspirant" | "Mudbutton Cursetosser" | "Soulbright Seeker" => {
            1
        }
        "Lys Alana Dignitary" | "Silvergill Mentor" => 2,
        _ => 4,
    };
    g.player_mut(A).unwrap().mana_pool.add(pip, mana);
    let mut dm = Watch::default();
    if let Some(typ) = kind {
        let victim = creature(&mut g, "Victim", 3, 4);
        if c.name == "Osseous Exhale" {
            let mut combat = ironsmith::CombatState::default();
            combat.attackers.push(ironsmith::AttackerInfo {
                creature: victim,
                target: ironsmith::AttackTarget::Player(B),
            });
            g.combat = Some(combat);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
        }
        if c.name == "Piercing Exhale" {
            creature(&mut g, "Second", 2, 3);
        }
        if c.name == "Dispelling Exhale" {
            let target = fill(&mut g, B, Zone::Stack, Instant);
            g.push_to_stack(StackEntry::new(target, B));
        }
        let ty = match typ {
            "elf" => Subtype::Elf,
            "kithkin" => Subtype::Kithkin,
            "dragon" => Subtype::Dragon,
            "merfolk" => Subtype::Merfolk,
            "elemental" => Subtype::Elemental,
            "goblin" => Subtype::Goblin,
            _ => unreachable!(),
        };
        let d = CardDefinitionBuilder::new(CardId::new(), "Hand witness")
            .card_types(vec![Creature])
            .subtypes(vec![ty])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let chosen = g.create_object_from_definition(&d, A, Zone::Hand);
        dm.choose = Some(chosen);
        if c.comment.starts_with("If a card in your hand") {
            g.reveal_hand_this_turn(A);
            assert!(g.hand_revealed_by_effect(A));
        }
    } else {
        assert!(offer(&g, id).is_none(), "missing discard payment");
        for _ in 0..2 {
            fill(&mut g, A, Zone::Hand, Land);
        }
    }
    let action = offer(&g, id).expect("cast with legal payment");
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let mut progress = apply_priority_response_with_dm(
        &mut g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        &mut dm,
    )
    .unwrap();
    for _ in 0..24 {
        if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("cast interrupted")
        };
        progress = if state
            .pending_cast
            .as_ref()
            .is_some_and(|s| s.stage == CastStage::ChoosingOptionalCosts)
        {
            apply_priority_response_with_dm(
                &mut g,
                &mut q,
                &mut state,
                &PriorityResponse::OptionalCosts(vec![(0, 1)]),
                &mut dm,
            )
        } else {
            apply_decision_context_with_dm(&mut g, &mut q, &mut state, &ctx, &mut dm)
        }
        .unwrap();
    }
    let top = g.stack.last().unwrap();
    assert_eq!(
        g.current_name(top.object_id).as_deref(),
        Some(c.name.as_str())
    );
    if let Some(chosen) = dm.choose {
        if c.name.starts_with("Champion") {
            assert!(g.player(A).unwrap().hand.is_empty());
            assert_eq!(g.exile.len(), 1);
        } else {
            assert!(g.player(A).unwrap().hand.contains(&chosen));
            assert!(
                top.tagged_objects
                    .get(&TagKey::from(PUBLIC_REVEALED_TAG))
                    .is_some_and(|xs| xs.iter().any(|x| x.object_id == chosen)),
                "public reveal must remain on stack entry through resolution"
            );
            let spell = top.object_id;
            let body = creature(&mut g, "Respond", 1, 1);
            g.push_to_stack(StackEntry::ability(
                body,
                B,
                vec![Effect::counter(ChooseSpec::SpecificObject(spell))],
            ));
            resolve(&mut g, &mut First);
            assert!(!g.stack.iter().any(|s| s.object_id == spell));
            assert!(!g.hand_card_has_active_reveal(chosen));
        }
    } else {
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
        assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
    }
}

fn ability(c: &Case, src: ObjectId) -> StackEntry {
    let activated = matches!(
        c.name.as_str(),
        "Bonded Fetch"
            | "Erratic Visionary"
            | "Facet Reader"
            | "Jalum Tome"
            | "Kasmina, Enigmatic Mentor"
            | "Merfolk Looter"
            | "Obsessive Stitcher"
            | "Teferi's Protege"
            | "Teferi, Master of Time"
            | "The Royal Scions"
            | "Doom Whisperer"
            | "Stormcaller of Keranos"
    );
    let program = c
        .def
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Activated(x) if activated => Some(x.effects.clone()),
            AbilityKind::Triggered(x) if !activated => Some(x.effects.clone()),
            _ => None,
        })
        // Prowess is also a trigger. The combat-damage trigger follows it.
        .nth(usize::from(c.name == "Jeskai Elder"))
        .expect("printed ability");
    StackEntry::ability(src, A, program)
}
fn loot(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let x = fill(&mut g, A, Zone::Library, Instant);
    let stable = g.object(x).unwrap().stable_id;
    g.push_to_stack(ability(c, id));
    resolve(&mut g, &mut First);
    assert_eq!(g.turn_store.turn_history.cards_drawn_by_player(A), 1);
    assert_eq!(
        g.object(g.find_object_by_stable_id(stable).unwrap())
            .unwrap()
            .zone,
        Zone::Graveyard
    );
    assert!(g.player(A).unwrap().hand.is_empty());
    assert_eq!(g.turn_store.turn_history.spells_cast_by_player(A), 0);
}
fn drawing(c: &Case, tapped: bool, leave: bool) {
    let mut g = game();
    for _ in 0..5 {
        fill(&mut g, A, Zone::Library, Land);
    }
    let id = g.create_object_from_definition(
        &c.def,
        if c.name == "Malignant Growth" { B } else { A },
        Zone::Battlefield,
    );
    if c.name == "Righteous Authority" {
        let host = creature(&mut g, "Host", 2, 2);
        assert!(g.attach_object_to_target(id, AttachmentTarget::Object(host)));
    }
    if c.scenario == "two" {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    }
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    let mut runner = TurnRunner::from_state_for_sync(TurnRunnerState::Draw);
    let mut q = TriggerQueue::new();
    assert!(matches!(
        runner.advance(&mut g, &mut q).unwrap(),
        TurnAction::RunPriority
    ));
    assert_eq!(g.player(A).unwrap().hand.len(), 1);
    assert!(g.stack.is_empty());
    assert!(q.entries.iter().any(|e| e.source == id));
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    assert!(!g.stack.is_empty());
    assert_eq!(g.player(A).unwrap().hand.len(), 1);
    if c.scenario == "two" {
        assert_eq!(g.stack.len(), 2);
        for i in 1..=2 {
            resolve(&mut g, &mut First);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(g.player(A).unwrap().graveyard.len(), i);
        }
    } else if c.name == "Howling Mine" {
        if tapped {
            g.tap(id);
        }
        if leave {
            g.move_object_by_effect(id, Zone::Graveyard).unwrap();
        }
        resolve(&mut g, &mut First);
        assert_eq!(
            g.player(A).unwrap().hand.len(),
            if tapped { 1 } else { 2 },
            "tapped={tapped}, left={leave}"
        );
        let mut h = game();
        let mine = h.create_object_from_definition(&c.def, A, Zone::Battlefield);
        h.tap(mine);
        h.turn.phase = Phase::Beginning;
        h.turn.step = Some(Step::Draw);
        ironsmith::generate_and_queue_step_triggers(&mut h, &mut q);
        assert!(!q.entries.iter().any(|e| e.source == mine));
    }
}
fn visions(c: &Case) {
    for player in [A, B] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        fill(&mut g, player, Zone::Library, Land);
        let source = g.new_object_id();
        let r = DrawCardsEffect::you(1)
            .execute(&mut g, &mut EffectContext::new_default(source, player))
            .unwrap();
        for event in r.events {
            g.queue_trigger_event(event.provenance(), event);
        }
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert_eq!(q.entries.iter().filter(|e| e.source == id).count(), 1);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        resolve(&mut g, &mut First);
        assert_eq!(g.player(player).unwrap().life, 19);
    }
}
fn mill(c: &Case) {
    let mut g = game();
    let third = fill(&mut g, A, Zone::Library, Land);
    let stable = g.object(third).unwrap().stable_id;
    fill(&mut g, A, Zone::Library, Instant);
    fill(&mut g, A, Zone::Library, Instant);
    spell(&mut g, c, vec![Target::Player(A)], 0);
    resolve(&mut g, &mut First);
    assert_eq!(g.player(A).unwrap().hand.len(), 1);
    assert_eq!(
        g.object(g.player(A).unwrap().hand[0]).unwrap().stable_id,
        stable
    );
    assert_eq!(g.player(A).unwrap().graveyard.len(), 3);
}
fn arrange(c: &Case) {
    let mut g = game();
    for _ in 0..5 {
        fill(&mut g, A, Zone::Library, Land);
    }
    let id = if c.scenario == "sequence" {
        let d = CardDefinitionBuilder::new(CardId::new(), "Other")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let v = match c.name.as_str() {
            "Dissolve" | "Stymied Hopes" => {
                let x = fill(&mut g, B, Zone::Stack, Instant);
                g.push_to_stack(StackEntry::new(x, B));
                x
            }
            "Fated Return" => g.create_object_from_definition(&d, A, Zone::Graveyard),
            _ => g.create_object_from_definition(&d, B, Zone::Battlefield),
        };
        spell(
            &mut g,
            c,
            if c.name == "Fated Retribution" {
                vec![]
            } else {
                vec![Target::Object(v)]
            },
            u32::from(c.name == "Glimpse the Sun God"),
        );
        v
    } else {
        let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        g.push_to_stack(ability(c, x));
        x
    };
    let mut dm = Watch {
        before: Some((c.name.clone(), id)),
        ..Default::default()
    };
    resolve(&mut g, &mut dm);
    let size = if c.scenario == "sequence" {
        if c.name.starts_with("Fated") { 2 } else { 1 }
    } else {
        c.scenario.rsplit(':').next().unwrap().parse().unwrap()
    };
    assert_eq!(dm.sizes, vec![size]);
    if c.scenario.contains("surveil") {
        assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
    }
}
fn visibility(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let id = creature(&mut g, "Host", 1, 1);
    g.turn.priority_player = Some(B);
    if c.scenario == "private" {
        g.refresh_continuous_state().unwrap();
        if c.name == "Glowcap Lantern" {
            assert!(!g.current_has_static_ability_id(id, Keyword::LookAtTopCardOfLibrary));
            assert!(g.attach_object_to_target(src, AttachmentTarget::Object(id)));
            g.refresh_continuous_state().unwrap();
            assert!(g.current_has_static_ability_id(id, Keyword::LookAtTopCardOfLibrary));
        } else {
            assert!(g.current_has_static_ability_id(src, Keyword::LookAtTopCardOfLibrary));
            // Lens grants access through an object restriction. Exercise the
            // resulting permission rather than requiring a particular ability ID.
            let hidden = fill(&mut g, B, Zone::Battlefield, Creature);
            assert!(g.set_face_down(hidden));
            g.refresh_continuous_state().unwrap();
            assert!(g.can_player_look_at_face_down_permanent(hidden, A));
            g.move_object_by_effect(src, Zone::Graveyard).unwrap();
            g.refresh_continuous_state().unwrap();
            assert!(!g.can_player_look_at_face_down_permanent(hidden, A));
        }
        assert_eq!(g.turn.priority_player, Some(B));
        assert!(g.stack.is_empty());
    } else {
        // CR 401.6 changes a previously public card's identity when uncovered.
        // Cover each card, draw a group, then verify the new top's reveal epoch.
        let mut ids = vec![];
        for _ in 0..4 {
            let x = fill(&mut g, A, Zone::Library, Land);
            g.refresh_continuous_state().unwrap();
            ids.push((x, g.object(x).unwrap().stable_id));
        }
        for n in 1..=3 {
            let mut trial = g.clone();
            DrawCardsEffect::you(n)
                .execute(&mut trial, &mut EffectContext::new_default(id, A))
                .unwrap();
            trial.refresh_continuous_state().unwrap();
            let p = trial.player(A).unwrap();
            assert_eq!(p.hand.len(), n as usize);
            let top = *p.library.last().unwrap();
            let (old, stable) = ids[3 - n as usize];
            assert_eq!(trial.object(top).unwrap().stable_id, stable);
            assert_ne!(
                top, old,
                "publicly revealed top must begin a new identity epoch"
            );
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "self" => hand(c),
        "pay" => payment(c, None),
        "loot" => loot(c),
        "draw" | "two" => drawing(c, false, false),
        "mine" => match c.id {
            31675 => {
                for tapped in [false, true] {
                    drawing(c, tapped, true)
                }
            }
            31676 => {
                for tapped in [false, true] {
                    drawing(c, tapped, false)
                }
            }
            31677 => drawing(c, false, false),
            _ => unreachable!(),
        },
        "visions" => visions(c),
        "mill" => mill(c),
        "private" | "public" => visibility(c),
        key if key.starts_with("behold:") => payment(c, Some(&key[7..])),
        key if key.starts_with("arrange:") || key == "sequence" => arrange(c),
        _ => panic!("unknown reveal scenario"),
    }
}
