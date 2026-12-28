//! Real cards with their printed text, played through the public API.
use ironsmith::cards::CardDefinition;
use ironsmith::decision::{DecisionMaker, GameProgress, LegalAction};
use ironsmith::decisions::context::{
    AttackersContext, BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
};
use ironsmith::decisions::spec::AttackerDeclaration;
use ironsmith::game_loop::{
    PriorityLoopState, PriorityResponse, apply_decision_context_with_dm,
    apply_priority_response_with_dm, check_and_apply_sbas_with, drain_pending_trigger_events,
    execute_turn_with, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
};
use ironsmith::game_state::{Phase, Target};
use ironsmith::triggers::TriggerQueue;
use ironsmith::{GameState, ObjectId, PlayerId, Zone};

const ALICE: PlayerId = PlayerId(0);
const BOB: PlayerId = PlayerId(1);

const FILLER: &str = "Mana cost: {9}\nType: Sorcery\nDraw a card.";
const DRAIN_POWER: &str = "Mana cost: {U}{U}\nType: Sorcery\nTarget player activates a mana ability of each land they control. Then that player loses all unspent mana and you add the mana lost this way.";
const HIGH_TIDE: &str = "Mana cost: {U}\nType: Instant\nUntil end of turn, whenever a player taps an Island for mana, that player adds an additional {U}.";
const ISLAND: &str = "Type: Basic Land — Island\n({T}: Add {U}.)";

/// Says yes, attacks with everything, and takes the preferred objects,
/// targets and options in the order they are listed here.
#[derive(Default)]
struct Player {
    objects: Vec<ObjectId>,
    targets: Vec<Target>,
    options: Vec<&'static str>,
    log: Vec<String>,
}

impl DecisionMaker for Player {
    fn decide_boolean(&mut self, _: &GameState, ctx: &BooleanContext) -> bool {
        self.log.push(format!(
            "yes/no: {} (can accept: {})",
            ctx.description, ctx.can_accept
        ));
        ctx.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, ctx: &SelectObjectsContext) -> Vec<ObjectId> {
        let legal = |id: &ObjectId| ctx.candidates.iter().any(|c| c.id == *id && c.legal);
        let mut chosen: Vec<_> = self.objects.iter().copied().filter(legal).collect();
        chosen.truncate(ctx.max.unwrap_or(usize::MAX));
        for c in ctx.candidates.iter().filter(|c| c.legal) {
            if chosen.len() < ctx.min && !chosen.contains(&c.id) {
                chosen.push(c.id);
            }
        }
        self.log
            .push(format!("objects: {} -> {}", ctx.description, chosen.len()));
        chosen
    }
    fn decide_options(&mut self, _: &GameState, ctx: &SelectOptionsContext) -> Vec<usize> {
        let mut chosen = Vec::new();
        for wanted in &self.options {
            if let Some(o) = ctx
                .options
                .iter()
                .find(|o| o.legal && o.description.contains(wanted))
            {
                chosen.push(o.index);
            }
        }
        chosen.truncate(ctx.max);
        for o in ctx.options.iter().filter(|o| o.legal) {
            if chosen.len() < ctx.min && !chosen.contains(&o.index) {
                chosen.push(o.index);
            }
        }
        self.log
            .push(format!("options: {} -> {chosen:?}", ctx.description));
        chosen
    }
    fn decide_targets(&mut self, _: &GameState, ctx: &TargetsContext) -> Vec<Target> {
        let mut out: Vec<Target> = Vec::new();
        for need in &ctx.requirements {
            let pick = self
                .targets
                .iter()
                .chain(&need.legal_targets)
                .find(|t| need.legal_targets.contains(t) && !out.contains(t));
            out.extend(pick.copied());
        }
        self.log
            .push(format!("targets: {} -> {out:?}", ctx.context));
        out
    }
    fn decide_attackers(
        &mut self,
        _: &GameState,
        ctx: &AttackersContext,
    ) -> Vec<AttackerDeclaration> {
        ctx.attacker_options
            .iter()
            .filter_map(|o| {
                Some(AttackerDeclaration {
                    creature: o.creature,
                    target: o.valid_targets.first()?.clone(),
                })
            })
            .collect()
    }
}

