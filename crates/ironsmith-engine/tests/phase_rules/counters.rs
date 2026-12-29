use Zone::*;
use ironsmith::{
    decision::DecisionMaker,
    decisions::context::{SelectOptionsContext, TargetsContext},
    game_loop::*,
    game_state::StackEntry,
    *,
};
const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);
const C: PlayerId = PlayerId(2);
const BEAR: &str = "Mana cost: {1}{G}\nType: Creature — Bear\nPower/Toughness: 2/2";

#[derive(Default)]
struct Choices {
    chooser: Option<PlayerId>,
    target: Option<ObjectId>,
}

impl DecisionMaker for Choices {
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        self.chooser = Some(c.player);
        c.requirements
            .iter()
            .map(|r| {
                self.target
                    .map(Target::Object)
                    .unwrap_or_else(|| r.legal_targets[0])
            })
            .collect()
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        c.options
            .iter()
            .filter(|o| o.legal)
            .take(c.min.max(1))
            .map(|o| o.index)
            .collect()
    }
}

fn game() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.phase = Phase::FirstMain;
    g
}

fn add(g: &mut GameState, p: PlayerId, z: Zone, name: &str, text: &str) -> ObjectId {
    let def = ironsmith_compiler_runtime::compile_to_runtime_definition(name, text, false).unwrap();
    g.create_object_from_definition(&def, p, z)
}

fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Choices::default())
        .unwrap()
        .expect_complete();
}

fn triggers(g: &mut GameState, target: Option<ObjectId>) {
    let mut q = TriggerQueue::new();
    drain_pending_trigger_events(g, &mut q);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Choices {
            target,
            ..Default::default()
        },
    )
    .unwrap();
}

fn upkeep(g: &mut GameState, p: PlayerId) -> Choices {
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    g.turn.active_player = p;
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    let mut dm = Choices::default();
    put_triggers_on_stack_with_dm(g, &mut q, &mut dm).unwrap();
    dm
}

#[test]
fn phase_rules_suspended_cards_in_each_mode() {
    for (mode, total) in [(0, 2), (1, 6)] {
        let mut g = game();
        let suspended = add(
            &mut g,
            B,
            Exile,
            "Vision",
            "Type: Sorcery\nSuspend 2—{1}\nYou gain 1 life.",
        );
        let ordinary = add(&mut g, A, Exile, "Bear", BEAR);
        let permanent = add(&mut g, B, Battlefield, "Bear", BEAR);
        for id in [suspended, ordinary, permanent] {
            g.object_mut(id).unwrap().add_counters(CounterType::Time, 4);
        }
        let id = add(
            &mut g,
            A,
            Stack,
            "Dust of Moments",
            "Type: Instant\nChoose one —\n• Remove two time counters from each permanent and each suspended card.\n• Put two time counters on each permanent with a time counter on it and each suspended card.",
        );
        g.refresh_continuous_state().unwrap();
        g.push_to_stack(StackEntry::new(id, A).with_chosen_modes(Some(vec![mode])));
        resolve(&mut g);
        assert_eq!(
            [permanent, ordinary, suspended].map(|id| g.counter_count(id, CounterType::Time)),
            [total, 4, total]
        );
    }
}

#[test]
fn phase_rules_attack_ban_binds_attacker_controller() {
    for activated in [false, true] {
        let mut g = game();
        g.turn.active_player = B;
        let x = add(&mut g, B, Battlefield, "Bear", BEAR);
        let y = add(&mut g, C, Battlefield, "Bear", BEAR);
        add(&mut g, B, Library, "Bear", BEAR);
        let (zone, prefix) = if activated {
            (Battlefield, "Type: Artifact\n{T}: ")
        } else {
            (Stack, "Type: Sorcery\n")
        };
        let id = add(
            &mut g,
            A,
            zone,
            "Probe",
            &format!(
                "{prefix}Target opponent draws a card. Creatures they control can't attack you this turn."
            ),
        );
        let entry = if activated {
            StackEntry::ability(id, A, g.current_activated_ability(id, 0).unwrap().effects)
                .with_ability_index(0)
        } else {
            StackEntry::new(id, A)
        };
        g.push_to_stack(entry.with_targets(vec![Target::Player(B)]));
        resolve(&mut g);
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.players[1].hand.len(), 1);
        assert!(g.can_attack_player_directly(y, A));
        assert!(g.can_attack_player_directly(x, C));
        assert!(!g.can_attack_player_directly(x, A));
    }
}

