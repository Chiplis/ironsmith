use Zone::{Battlefield, Library, Stack};
use ironsmith::{
    decision::DecisionMaker, decisions::context::*, game_loop::resolve_stack_entry_with,
    game_state::StackEntry, object::AttachmentTarget, *,
};

const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);
const C: PlayerId = PlayerId(2);

#[derive(Default)]
struct Choices {
    prompts: Vec<PlayerId>,
    recipient: Option<PlayerId>,
    aura_hosts: Vec<PlayerId>,
}
impl DecisionMaker for Choices {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.prompts.push(c.player);
        c.can_accept
    }
    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
        vec![Target::Player(self.recipient.unwrap())]
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if c.description == "Attach Aura to" {
            self.aura_hosts.push(c.player);
        }
        c.candidates
            .iter()
            .filter(|x| x.legal)
            .take(c.max.unwrap_or(c.min))
            .map(|x| x.id)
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

fn card(name: &str, text: &str) -> cards::CardDefinition {
    ironsmith_compiler_runtime::compile_to_runtime_definition(name, text, false)
        .unwrap_or_else(|e| panic!("{name} {e:?}"))
}
fn game() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.phase = Phase::FirstMain;
    g
}

#[test]
fn library_replacement_choices_follow_apnap() {
    let commander = card(
        "Isamaru, Hound of Konda",
        "Type: Legendary Creature — Dog\nPower/Toughness: 2/2",
    );
    let burial = card(
        "Hallowed Burial",
        "Type: Sorcery\nPut all creatures on the bottom of their owners' libraries.",
    );
    for (active, order) in [(A, [A, B, C]), (C, [C, A, B])] {
        let mut g = game();
        g.turn.active_player = active;
        for p in [B, C, A] {
            let id = g.create_object_from_definition(&commander, p, Battlefield);
            g.set_as_commander(id, p);
        }
        let spell = g.create_object_from_definition(&burial, active, Stack);
        g.push_to_stack(StackEntry::new(spell, active));
        let mut dm = Choices::default();
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert_eq!(dm.prompts, order);
    }
}

#[test]
fn tribute_counters_are_placed_by_the_payer() {
    let vor = card(
        "Vorinclex, Monstrous Raider",
        "Type: Legendary Creature — Phyrexian Praetor\nPower/Toughness: 6/6\nTrample, haste\nIf you would put one or more counters on a permanent or player, put twice that many of each of those kinds of counters on that permanent or player instead.\nIf an opponent would put one or more counters on a permanent or player, they put half that many of each of those kinds of counters on that permanent or player instead, rounded down.",
    );
    let fanatic = card(
        "Fanatic of Xenagos",
        "Type: Creature — Centaur Warrior\nPower/Toughness: 3/3\nTrample\nTribute 1",
    );
    let copy = card(
        "Cackling Counterpart",
        "Type: Instant\nCreate a token that's a copy of target creature you control.",
    );
    let mixed = card(
        "Tribute creature",
        "Type: Creature — Centaur Warrior\nPower/Toughness: 3/3\nThis creature enters with two +1/+1 counters on it.\nTribute 1",
    );
    for (creature, controller, expected) in [
        (&fanatic, A, 0),
        (&fanatic, B, 2),
        // The creature's controller supplies two, its opponent supplies one.
        (&mixed, A, 4),
        (&mixed, B, 3),
    ] {
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        g.create_object_from_definition(&vor, controller, Battlefield);
        let id = g.create_object_from_definition(creature, A, Battlefield);
        let spell = g.create_object_from_definition(&copy, A, Stack);
        g.push_to_stack(StackEntry::new(spell, A).with_targets(vec![Target::Object(id)]));
        let mut dm = Choices::default();
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert!(dm.prompts.contains(&B));
        assert_eq!(g.battlefield.len(), 3);
        assert_eq!(
            g.counter_count(g.battlefield[2], CounterType::PlusOnePlusOne),
            expected
        );
    }
}

