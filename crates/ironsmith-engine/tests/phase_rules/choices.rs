use ironsmith::{
    decision::DecisionMaker,
    decisions::context::{BooleanContext, SelectObjectsContext, SelectOptionsContext},
    game_loop::resolve_stack_entry_with,
    game_state::StackEntry,
    *,
};

const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);
const C: PlayerId = PlayerId(2);
fn game() -> GameState {
    let mut g = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20);
    g.turn.active_player = A;
    g
}
fn add(g: &mut GameState, name: &str, text: &str, player: PlayerId, zone: Zone) -> ObjectId {
    let d = ironsmith_compiler_runtime::compile_to_runtime_definition(name, text, false).unwrap();
    g.create_object_from_definition(&d, player, zone)
}
fn forest(g: &mut GameState, p: PlayerId, z: Zone) -> ObjectId {
    add(
        g,
        "Forest",
        "Type: Basic Land — Forest\n({T}: Add {G}.)",
        p,
        z,
    )
}
#[derive(Default)]
struct Poll {
    decline: Option<PlayerId>,
    offers: Vec<(PlayerId, String, usize)>,
    selections: Vec<(PlayerId, usize)>,
}
fn graves(g: &GameState) -> usize {
    g.players.iter().map(|p| p.graveyard.len()).sum()
}
impl DecisionMaker for Poll {
    fn decide_targets(
        &mut self,
        _: &GameState,
        c: &decisions::context::TargetsContext,
    ) -> Vec<Target> {
        c.requirements
            .iter()
            .flat_map(|r| r.legal_targets.iter().take(r.min_targets.max(1)).cloned())
            .collect()
    }
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        self.offers
            .push((c.player, c.description.clone(), graves(g)));
        c.can_accept && self.decline != Some(c.player)
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        c.options
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.index)
            .take(c.min.max(1))
            .collect()
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.selections.push((c.player, graves(g)));
        c.candidates
            .iter()
            .filter(|x| x.legal)
            .take(c.max.unwrap_or(100))
            .map(|x| x.id)
            .collect()
    }
}
fn cast(g: &mut GameState, text: &str, d: &mut Poll) {
    let id = add(g, "Choice", text, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_x(1));
    resolve_stack_entry_with(g, d).unwrap().expect_complete();
}
fn attack(g: &mut GameState, x: ObjectId, d: &mut Poll) {
    g.remove_summoning_sickness(x);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut q = TriggerQueue::new();
    apply_attacker_declarations(
        g,
        &mut CombatState::default(),
        &mut q,
        &[AttackerDeclaration {
            creature: x,
            target: AttackTarget::Player(B),
        }],
    )
    .unwrap();
    game_loop::put_triggers_on_stack_with_dm(g, &mut q, d).unwrap();
    resolve_stack_entry_with(g, d).unwrap().expect_complete();
}
#[test]
fn phase_rules_repeat_trigger_controller() {
    let mut g = game();
    let mut d = Poll::default();
    add(
        &mut g,
        "Bear",
        "Type: Creature — Bear\nPower/Toughness: 2/2",
        A,
        Zone::Battlefield,
    );
    let id = add(
        &mut g,
        "Delina, Wild Mage",
        r#"Type: Legendary Creature — Elf Shaman
Power/Toughness: 3/2
Whenever Delina attacks, choose target creature you control, then roll a d20.
1—14 | Create a tapped and attacking token that's a copy of that creature, except it's not legendary and it has "At end of combat, exile this token."
15—20 | Create one of those tokens. You may roll again."#,
        A,
        Zone::Battlefield,
    );
    g.force_next_die_roll(15);
    g.force_next_die_roll(11);
    d.decline = Some(B);
    attack(&mut g, id, &mut d);
    assert_eq!(d.offers[0].0, A);
    assert_eq!(g.turn_store.turn_history.completed_die_roll_count(A), 2);
}

