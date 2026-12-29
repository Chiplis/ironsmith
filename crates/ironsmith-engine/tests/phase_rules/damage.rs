use ironsmith::{
    decision::DecisionMaker,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    events::{DamageEvent, DamageTarget, cause::EventCause},
    filter::Comparison,
    game_state::StackEntry,
    triggers::{ThisDealsDamageTrigger, TriggerContext, TriggerEvent, TriggerMatcher},
    *,
};
const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);

#[derive(Default)]
struct Choices {
    sources: Vec<ObjectId>,
    replacements: usize,
    preferred: Option<ObjectId>,
}
impl DecisionMaker for Choices {
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        c.requirements
            .iter()
            .filter_map(|r| r.legal_targets.first().copied())
            .collect()
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.sources = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect();
        if let Some(preferred) = self.preferred
            && self.sources.contains(&preferred)
        {
            return vec![preferred];
        }
        self.sources
            .iter()
            .copied()
            .take(c.max.unwrap_or(c.min))
            .collect()
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if c.description == "Choose which replacement effect to apply" {
            self.replacements += 1;
        }
        c.options
            .iter()
            .find(|x| x.legal)
            .map(|x| x.index)
            .into_iter()
            .collect()
    }
}
fn def(name: &str, text: &str) -> cards::CardDefinition {
    ironsmith_compiler_runtime::compile_to_runtime_definition(name, text, false).unwrap()
}
fn game() -> GameState {
    GameState::new(vec!["A".into(), "B".into()], 20)
}
fn resolve(g: &mut GameState, dm: &mut Choices) {
    game_loop::resolve_stack_entry_with(g, dm)
        .unwrap()
        .expect_complete();
}
fn drain(g: &mut GameState, dm: &mut Choices) {
    let mut q = TriggerQueue::new();
    game_loop::drain_pending_trigger_events(g, &mut q);
    game_loop::put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
}
fn piker() -> cards::CardDefinition {
    def(
        "Goblin Piker",
        "Mana cost: {1}{R}\nType: Creature — Goblin Warrior\nPower/Toughness: 2/1",
    )
}
#[test]
fn phase_rules_large_damage_thresholds() {
    let mut g = game();
    let id = g.create_object_from_definition(&piker(), A, Zone::Battlefield);
    let ctx = TriggerContext::for_source(id, A, &g);
    let event = TriggerEvent::new_with_provenance(
        DamageEvent::with_cause(
            id,
            DamageTarget::Player(B),
            u32::MAX - 1,
            true,
            EventCause::effect(),
        ),
        provenance::ProvNodeId::default(),
    );
    let matches = |comparison| {
        ThisDealsDamageTrigger::new()
            .with_amount(comparison)
            .matches(&event, &ctx)
    };
    assert!(matches(Comparison::GreaterThanOrEqual(3)));
    assert!(matches(Comparison::GreaterThan(i32::MAX)));
    assert!(!matches(Comparison::Equal(i32::MAX)));
    assert!(!matches(Comparison::LessThan(0)));
    let combat = triggers::ThisDealsCombatDamageToPlayerTrigger::new(target::PlayerFilter::Any);
    assert_eq!(combat.event_value_amount(&event, &ctx), Some(i32::MAX));
    let shield = prevention::PreventionShieldId::new(1);
    let prevented = |amount| {
        events::DamagePreventedEvent::new(id, DamageTarget::Player(A), amount, id, A, true)
            .with_prevention_shield(shield)
    };
    let mut total = prevented(u32::MAX);
    assert!(total.merge_simultaneous(prevented(1)).unwrap());
    let event = TriggerEvent::new_with_provenance(total, provenance::ProvNodeId::default());
    let listener = triggers::DamageToPlayerPreventedTrigger {
        player: target::PlayerFilter::You,
    };
    assert!(listener.matches(&event, &ctx));
    assert_eq!(listener.event_value_amount(&event, &ctx), Some(i32::MAX));
}
#[test]
fn phase_rules_large_life_trigger() {
    let mut g = game();
    let mut dm = Choices::default();
    g.players[0].life = -2147483640;
    g.players[1].life = i32::MAX;
    let d = cards::builders::CardDefinitionBuilder::new(CardId::new(), "Giant")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(i32::MAX, 2))
        .build();
    let x = g.create_object_from_definition(&d, A, Zone::Battlefield);
    for card in [
        def(
            "Platinum Angel",
            "Type: Artifact Creature — Angel\nPower/Toughness: 4/4\nFlying\nYou can't lose the game and your opponents can't win the game.",
        ),
        def(
            "Boon Reflection",
            "Type: Enchantment\nIf you would gain life, you gain twice that much life instead.",
        ),
        def(
            "Sanguine Bond",
            "Type: Enchantment\nWhenever you gain life, target opponent loses that much life.",
        ),
    ] {
        g.create_object_from_definition(&card, A, Zone::Battlefield);
    }
    let s=g.create_object_from_definition(&def("Dazzling Reflection","Type: Instant\nYou gain life equal to target creature's power. The next time that creature would deal damage this turn, prevent that damage."),A,Zone::Stack);
    g.refresh_continuous_state().unwrap();
    g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Object(x)]));
    resolve(&mut g, &mut dm);
    drain(&mut g, &mut dm);
    assert_eq!(g.players[0].life, i32::MAX);
    assert_eq!(g.stack.len(), 1);
    resolve(&mut g, &mut dm);
    assert_eq!(g.players[1].life, -2147483647);
}
#[test]
fn phase_rules_linked_exile_damage_source() {
    let mut g = game();
    let mut dm = Choices::default();
    let pike = piker();
    g.create_object_from_definition(&pike, B, Zone::Battlefield);
    let sky = def(
        "Skyclave Apparition",
        "Type: Creature — Kor Spirit\nPower/Toughness: 2/2\nWhen Skyclave Apparition enters, exile up to one target nonland, nontoken permanent you don't control with mana value 4 or less.\nWhen Skyclave Apparition leaves the battlefield, the exiled card's owner creates an X/X blue Illusion creature token, where X is the mana value of the exiled card.",
    );
    let id = g.create_object_from_definition(&sky, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A));
    resolve(&mut g, &mut dm);
    drain(&mut g, &mut dm);
    resolve(&mut g, &mut dm);
    let sky = g.battlefield[0];
    let ex = g.exile[0];
    assert_eq!(g.last_exiled_with_source(sky), Some(ex));
    g.move_object(sky, Zone::Graveyard, EventCause::from_game_rule())
        .unwrap();
    drain(&mut g, &mut dm);
    assert_eq!(g.stack.len(), 1);
    let unrelated = g.create_object_from_definition(&pike, B, Zone::Exile);
    dm.preferred = Some(ex);
    let reverse = def(
        "Reverse Damage",
        "Type: Instant\nThe next time a source of your choice would deal damage to you this turn, prevent that damage. You gain life equal to the damage prevented this way.",
    );
    let id = g.create_object_from_definition(&reverse, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A));
    resolve(&mut g, &mut dm);
    assert!(dm.sources.contains(&ex));
    assert!(!dm.sources.contains(&unrelated));
    resolve(&mut g, &mut dm);
    assert!(g.stack.is_empty());
    // After the leave trigger resolves, only the waiting shield refers to the exiled card.
    let id = g.create_object_from_definition(&reverse, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A));
    dm.sources.clear();
    resolve(&mut g, &mut dm);
    assert!(dm.sources.contains(&ex));
}
#[test]
fn phase_rules_pending_redirect_damage_source() {
    let mut g = game();
    let mut dm = Choices::default();
    let x=g.create_object_from_definition(&def("Mogg Fanatic","Type: Creature — Goblin\nPower/Toughness: 1/1\nSacrifice Mogg Fanatic: It deals 1 damage to any target."),A,Zone::Battlefield);
    let y = g.create_object_from_definition(&piker(), B, Zone::Battlefield);
    let z=g.create_object_from_definition(&def("Jade Monolith","Type: Artifact\n{1}: The next time a source of your choice would deal damage to target creature this turn, that damage is dealt to you instead."),B,Zone::Battlefield);
    let fan = g.current_activated_ability(x, 0).unwrap();
    let snap = snapshot::ObjectSnapshot::from_object(g.object(x).unwrap(), &g);
    g.move_object(x, Zone::Graveyard, EventCause::from_game_rule())
        .unwrap();
    g.push_to_stack(
        StackEntry::ability(x, A, fan.effects)
            .with_targets(vec![Target::Object(y)])
            .with_source_snapshot(snap),
    );
    for _ in 0..2 {
        let mono = g.current_activated_ability(z, 0).unwrap();
        g.push_to_stack(
            StackEntry::ability(z, B, mono.effects).with_targets(vec![Target::Object(y)]),
        );
        dm.sources.clear();
        resolve(&mut g, &mut dm);
        assert_eq!(dm.sources.first(), Some(&x));
        g.pop_from_stack();
    }
}
#[test]
fn phase_rules_simultaneous_damage_replacement() {
    let bubble = def(
        "Force Bubble",
        "Type: Enchantment\nIf damage would be dealt to you, put that many depletion counters on Force Bubble instead.\nWhen there are four or more depletion counters on Force Bubble, sacrifice it.\nAt the beginning of the end step, remove all depletion counters from Force Bubble.",
    );
    let pike = piker();
    let mut g = game();
    let mut dm = Choices::default();
    let [x, y] = [(); 2].map(|_| g.create_object_from_definition(&bubble, A, Zone::Battlefield));
    let sources = [(); 2].map(|_| g.create_object_from_definition(&pike, B, Zone::Battlefield));
    g.refresh_continuous_state().unwrap();
    for (i, combat) in [true, false].into_iter().enumerate() {
        let assignments = sources.map(|source| events::processing::SimultaneousDamageEvent {
            source,
            target: DamageTarget::Player(A),
            amount: 2,
            is_combat: combat,
            unpreventable: false,
            cause: EventCause::effect(),
            source_snapshot: None,
        });
        events::processing::process_simultaneous_damage_assignments_with_event_with_dm(
            &mut g,
            &assignments,
            &mut dm,
        )
        .unwrap();
        assert_eq!(dm.replacements, i + 1);
        let mut counts = [x, y].map(|id| g.counter_count(id, CounterType::Depletion));
        counts.sort();
        assert_eq!(counts, [0, 4 * (i as u32 + 1)]);
    }
}
