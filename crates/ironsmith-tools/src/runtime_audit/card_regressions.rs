//! Resolve the compiled programs so the assertions cover both parsing and execution.
use ironsmith::{
    CardId, CardType, GameState, ObjectId, PlayerId, Subtype, Supertype, Zone,
    ability::AbilityKind,
    cards::{CardDefinition, builders::CardDefinitionBuilder},
    decision::{DecisionMaker, SelectFirstDecisionMaker},
    decisions::context::{BooleanContext, SelectObjectsContext, TargetsContext},
    game_loop::resolve_stack_entry_with,
    game_state::{StackEntry, Target},
    mana::ManaSymbol,
};

const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);
const C: PlayerId = PlayerId(2);

fn game() -> GameState {
    GameState::new(vec!["A".into(), "B".into(), "C".into()], 20)
}
fn compile((name, text): (&str, &str)) -> CardDefinition {
    crate::compile_to_runtime_definition(name, text, false).unwrap()
}
fn forest() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Forest")
        .card_types(vec![CardType::Land])
        .supertypes(vec![Supertype::Basic])
        .subtypes(vec![Subtype::Forest])
        .build()
}
fn trigger(d: &CardDefinition) -> &ironsmith::ability::TriggeredAbility {
    d.abilities
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Triggered(t) => Some(t),
            _ => None,
        })
        .unwrap()
}
fn resolve(g: &mut GameState, entry: StackEntry, dm: &mut dyn DecisionMaker) {
    g.push_to_stack(entry);
    assert!(matches!(
        resolve_stack_entry_with(g, dm).unwrap(),
        ironsmith::ExecutionProgress::Complete(())
    ));
}

#[derive(Default)]
struct Choices {
    accept: bool,
    take: usize,
    prompts: usize,
    selected: Vec<ObjectId>,
}
impl DecisionMaker for Choices {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.prompts += 1;
        self.accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        // Repeated searches of the same library precede the group move.
        let picks: Vec<_> = c
            .candidates
            .iter()
            .filter(|o| o.legal && !self.selected.contains(&o.id))
            .take(self.take.max(c.min).min(c.max.unwrap_or(usize::MAX)))
            .map(|o| o.id)
            .collect();
        self.selected.extend_from_slice(&picks);
        picks
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        let [req] = c.requirements.as_slice() else {
            panic!("expected one player group")
        };
        assert_eq!((req.min_targets, req.max_targets), (2, Some(2)));
        vec![Target::Player(B), Target::Player(C)]
    }
}
const VIC: (&str, &str) = (
    "Vic Fontaine, One Night Only",
    r#"Mana cost: {1}{R}{W}
Type: Legendary Artifact Creature — Illusion Performer
First printed set: Star Trek Commander
Power/Toughness: 3/3
Seek out — Whenever you draw your second card each turn, one or two target creatures each get +2/+0 and gain lifelink until end of turn."#,
);

const MOHIAM: (&str, &str) = (
    "Mohiam, Imperial Truthsayer",
    r#"Mana cost: {1}{U}{B}
Type: Legendary Creature — Human Advisor
First printed set: Secret Lair Drop
Power/Toughness: 1/3
{T}: Look at the top card of target player's library. You may put it into their graveyard.
At the beginning of your end step, you may pay {2}. When you do, exile the top card of two target players' libraries. For each nonland card exiled this way, its owner loses life equal to its mana value and it becomes plotted. (Its owner may cast it as a sorcery on a later turn without paying its mana cost.)"#,
);