fn game() -> GameState {
    let mut g = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    g.turn.active_player = ALICE;
    g.turn.priority_player = Some(ALICE);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}

fn card(name: &str, text: &str) -> CardDefinition {
    ironsmith_compiler_runtime::compile_to_runtime_definition(name, text, false)
        .unwrap_or_else(|e| panic!("{name} must compile: {e:?}"))
}

fn put(g: &mut GameState, name: &str, text: &str, owner: PlayerId, zone: Zone) -> ObjectId {
    g.create_object_from_definition(&card(name, text), owner, zone)
}

fn mana(g: &mut GameState, symbols: &str) {
    use ironsmith::ManaSymbol::*;
    for c in symbols.chars() {
        let symbol = match c {
            'W' => White,
            'U' => Blue,
            'B' => Black,
            'R' => Red,
            'G' => Green,
            _ => Colorless,
        };
        g.player_mut(ALICE).unwrap().mana_pool.add(symbol, 1);
    }
}

/// Announce and pay for a spell from hand. It stays on the stack.
fn announce(g: &mut GameState, spell: ObjectId, dm: &mut Player) {
    g.turn.priority_player = Some(ALICE);
    let action = ironsmith::compute_legal_actions(g, ALICE)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a, LegalAction::CastSpell { spell_id, .. } if *spell_id == spell))
        .expect("the engine offers the spell");
    let (mut queue, mut state) = (TriggerQueue::new(), PriorityLoopState::new(2));
    let before = g.stack.len();
    let mut progress = apply_priority_response_with_dm(
        g,
        &mut queue,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        dm,
    )
    .expect("start casting");
    for _ in 0..40 {
        if g.stack.len() > before && !state.has_pending_action() {
            return;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            break;
        };
        progress = apply_decision_context_with_dm(g, &mut queue, &mut state, &ctx, dm)
            .unwrap_or_else(|e| panic!("casting stopped: {e:?}\nanswers: {:#?}", dm.log));
    }
    panic!("the spell never reached the stack; answers: {:#?}", dm.log);
}

/// Resolve the stack with all triggers and state-based actions.
fn settle(g: &mut GameState, dm: &mut Player) {
    for _ in 0..40 {
        let mut queue = TriggerQueue::new();
        check_and_apply_sbas_with(g, &mut queue, dm).unwrap();
        drain_pending_trigger_events(g, &mut queue);
        put_triggers_on_stack_with_dm(g, &mut queue, dm).unwrap();
        if g.stack.is_empty() {
            return;
        }
        resolve_stack_entry_with(g, dm)
            .unwrap_or_else(|e| panic!("resolution failed: {e:?}\nanswers: {:#?}", dm.log))
            .expect_complete();
    }
    panic!("the stack never emptied");
}

fn on_battlefield(g: &GameState, name: &str) -> bool {
    g.battlefield
        .iter()
        .any(|id| g.object(*id).is_some_and(|o| o.name == name))
}

fn library(g: &mut GameState, owner: PlayerId, cards: usize) {
    for i in 0..cards {
        put(
            g,
            &format!("Library card {i}"),
            FILLER,
            owner,
            Zone::Library,
        );
    }
}

#[test]
fn high_tide_mana_pays_for_the_next_spell() {
    let mut g = game();
    let mut dm = Player::default();
    library(&mut g, ALICE, 5);
    put(&mut g, "Island", ISLAND, ALICE, Zone::Battlefield);
    let tide = put(&mut g, "High Tide", HIGH_TIDE, ALICE, Zone::Hand);
    let twice = put(
        &mut g,
        "Think Twice",
        "Mana cost: {1}{U}\nType: Instant\nDraw a card.\nFlashback {2}{U}",
        ALICE,
        Zone::Hand,
    );
    mana(&mut g, "U");
    announce(&mut g, tide, &mut dm);
    settle(&mut g, &mut dm);
    // One untapped Island is worth {U}{U} now, exactly the cost of Think Twice.
    announce(&mut g, twice, &mut dm);
    settle(&mut g, &mut dm);
    assert_eq!(
        g.player(ALICE).unwrap().hand.len(),
        1,
        "Think Twice draws a card; answers: {:#?}",
        dm.log
    );
}