#[test]
fn phase_rules_planeswalk_vote_uses_planar_controller() {
    for caster in [A, B] {
        let mut g = game();
        let deck = (0..30)
            .map(|i| {
                (
                    CardDefinition::new(
                        CardBuilder::new(CardId::new(), format!("Plane {i}"))
                            .card_types(vec![CardType::Plane])
                            .build(),
                    ),
                    PlanarCardKind::Plane,
                )
            })
            .collect();
        g.enable_planechase_communal(deck).unwrap();
        g.reveal_starting_plane().unwrap();
        for _ in 0..5 {
            add(&mut g, A, Library, "Bear", BEAR);
        }
        let id = add(
            &mut g,
            caster,
            Stack,
            "Path of the Enigma",
            "Type: Sorcery\nTarget player draws four cards.\nWill of the Planeswalkers — Starting with you, each player votes for planeswalk or chaos. If planeswalk gets more votes, planeswalk. If chaos gets more votes or the vote is tied, chaos ensues.",
        );
        g.push_to_stack(StackEntry::new(id, caster).with_targets(vec![Target::Player(A)]));
        resolve(&mut g);
        assert_eq!(g.players[0].hand.len(), 4);
        assert_eq!(g.planeswalk_count(), Some(1));
        assert_eq!(g.planar_controller(), Some(A));
    }
}

#[test]
fn phase_rules_each_other_players_first_upkeep() {
    let mut g = game();
    add(
        &mut g,
        A,
        Command,
        "Hold the Perimeter",
        "Type: Conspiracy\nAt the beginning of each other player's first upkeep, that player creates a 1/1 red Goblin creature token with \"This token can't block.\"",
    );
    for (turn, p) in [A, B, C, A, B, C].into_iter().enumerate() {
        g.turn.turn_number = turn as u32 + 1;
        upkeep(&mut g, p);
        assert_eq!(
            g.stack.len(),
            usize::from(turn < 3 && p != A),
            "turn {turn}"
        );
        while !g.stack.is_empty() {
            resolve(&mut g);
        }
    }
}

#[test]
fn phase_rules_exiled_cards_owner_upkeep() {
    let mut g = game();
    let x = add(&mut g, B, Battlefield, "Bear", BEAR);
    let id = add(
        &mut g,
        A,
        Stack,
        "Go to Jail",
        "Type: Enchantment\nWhen Go to Jail enters, exile target creature an opponent controls until Go to Jail leaves the battlefield.\nAt the beginning of the upkeep of the exiled card's owner, that player gains 1 life.",
    );
    g.push_to_stack(StackEntry::new(id, A));
    resolve(&mut g);
    triggers(&mut g, Some(x));
    resolve(&mut g);
    assert_eq!(g.exile.len(), 1);
    for p in [C, B, A] {
        upkeep(&mut g, p);
        assert_eq!(g.stack.len(), usize::from(p == B));
        while !g.stack.is_empty() {
            resolve(&mut g);
        }
    }
    assert_eq!(g.players[1].life, 21);
    g.move_object_by_effect(g.exile[0], Hand);
    upkeep(&mut g, B);
    assert!(g.stack.is_empty());
}

#[test]
fn phase_rules_upkeep_target_of_their_choice() {
    let mut g = game();
    add(
        &mut g,
        A,
        Battlefield,
        "Ley Line",
        "Type: Enchantment\nAt the beginning of each player's upkeep, that player may put a +1/+1 counter on target creature of their choice.",
    );
    add(&mut g, B, Battlefield, "Bear", BEAR);
    add(&mut g, A, Battlefield, "Bear", BEAR);
    assert_eq!(upkeep(&mut g, B).chooser, Some(B));
}

#[test]
fn phase_rules_self_leaves_graveyard() {
    let mut g = game();
    let id = add(
        &mut g,
        A,
        Graveyard,
        "Probe",
        "Type: Creature — Spirit\nPower/Toughness: 1/1\nWhen this card leaves your graveyard, create a tapped 2/2 black Zombie creature token.",
    );
    g.move_object_by_effect(id, Battlefield);
    triggers(&mut g, None);
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.stack[0].controller, A);
    resolve(&mut g);
    assert_eq!(g.battlefield.len(), 2);
}