#[test]
fn aura_token_uses_pre_entry_colors_for_attachment() {
    let knight = card(
        "Black Knight",
        "Type: Creature — Human Knight\nPower/Toughness: 2/2\nFirst strike, protection from white",
    );
    let bear = card(
        "Grizzly Bears",
        "Type: Creature — Bear\nPower/Toughness: 2/2",
    );
    let lattice = card(
        "Mycosynth Lattice",
        "Type: Artifact\nAll permanents are artifacts in addition to their other types.\nAll cards that aren't on the battlefield, spells, and permanents are colorless.\nPlayers may spend mana as though it were mana of any color.",
    );
    let strength = card(
        "Holy Strength",
        "Mana cost: {W}\nType: Enchantment — Aura\nEnchant creature\nEnchanted creature gets +1/+2.",
    );
    let servant = card(
        "Painter's Servant",
        "Type: Artifact Creature — Scarecrow\nPower/Toughness: 1/3\nAs this creature enters, choose a color.\nAll cards that aren't on the battlefield, spells, and permanents are the chosen color in addition to their other colors.",
    );
    let harvest = card(
        "Second Harvest",
        "Type: Instant\nFor each token you control, create a token that's a copy of that permanent.",
    );
    for lattice_first in [true, false] {
        let mut g = game();
        let k = g.create_object_from_definition(&knight, A, Battlefield);
        let b = g.create_object_from_definition(&bear, A, Battlefield);
        if lattice_first {
            g.create_token_object_from_definition(&lattice, A, Battlefield);
        }
        let aura = g.create_token_object_from_definition(&strength, A, Battlefield);
        if !lattice_first {
            g.create_token_object_from_definition(&lattice, A, Battlefield);
        }
        let p = g.create_object_from_definition(&servant, A, Battlefield);
        g.set_chosen_color(p, Color::White);
        assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(b)));
        g.refresh_continuous_state().unwrap();
        let spell = g.create_object_from_definition(&harvest, A, Stack);
        g.push_to_stack(StackEntry::new(spell, A));
        resolve_stack_entry_with(&mut g, &mut Choices::default())
            .unwrap()
            .expect_complete();
        assert_eq!(g.battlefield.len(), 7);
        assert_eq!(g.calculated_characteristics(k).unwrap().power, Some(2));
        assert_eq!(g.calculated_characteristics(b).unwrap().power, Some(4));
    }
}

#[test]
fn put_land_replacement_binds_actor_before_control_change() {
    let forest = card("Forest", "Type: Basic Land — Forest\n({T}: Add {G}.)");
    let equilibrium = card(
        "Land Equilibrium",
        "Type: Enchantment\nIf an opponent who controls at least as many lands as you do would put a land onto the battlefield, that player instead puts that land onto the battlefield then sacrifices a land of their choice.",
    );
    let dryad = card(
        "Yavimaya Dryad",
        "Type: Creature — Dryad\nPower/Toughness: 2/1\nWhen this creature enters, you may search your library for a Forest card, put it onto the battlefield under target player's control tapped, then shuffle.",
    );
    // The source's controller is not the actor of "each player puts".
    let each = card(
        "Land placement",
        "Type: Sorcery\nEach player puts a land card from their hand onto the battlefield.",
    );
    let mut g = game();
    g.create_object_from_definition(&equilibrium, A, Battlefield);
    for player in [B, C] {
        g.create_object_from_definition(&forest, player, Battlefield);
        g.create_object_from_definition(&forest, player, Zone::Hand);
    }
    let id = g.create_object_from_definition(&each, A, Stack);
    g.push_to_stack(StackEntry::new(id, A));
    resolve_stack_entry_with(&mut g, &mut Choices::default())
        .unwrap()
        .expect_complete();
    for player in [B, C] {
        assert_eq!(g.player(player).unwrap().graveyard.len(), 1);
    }
    for (actor, to) in [(B, C), (B, A), (A, B)] {
        let mut g = game();
        g.create_object_from_definition(&equilibrium, A, Battlefield);
        for p in [A, B, C] {
            g.create_object_from_definition(&forest, p, Battlefield);
        }
        g.create_object_from_definition(&forest, actor, Library);
        let id = g.create_object_from_definition(&dryad, actor, Stack);
        g.push_to_stack(StackEntry::new(id, actor));
        let mut dm = Choices {
            recipient: Some(to),
            ..Choices::default()
        };
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        let mut q = TriggerQueue::new();
        game_loop::drain_pending_trigger_events(&mut g, &mut q);
        game_loop::put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert_eq!(g.player(to).unwrap().graveyard.len(), 0);
        assert_eq!(
            g.player(actor).unwrap().graveyard.len(),
            usize::from(actor != A)
        );
        assert_eq!(
            g.battlefield
                .iter()
                .filter(|&&i| g.object(i).unwrap().name == "Forest"
                    && g.controller_of_id(i) == Some(to))
                .count(),
            2
        );
    }
}

#[test]
fn simultaneous_aura_host_choices_follow_apnap() {
    let bear = card(
        "Grizzly Bears",
        "Type: Creature — Bear\nPower/Toughness: 2/2",
    );
    let strength = card(
        "Holy Strength",
        "Type: Enchantment — Aura\nEnchant creature\nEnchanted creature gets +1/+2.",
    );
    let vaults = card(
        "Open the Vaults",
        "Type: Sorcery\nReturn all artifact and enchantment cards from all graveyards to the battlefield under their owners' control.",
    );
    for (active, order) in [(A, [A, B, C]), (C, [C, A, B])] {
        let mut g = game();
        g.turn.active_player = active;
        g.create_object_from_definition(&bear, A, Battlefield);
        for player in [B, C, A] {
            g.create_object_from_definition(&strength, player, Zone::Graveyard);
        }
        let id = g.create_object_from_definition(&vaults, active, Stack);
        g.push_to_stack(StackEntry::new(id, active));
        let mut dm = Choices::default();
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert_eq!(dm.aura_hosts, order);
    }
}