#[test]
fn phase_rules_opponent_who_declined() {
    let mut g = game();
    for p in [A, B, C] {
        forest(&mut g, p, Zone::Hand);
        forest(&mut g, p, Zone::Library);
    }
    let mut d = Poll {
        decline: Some(B),
        ..Default::default()
    };
    cast(
        &mut g,
        "Type: Sorcery\nEach player may put a land card from their hand onto the battlefield, then each opponent who didn't draws a card.",
        &mut d,
    );
    assert_eq!(
        g.players.iter().map(|p| p.hand.len()).collect::<Vec<_>>(),
        [0, 2, 0]
    );
}
#[test]
fn phase_rules_opponent_who_lost_life() {
    let mut g = game();
    for p in [A, B, C] {
        add(
            &mut g,
            "Bear",
            "Type: Creature — Bear\nPower/Toughness: 2/2",
            p,
            Zone::Battlefield,
        );
    }
    let loss = add(
        &mut g,
        "Loss",
        "Type: Sorcery\nTarget player loses 1 life.",
        A,
        Zone::Stack,
    );
    g.push_to_stack(StackEntry::new(loss, A).with_targets(vec![Target::Player(B)]));
    resolve_stack_entry_with(&mut g, &mut Poll::default())
        .unwrap()
        .expect_complete();
    assert!(g.turn_store.turn_history.player_lost_life_this_turn(B));
    cast(
        &mut g,
        "Type: Sorcery\nEach opponent who lost life this turn sacrifices a creature with the greatest power among creatures they control.",
        &mut Poll::default(),
    );
    assert_eq!(
        g.players
            .iter()
            .map(|p| p.graveyard.len())
            .collect::<Vec<_>>(),
        [2, 1, 0]
    );
}
#[test]
fn phase_rules_other_player_search_once() {
    let mut g = game();
    for p in [A, B, C] {
        for _ in 0..4 {
            forest(&mut g, p, Zone::Library);
        }
        forest(&mut g, p, Zone::Battlefield);
    }
    let id = add(
        &mut g,
        "Attacker",
        "Type: Creature\nPower/Toughness: 2/2\nWhenever this creature attacks, each other player searches their library for a card, reveals it, and puts it into their hand. Then you search your library for two cards and put them into your hand. Each player shuffles.",
        A,
        Zone::Battlefield,
    );
    let mut d = Poll::default();
    attack(&mut g, id, &mut d);
    assert_eq!(
        g.players.iter().map(|p| p.hand.len()).collect::<Vec<_>>(),
        [2, 1, 1],
        "{:?}",
        d.selections
    );
}
#[test]
fn phase_rules_opponent_poll_before_payment() {
    let mut g = game();
    for p in [B, C] {
        for _ in 0..2 {
            forest(&mut g, p, Zone::Hand);
            add(
                &mut g,
                "Bear",
                "Type: Creature — Bear\nPower/Toughness: 2/2",
                p,
                Zone::Battlefield,
            );
        }
    }
    let mut d = Poll::default();
    cast(
        &mut g,
        "Mana cost: {X}{B}{B}\nType: Sorcery\nRepeat the following process X times. Each opponent loses 3 life unless that player sacrifices a nonland permanent of their choice or discards a card.",
        &mut d,
    );
    assert_eq!(d.selections, [(B, 0), (C, 0)]);
    assert_eq!(g.battlefield.len(), 2);
    assert!(d.offers[1].1.contains("Bear"), "{:?}", d.offers);
}
#[test]
fn phase_rules_joint_attack_choice() {
    let mut g = game();
    let id = add(
        &mut g,
        "Attacker",
        "Type: Creature\nPower/Toughness: 2/2\nWhenever this creature attacks, you and defending player each discard a card or sacrifice a permanent. You draw a card for each land card put into a graveyard this way.",
        A,
        Zone::Battlefield,
    );
    for p in [A, B, C] {
        for _ in 0..2 {
            forest(&mut g, p, Zone::Hand);
            forest(&mut g, p, Zone::Battlefield);
            forest(&mut g, p, Zone::Library);
        }
    }
    let mut d = Poll::default();
    attack(&mut g, id, &mut d);
    assert_eq!(d.selections, [(A, 0), (B, 0)]);
    // The attacker sacrificed the creature and the defender discarded
    // a land. Both results feed the same follow-up draw instruction.
    assert_eq!(g.players[0].hand.len(), 3);
    assert_eq!(g.players[1].hand.len(), 1);
    assert_eq!(
        g.players
            .iter()
            .map(|p| p.graveyard.len())
            .collect::<Vec<_>>(),
        [1, 1, 0]
    );
}

#[test]
fn phase_rules_other_opponents_exclude_target() {
    let mut g = game();
    for p in [A, B, C] {
        for _ in 0..2 {
            forest(&mut g, p, Zone::Hand);
        }
    }
    let id = add(
        &mut g,
        "Shared Decision",
        "Type: Sorcery\nTarget opponent loses 1 life. Each of your other opponents discards two cards.",
        A,
        Zone::Stack,
    );
    g.push_to_stack(StackEntry::new(id, A).with_targets(vec![Target::Player(B)]));
    resolve_stack_entry_with(&mut g, &mut Poll::default())
        .unwrap()
        .expect_complete();
    assert_eq!(
        g.players.iter().map(|p| p.hand.len()).collect::<Vec<_>>(),
        [2, 2, 0]
    );
}

#[test]
fn phase_rules_searched_opponent_chooses_revealed_subset() {
    let mut g = game();
    for name in ["Forest", "Island", "Plains", "Swamp"] {
        add(
            &mut g,
            name,
            &format!("Type: Basic Land — {name}"),
            B,
            Zone::Library,
        );
    }
    let id = add(
        &mut g,
        "Partition",
        "Type: Instant\nSearch target opponent's library for four cards with different names and reveal them. That player chooses two of those cards. Put the chosen cards into that player's graveyard and the rest into your hand. Then that player shuffles.",
        A,
        Zone::Stack,
    );
    g.push_to_stack(StackEntry::new(id, A).with_targets(vec![Target::Player(B)]));
    let mut d = Poll::default();
    resolve_stack_entry_with(&mut g, &mut d)
        .unwrap()
        .expect_complete();
    assert_eq!(d.selections, [(A, 0), (B, 0)]);
    assert_eq!(g.players[1].graveyard.len(), 2);
    assert!(g.players[1].library.is_empty());
}

#[test]
fn phase_rules_discard_poll_keeps_private_choices_hidden() {
    let mut g = game();
    for p in [B, C] {
        for _ in 0..2 {
            forest(&mut g, p, Zone::Hand);
        }
    }
    let mut d = Poll::default();
    cast(
        &mut g,
        "Type: Sorcery\nEach opponent loses 4 life unless that player sacrifices a nonland permanent of their choice or discards a card.",
        &mut d,
    );
    assert_eq!(d.selections, [(B, 0), (C, 0)]);
    assert_eq!(
        g.players.iter().map(|p| p.hand.len()).collect::<Vec<_>>(),
        [0, 1, 1]
    );
    let prompt = &d.offers[1].1;
    assert!(
        prompt.contains("Bob") && !prompt.contains("Forest"),
        "{prompt}"
    );
}