#[test]
fn phase_rules_perpetual_return_from_graveyard() {
    for start in [Graveyard, Battlefield] {
        let mut g = game();
        let bear = add(&mut g, A, start, "Bear", BEAR);
        let dragon = add(
            &mut g,
            A,
            Battlefield,
            "Dragon",
            "Mana cost: {5}{R}\nType: Creature — Dragon\nPower/Toughness: 5/5",
        );
        let id = add(
            &mut g,
            A,
            Stack,
            "Kami of Mourning",
            "Type: Creature\nPower/Toughness: 2/2\nWhen this creature enters, target creature you control or creature card in your graveyard perpetually gains \"Whenever a creature you control with greater mana value than this card dies, return this card from your graveyard to the battlefield tapped.\"",
        );
        g.push_to_stack(StackEntry::new(id, A));
        resolve(&mut g);
        triggers(&mut g, Some(bear));
        resolve(&mut g);
        turn::execute_cleanup_step(&mut g);
        g.turn.turn_number += 1;
        if start == Battlefield {
            g.move_object_by_effect(bear, Graveyard);
            triggers(&mut g, None);
            assert!(g.stack.is_empty());
        }
        let equal = add(&mut g, A, Battlefield, "Other", BEAR);
        g.move_object_by_effect(equal, Graveyard);
        triggers(&mut g, None);
        assert!(g.stack.is_empty(), "an equal mana value must not trigger");
        g.move_object_by_effect(dragon, Graveyard);
        triggers(&mut g, None);
        assert_eq!(g.stack.len(), 1);
        resolve(&mut g);
        assert!(
            g.battlefield
                .iter()
                .any(|id| g.object(*id).unwrap().name == "Bear" && g.is_tapped(*id))
        );
    }
}

#[test]
fn phase_rules_remove_all_named_player_counters() {
    for (holder, remaining) in [("player", 0), ("opponent", 3)] {
        let mut g = game();
        let point = CounterType::Named("point".into());
        for (p, n) in g.players.iter_mut().zip([3, 7, 0]) {
            p.other_counters.insert(point, n);
            p.poison_counters = 2;
        }
        let id = add(
            &mut g,
            A,
            Stack,
            "Probe",
            &format!("Type: Sorcery\nRemove all point counters from each {holder}."),
        );
        g.push_to_stack(StackEntry::new(id, A));
        resolve(&mut g);
        assert_eq!(
            [A, B, C].map(|p| g.player(p).unwrap().counter_count(point)),
            [remaining, 0, 0]
        );
        assert!(g.players.iter().all(|p| p.poison_counters == 2));
    }
}

#[test]
fn phase_rules_granted_departure_trigger_uses_graveyard_owner() {
    let mut g = game();
    add(
        &mut g,
        A,
        Battlefield,
        "Oglor, Devoted Assistant",
        "Type: Creature\nPower/Toughness: 2/2\nWhenever a creature card is put into your graveyard from your library or hand, it perpetually gains \"When this card leaves your graveyard, create a tapped 2/2 black Zombie creature token.\"",
    );
    let bear = add(&mut g, A, Library, "Bear", BEAR);
    let card = g.move_object_by_effect(bear, Graveyard).unwrap();
    triggers(&mut g, None);
    assert_eq!(g.stack.len(), 1, "grant trigger");
    resolve(&mut g);
    let id = add(
        &mut g,
        B,
        Stack,
        "Reanimate",
        "Type: Sorcery\nPut target creature card from a graveyard onto the battlefield under your control. You lose life equal to its mana value.",
    );
    g.push_to_stack(StackEntry::new(id, B).with_targets(vec![Target::Object(card)]));
    resolve(&mut g);
    assert!(g.battlefield.iter().any(|id| {
        g.object(*id)
            .is_some_and(|o| o.name == "Bear" && g.controller_of(o) == B)
    }));
    triggers(&mut g, None);
    assert_eq!(g.stack.len(), 1, "departure trigger");
    assert_eq!(g.stack[0].controller, A);
    resolve(&mut g);
    assert!(g.battlefield.iter().any(|id| {
        g.object(*id)
            .is_some_and(|o| o.subtypes.contains(&Subtype::Zombie) && g.controller_of(o) == A)
    }));
}