const HEROIC: (&str, &str) = (
    "Heroic Sacrifice",
    r#"Mana cost: {1}{W}
Type: Instant
First printed set: Marvel Super Heroes Commander
Choose target creature you control. Until end of turn, all damage that would be dealt to you and creatures you control is dealt to the chosen creature instead (if it's still on the battlefield). When that creature dies this turn, put its counters on up to one target creature you control and draw a card."#,
);

const SHAI: (&str, &str) = (
    "Shai-Hulud",
    r#"Mana cost: {6}{G}{G}{G}
Type: Creature — Wurm
First printed set: Secret Lair Drop
Power/Toughness: 12/12
Trample, indestructible
When this creature enters, destroy all artifacts and enchantments. For each player who controlled a permanent destroyed this way, search your library for a basic land card or a Desert card. Put those cards onto the battlefield tapped, then shuffle."#,
);

const SIN: (&str, &str) = (
    "Sin, Spira's Punishment",
    r#"Mana cost: {4}{B}{G}{U}
Type: Legendary Creature — Leviathan Avatar
First printed set: Final Fantasy
Power/Toughness: 7/7
Flying
Whenever Sin enters or attacks, exile a permanent card from your graveyard at random, then create a tapped token that's a copy of that card. If the exiled card is a land card, repeat this process."#,
);

const BLEX: (&str, &str) = (
    "Search for Blex",
    r#"Mana cost: {2}{B}{B}
Type: Sorcery
First printed set: Strixhaven: School of Mages Promos
Look at the top five cards of your library. You may put any number of them into your hand and the rest into your graveyard. You lose 3 life for each card you put into your hand this way."#,
);

#[test]
fn search_for_blex_decline_is_distinct_from_taking_zero() {
    let d = compile(BLEX);
    assert!(
        d.canonical_text.contains(
            "You may put any number of them into your hand and the rest into your graveyard"
        ),
        "{}",
        d.canonical_text
    );
    for (accept, take) in [(false, 0), (true, 2), (true, 5), (true, 0)] {
        let mut g = game();
        let land = forest();
        for _ in 0..6 {
            g.create_object_from_definition(&land, A, Zone::Library);
        }
        let before = g.player(A).unwrap().library.clone();
        let source = g.create_object_from_definition(&d, A, Zone::Stack);
        let mut dm = Choices {
            accept,
            take,
            ..Default::default()
        };
        resolve(&mut g, StackEntry::new(source, A), &mut dm);
        let p = g.player(A).unwrap();
        assert_eq!(dm.prompts, 1);
        assert_eq!(p.hand.len(), take);
        assert_eq!(p.life, 20 - 3 * take as i32, "accept={accept}, take={take}");
        assert_eq!(p.graveyard.len(), 1 + if accept { 5 - take } else { 0 });
        if !accept {
            assert_eq!(p.library, before);
        }
    }
}

#[test]
fn vic_fontaine_can_pump_one_or_two() {
    let d = compile(VIC);
    let t = trigger(&d);
    let [choice] = t.choices.as_slice() else {
        panic!("expected one target group")
    };
    assert_eq!((choice.count().min, choice.count().max), (1, Some(2)));
    for n in 1..=2 {
        let mut g = game();
        let source = g.create_object_from_definition(&d, A, Zone::Battlefield);
        let other = g.create_object_from_definition(&d, B, Zone::Battlefield);
        let targets = vec![Target::Object(source), Target::Object(other)];
        let entry = StackEntry::ability(source, A, t.effects.clone())
            .with_targets(targets[..n].to_vec())
            .with_target_assignments(vec![ironsmith::game_state::TargetAssignment {
                spec: choice.clone(),
                range: 0..n,
            }]);
        resolve(&mut g, entry, &mut SelectFirstDecisionMaker);
        for (id, expected) in [(source, true), (other, n == 2)] {
            let stats = g.calculated_characteristics(id).unwrap();
            assert_eq!(
                stats.static_abilities.iter().any(|a| a.has_lifelink()),
                expected
            );
        }
        assert_eq!(g.current_power(source), Some(5));
        assert_eq!(g.current_power(other), Some(if n == 2 { 5 } else { 3 }));
    }
}

#[test]
fn heroic_sacrifice_redirects_damage_to_the_announced_creature() {
    let mut g = game();
    let target = g.create_object_from_definition(&compile(SHAI), A, Zone::Battlefield);
    let source = g.create_object_from_definition(&compile(HEROIC), A, Zone::Stack);
    resolve(
        &mut g,
        StackEntry::new(source, A).with_targets(vec![Target::Object(target)]),
        &mut SelectFirstDecisionMaker,
    );
    let damage = ironsmith::Effect::deal_damage(
        3,
        ironsmith::target::ChooseSpec::Player(ironsmith::target::PlayerFilter::You),
    );
    resolve(
        &mut g,
        StackEntry::ability(target, A, vec![damage]),
        &mut SelectFirstDecisionMaker,
    );
    assert_eq!(g.player(A).unwrap().life, 20);
    assert_eq!(g.damage_on(target), 3);
}

#[test]
fn shai_hulud_searches_once_per_affected_controller() {
    let d = compile(SHAI);
    let relic = CardDefinitionBuilder::new(CardId::new(), "Relic")
        .card_types(vec![CardType::Artifact])
        .build();
    for (owners, expected) in [(vec![], 0), (vec![B, B], 1), (vec![B, B, C], 2)] {
        let mut g = game();
        let source = g.create_object_from_definition(&d, A, Zone::Battlefield);
        let land = forest();
        for _ in 0..4 {
            g.create_object_from_definition(&land, A, Zone::Library);
        }
        for owner in owners {
            g.create_object_from_definition(&relic, owner, Zone::Battlefield);
        }
        resolve(
            &mut g,
            StackEntry::ability(source, A, trigger(&d).effects.clone()),
            &mut Choices {
                accept: true,
                take: 1,
                ..Default::default()
            },
        );
        assert_eq!(g.player(A).unwrap().library.len(), 4 - expected);
        assert_eq!(g.battlefield.len(), 1 + expected);
        for &id in &g.battlefield {
            if id != source {
                assert!(g.is_tapped(id));
            }
        }
    }
}
#[test]
fn sin_only_copies_each_newly_exiled_card_once() {
    let d = compile(SIN);
    let t = trigger(&d);
    let repeat = t.effects.flattened_default_effects()[0]
        .downcast_ref::<ironsmith::effects::RepeatProcessEffect>()
        .unwrap();
    let gate = repeat
        .effects
        .last()
        .unwrap()
        .downcast_ref::<ironsmith::effects::WithIdEffect>()
        .unwrap()
        .effect
        .downcast_ref::<ironsmith::effects::ConditionalEffect>()
        .unwrap();
    let ironsmith::effect::Condition::TaggedObjectMatches(tag, _) = &gate.condition else {
        panic!("expected an exile-result condition");
    };
    assert_eq!(tag.as_str(), ironsmith_core::tag::LAST_EXILED_RESULT_TAG);
    // Bound the regression harness, so a stale land cannot hang the suite.
    let mut bounded = repeat.clone();
    assert_eq!(bounded.max_iterations, None);
    bounded.max_iterations = Some(4);
    let mut g = game();
    let source = g.create_object_from_definition(&d, A, Zone::Battlefield);
    let creature = compile(VIC);
    for _ in 0..2 {
        g.create_object_from_definition(&creature, A, Zone::Graveyard);
    }
    resolve(
        &mut g,
        StackEntry::ability(source, A, vec![ironsmith::Effect::new(bounded.clone())]),
        &mut SelectFirstDecisionMaker,
    );
    assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
    assert_eq!(g.battlefield.len(), 2);

    for lands in 0..=2 {
        let mut g = game();
        let source = g.create_object_from_definition(&d, A, Zone::Battlefield);
        let land = forest();
        for _ in 0..lands {
            g.create_object_from_definition(&land, A, Zone::Graveyard);
        }
        let entry = StackEntry::ability(source, A, vec![ironsmith::Effect::new(bounded.clone())]);
        resolve(&mut g, entry, &mut SelectFirstDecisionMaker);
        assert_eq!(g.battlefield.len(), 1 + lands);
        assert_eq!(g.exile.len(), lands);
        for &id in &g.battlefield {
            if id != source {
                assert!(g.is_tapped(id));
            }
        }
    }
}

#[test]
fn mohiam_exiles_from_both_selected_libraries_and_only_plots_nonlands() {
    let d = compile(MOHIAM);
    let mut g = game();
    let source = g.create_object_from_definition(&d, A, Zone::Battlefield);
    g.create_object_from_definition(&forest(), A, Zone::Library);
    g.create_object_from_definition(&forest(), B, Zone::Library);
    g.create_object_from_definition(&compile(VIC), C, Zone::Library);
    g.player_mut(A)
        .unwrap()
        .mana_pool
        .add(ManaSymbol::Colorless, 2);
    let mut dm = Choices {
        accept: true,
        ..Default::default()
    };
    resolve(
        &mut g,
        StackEntry::ability(source, A, trigger(&d).effects.clone()),
        &mut dm,
    );
    let mut queue = ironsmith::triggers::TriggerQueue::new();
    ironsmith::game_loop::put_triggers_on_stack_with_dm(&mut g, &mut queue, &mut dm).unwrap();
    assert_eq!(g.stack.len(), 1);
    let reflexive = g
        .stack
        .last()
        .expect("payment must generate a reflexive trigger");
    assert_eq!(
        reflexive.targets,
        vec![Target::Player(B), Target::Player(C)]
    );
    assert!(matches!(
        resolve_stack_entry_with(&mut g, &mut dm).unwrap(),
        ironsmith::ExecutionProgress::Complete(())
    ));
    assert!(g.stack.is_empty());
    assert_eq!(g.player(A).unwrap().library.len(), 1);
    assert_eq!(g.exile.len(), 2);
    assert_eq!(g.player(B).unwrap().life, 20);
    assert_eq!(g.player(C).unwrap().life, 17);
    for &id in &g.exile {
        let owner = g.object(id).unwrap().owner;
        assert_eq!(g.plotted_by(id), (owner == C).then_some(C));
    }
}

#[test]
fn evelyn_tracks_the_controller_of_the_resolving_trigger() {
    let d = compile((
        "Evelyn, the Covetous",
        r#"Mana cost: {2}{U/B}{B}{B/R}
Type: Legendary Creature — Vampire Rogue
Power/Toughness: 2/5
Flash
Whenever Evelyn or another Vampire you control enters, exile the top card of each player's library with a collection counter on it.
Once each turn, you may play a card from exile with a collection counter on it if it was exiled by an ability you controlled, and you may spend mana as though it were mana of any color to cast it."#,
    ));
    let mut g = game();
    g.create_object_from_definition(&d, A, Zone::Battlefield);
    // B now controls the source, but A still controls its pending trigger.
    let source = g.create_object_from_definition(&d, B, Zone::Battlefield);
    for owner in [A, B, C] {
        g.create_object_from_definition(&forest(), owner, Zone::Library);
    }
    resolve(
        &mut g,
        StackEntry::ability(source, A, trigger(&d).effects.clone()),
        &mut SelectFirstDecisionMaker,
    );
    assert_eq!(g.exile.len(), 3);
    for &card in &g.exile {
        assert_eq!(g.source_exiler(card), Some(A));
        let can_play = |player| {
            g.effect_store.grant_registry.card_can_play_from_zone(&g, card, Zone::Exile, player)
        };
        assert!(can_play(A));
        assert!(!can_play(B));
    }
}