fn kolaghans_command(options: Vec<&'static str>) {
    let mut g = game();
    let bear = put(
        &mut g,
        "Bear",
        "Mana cost: {1}{G}\nType: Creature — Bear\nPower/Toughness: 2/2",
        BOB,
        Zone::Battlefield,
    );
    let relic = put(
        &mut g,
        "Relic",
        "Mana cost: {2}\nType: Artifact",
        BOB,
        Zone::Battlefield,
    );
    let spell = put(
        &mut g,
        "Kolaghan's Command",
        "Mana cost: {1}{B}{R}\nType: Instant\nChoose two —\n• Return target creature card from your graveyard to your hand.\n• Target player discards a card.\n• Destroy target artifact.\n• Kolaghan's Command deals 2 damage to any target.",
        ALICE,
        Zone::Hand,
    );
    mana(&mut g, "CBR");
    let mut dm = Player {
        options,
        targets: vec![Target::Object(bear), Target::Object(relic)],
        ..Default::default()
    };
    announce(&mut g, spell, &mut dm);
    settle(&mut g, &mut dm);
    assert!(
        !on_battlefield(&g, "Relic"),
        "the artifact is destroyed; answers: {:#?}",
        dm.log
    );
    assert!(
        !on_battlefield(&g, "Bear"),
        "the 2/2 dies to 2 damage; answers: {:#?}",
        dm.log
    );
}

#[test]
fn kolaghans_command_modes_in_printed_order() {
    kolaghans_command(vec!["Destroy target artifact", "2 damage"]);
}

#[test]
fn kolaghans_command_modes_picked_the_other_way_round() {
    kolaghans_command(vec!["2 damage", "Destroy target artifact"]);
}

#[test]
fn volatile_stormdrake_asks_for_the_stolen_creatures_mana_value() {
    let mut g = game();
    let giant = put(
        &mut g,
        "Six Drop",
        "Mana cost: {4}{G}{G}\nType: Creature — Giant\nPower/Toughness: 6/6",
        BOB,
        Zone::Battlefield,
    );
    let drake = put(
        &mut g,
        "Volatile Stormdrake",
        "Mana cost: {1}{U}\nType: Creature — Drake\nPower/Toughness: 3/2\nFlying, hexproof from activated and triggered abilities\nWhen this creature enters, exchange control of this creature and target creature an opponent controls. If you do, you get {E}{E}{E}{E}, then sacrifice that creature unless you pay an amount of {E} equal to its mana value.",
        ALICE,
        Zone::Hand,
    );
    mana(&mut g, "CU");
    let mut dm = Player {
        targets: vec![Target::Object(giant)],
        ..Default::default()
    };
    announce(&mut g, drake, &mut dm);
    settle(&mut g, &mut dm);
    // Alice has four energy and would need six.
    assert!(
        !on_battlefield(&g, "Six Drop"),
        "four energy cannot pay for mana value 6; answers: {:#?}",
        dm.log
    );
    assert!(on_battlefield(&g, "Volatile Stormdrake"));
}

#[test]
fn compulsive_research_accepts_one_land() {
    let mut g = game();
    library(&mut g, BOB, 5);
    put(&mut g, "Spell", FILLER, BOB, Zone::Hand);
    let land = put(&mut g, "Island", ISLAND, BOB, Zone::Hand);
    let spell = put(
        &mut g,
        "Compulsive Research",
        "Mana cost: {2}{U}\nType: Sorcery\nTarget player draws three cards. Then that player discards two cards unless they discard a land card.",
        ALICE,
        Zone::Hand,
    );
    mana(&mut g, "CCU");
    let mut dm = Player {
        objects: vec![land],
        targets: vec![Target::Player(BOB)],
        ..Default::default()
    };
    announce(&mut g, spell, &mut dm);
    settle(&mut g, &mut dm);
    assert_eq!(
        g.player(BOB).unwrap().graveyard.len(),
        1,
        "the land alone is enough; answers: {:#?}",
        dm.log
    );
}

/// Play whole turns until the given number of Alice's turns is over, and
/// return Bob's life after each of them.
fn alices_turns(g: &mut GameState, dm: &mut Player, count: usize) -> Vec<i32> {
    let mut life = Vec::new();
    while life.len() < count {
        let active = g.turn.active_player;
        let mut combat = Default::default();
        execute_turn_with(g, &mut combat, &mut TriggerQueue::new(), dm)
            .unwrap_or_else(|e| panic!("turn failed: {e:?}\nanswers: {:#?}", dm.log))
            .expect_complete();
        if active == ALICE {
            life.push(g.player(BOB).unwrap().life);
        }
        if g.turn.active_player == active {
            g.next_turn();
        }
    }
    life
}

fn put_hellkite(g: &mut GameState) {
    put(
        g,
        "Territorial Hellkite",
        "Mana cost: {2}{R}{R}\nType: Creature — Dragon\nPower/Toughness: 6/5\nFlying, haste\nAt the beginning of combat on your turn, choose an opponent at random that this creature didn't attack during your last combat. This creature attacks that player this combat if able. If you can't choose an opponent this way, tap this creature.",
        ALICE,
        Zone::Battlefield,
    );
}

#[test]
fn territorial_hellkite_defaults_to_the_required_opponent_in_multiplayer() {
    let carol = PlayerId(2);
    let mut g = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20);
    g.turn.active_player = ALICE;
    g.turn.priority_player = Some(ALICE);
    for player in [ALICE, BOB, carol] {
        library(&mut g, player, 10);
    }
    put_hellkite(&mut g);
    // Player uses the first offered defender, just like the UI. Either
    // opponent can be chosen first, but the next combat must hit the other.
    alices_turns(&mut g, &mut Player::default(), 2);
    assert_eq!(g.player(BOB).unwrap().life, 14);
    assert_eq!(g.player(carol).unwrap().life, 14);
}

#[test]
fn territorial_hellkite_rests_after_an_attack() {
    let mut g = game();
    let mut dm = Player::default();
    library(&mut g, ALICE, 20);
    library(&mut g, BOB, 20);
    put_hellkite(&mut g);
    // Two players: attack, then nobody is left to choose, then attack again.
    assert_eq!(
        alices_turns(&mut g, &mut dm, 3),
        [14, 14, 8],
        "Bob's life after each of Alice's turns; answers: {:#?}",
        dm.log
    );
}

#[test]
fn eshki_sees_the_dragon_cast_by_breaching_dragonstorm() {
    let mut g = game();
    let mut dm = Player::default();
    let lands = |g: &mut GameState| {
        for _ in 0..4 {
            put(g, "Island", ISLAND, ALICE, Zone::Library);
        }
    };
    lands(&mut g);
    put(
        &mut g,
        "Four Power Dragon",
        "Mana cost: {4}{R}\nType: Creature — Dragon\nPower/Toughness: 4/4",
        ALICE,
        Zone::Library,
    );
    lands(&mut g);
    put(
        &mut g,
        "Eshki, Temur's Roar",
        "Mana cost: {G}{U}{R}\nType: Legendary Creature — Human Warrior\nPower/Toughness: 2/2\nWhenever you cast a creature spell, put a +1/+1 counter on Eshki. If that spell's power is 4 or greater, draw a card. If that spell's power is 6 or greater, Eshki deals damage equal to Eshki's power to each opponent.",
        ALICE,
        Zone::Battlefield,
    );
    let storm = put(
        &mut g,
        "Breaching Dragonstorm",
        "Mana cost: {4}{R}\nType: Enchantment\nWhen this enchantment enters, exile cards from the top of your library until you exile a nonland card. You may cast it without paying its mana cost if that spell's mana value is 8 or less. If you don't, put that card into your hand.\nWhen a Dragon you control enters, return this enchantment to its owner's hand.",
        ALICE,
        Zone::Hand,
    );
    mana(&mut g, "CCCCR");
    announce(&mut g, storm, &mut dm);
    settle(&mut g, &mut dm);
    assert!(
        on_battlefield(&g, "Four Power Dragon"),
        "the Dragon was cast; answers: {:#?}",
        dm.log
    );
    let drawn = g
        .player(ALICE)
        .unwrap()
        .hand
        .iter()
        .filter(|id| g.object(**id).unwrap().name == "Island")
        .count();
    assert_eq!(
        drawn, 1,
        "Eshki draws a card for a spell with power 4; answers: {:#?}",
        dm.log
    );
}

#[test]
fn forgotten_creation_draws_as_many_as_were_discarded() {
    forgotten_creation_draw_count(false);
}

#[test]
fn forgotten_creation_counts_each_discard_once_when_exiled_instead() {
    forgotten_creation_draw_count(true);
}

fn forgotten_creation_draw_count(exile_instead: bool) {
    let mut g = game();
    let mut dm = Player::default();
    library(&mut g, ALICE, 30);
    library(&mut g, BOB, 30);
    if exile_instead {
        put(
            &mut g,
            "Rest in Peace",
            "Mana cost: {1}{W}\nType: Enchantment\nWhen this enchantment enters, exile all graveyards.\nIf a card or token would be put into a graveyard from anywhere, exile it instead.",
            ALICE,
            Zone::Battlefield,
        );
    }
    for _ in 0..4 {
        put(&mut g, "Held", FILLER, ALICE, Zone::Hand);
    }
    put(
        &mut g,
        "Forgotten Creation",
        "Mana cost: {3}{U}\nType: Creature — Zombie Horror\nPower/Toughness: 3/3\nSkulk\nAt the beginning of your upkeep, you may discard all the cards in your hand. If you do, draw that many cards.",
        ALICE,
        Zone::Battlefield,
    );
    g.turn.turn_number = 3;
    let before = g.player(ALICE).unwrap().library.len();
    alices_turns(&mut g, &mut dm, 1);
    if exile_instead {
        assert_eq!(g.exile.len(), 4);
        assert!(g.player(ALICE).unwrap().graveyard.is_empty());
    }
    // Four for the four discarded cards and one for the turn.
    assert_eq!(
        before - g.player(ALICE).unwrap().library.len(),
        5,
        "answers: {:#?}",
        dm.log
    );
}

#[test]
fn drain_power_transfers_high_tide_mana_before_resolution_finishes() {
    let mut g = game();
    let island = put(&mut g, "Island", ISLAND, BOB, Zone::Battlefield);
    let tide = put(&mut g, "High Tide", HIGH_TIDE, ALICE, Zone::Hand);
    let drain = put(&mut g, "Drain Power", DRAIN_POWER, ALICE, Zone::Hand);
    mana(&mut g, "UUU");
    let mut dm = Player {
        targets: vec![Target::Player(BOB)],
        ..Default::default()
    };
    announce(&mut g, tide, &mut dm);
    settle(&mut g, &mut dm);
    announce(&mut g, drain, &mut dm);
    settle(&mut g, &mut dm);
    assert!(g.is_tapped(island));
    assert_eq!(g.player(ALICE).unwrap().mana_pool.blue, 2);
    assert_eq!(g.player(BOB).unwrap().mana_pool.total(), 0);
}

#[test]
fn drain_power_leaves_ordinary_tap_triggers_for_the_stack() {
    let mut g = game();
    put(&mut g, "Island", ISLAND, BOB, Zone::Battlefield);
    put(&mut g, "Island", ISLAND, BOB, Zone::Battlefield);
    put(
        &mut g,
        "Manabarbs",
        "Mana cost: {3}{R}\nType: Enchantment\nWhenever a player taps a land for mana, Manabarbs deals 1 damage to that player.",
        ALICE,
        Zone::Battlefield,
    );
    let drain = put(&mut g, "Drain Power", DRAIN_POWER, ALICE, Zone::Hand);
    mana(&mut g, "UU");
    let mut dm = Player {
        targets: vec![Target::Player(BOB)],
        ..Default::default()
    };
    announce(&mut g, drain, &mut dm);
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    assert_eq!(g.player(ALICE).unwrap().mana_pool.blue, 2);
    assert_eq!(g.player(BOB).unwrap().life, 20);
    settle(&mut g, &mut dm);
    assert_eq!(g.player(BOB).unwrap().life, 18);
}
