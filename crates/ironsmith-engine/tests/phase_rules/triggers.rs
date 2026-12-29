use Zone::{Battlefield, Graveyard, Stack};
use ironsmith::{
    decision::DecisionMaker,
    decisions::context::{BooleanContext, SelectObjectsContext, TargetsContext},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    game_state::StackEntry,
    triggers::TriggerEvent,
    *,
};
const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);
const C: PlayerId = PlayerId(2);
struct Yes;
impl DecisionMaker for Yes {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|x| x.legal)
            .take(c.max.unwrap_or(c.candidates.len()))
            .map(|x| x.id)
            .collect()
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        c.requirements
            .iter()
            .filter_map(|v| v.legal_targets.first().copied())
            .collect()
    }
}

fn game() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 40);
    g.set_starting_player(A);
    g.turn.active_player = A;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
    g
}

fn add(g: &mut GameState, p: PlayerId, z: Zone, name: &str, text: &str) -> ObjectId {
    let d = ironsmith_compiler_runtime::compile_to_runtime_definition(name, text, false).unwrap();
    g.create_object_from_definition(&d, p, z)
}

fn drain(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut Yes).unwrap();
}

fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Yes)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
    drain(g)
}

#[test]
fn phase_rules_first_combat_damage_per_player() {
    let mut g = game();
    let x = add(
        &mut g,
        A,
        Battlefield,
        "Raphael, Tag Team Tough",
        "Type: Legendary Creature — Turtle Ninja\nPower/Toughness: 5/5\nWhenever this creature deals combat damage to a player for the first time each turn, untap all attacking creatures. After this combat phase, there is an additional combat phase.",
    );
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    for (p, n) in [(B, 1), (C, 1), (B, 0)] {
        let e = TriggerEvent::new_with_provenance(
            events::DamageEvent::with_cause(
                x,
                events::DamageTarget::Player(p),
                5,
                true,
                events::cause::EventCause::combat_damage(x),
            ),
            Default::default(),
        );
        g.queue_trigger_event(e.provenance(), e);
        drain(&mut g);
        assert_eq!(g.stack.len(), n, "hit {p:?}");
        g.stack.clear();
    }
}

#[test]
fn phase_rules_joint_counter_placement() {
    let mut g = game();
    add(
        &mut g,
        A,
        Battlefield,
        "Invisible Woman, Sue Storm",
        "Type: Legendary Creature — Human Hero\nPower/Toughness: 2/2\nWhenever you put one or more +1/+1 counters on one or more other Heroes you control, you may create a 0/4 colorless Wall creature token with defender.",
    );
    let heroes = ["First", "Second", "Third"].map(|name| {
        add(
            &mut g,
            A,
            Battlefield,
            name,
            "Type: Creature — Human Hero\nPower/Toughness: 1/1",
        )
    });
    let spell = add(
        &mut g,
        A,
        Stack,
        "Basri's Solidarity",
        "Type: Sorcery\nPut a +1/+1 counter on each creature you control.",
    );
    g.push_to_stack(StackEntry::new(spell, A));
    resolve(&mut g);
    for x in heroes {
        assert_eq!(g.counter_count(x, CounterType::PlusOnePlusOne), 1);
    }
    assert_eq!(g.stack.len(), 1);
}

#[test]
fn phase_rules_sequential_sacrifices() {
    let mut g = game();
    // Both opponents sacrifice at each step. Chainsaw triggers once
    // per step, never once per creature or once for the whole ability.
    for player in [B, C] {
        add(
            &mut g,
            player,
            Battlefield,
            "Courser of Kruphix",
            "Type: Enchantment Creature — Centaur\nPower/Toughness: 2/4",
        );
        add(
            &mut g,
            player,
            Battlefield,
            "Grizzly Bears",
            "Type: Creature — Bear\nPower/Toughness: 2/2",
        );
    }
    add(
        &mut g,
        B,
        Battlefield,
        "Chainsaw",
        "Type: Artifact — Equipment\nWhenever one or more creatures die, put a rev counter on this Equipment.",
    );
    let spell = add(
        &mut g,
        A,
        Stack,
        "Vile Mutilator",
        "Type: Creature — Demon\nPower/Toughness: 6/5\nWhen this creature enters, each opponent sacrifices a nontoken enchantment of their choice, then sacrifices a nontoken creature of their choice.",
    );
    g.push_to_stack(StackEntry::new(spell, A));
    resolve(&mut g);
    assert_eq!(g.stack.len(), 1);
    resolve(&mut g);
    assert_eq!(g.players[1].graveyard.len(), 2);
    assert_eq!(g.players[2].graveyard.len(), 2);
    assert_eq!(g.stack.len(), 2);
}

#[test]
fn phase_rules_base_power_on_return() {
    let mut g = game();
    add(
        &mut g,
        A,
        Battlefield,
        "Soul Warden",
        "Type: Creature — Human Cleric\nPower/Toughness: 1/1\nWhenever another creature enters, you gain 1 life.",
    );
    add(
        &mut g,
        A,
        Battlefield,
        "Admiral Brass, Unsinkable",
        "Type: Legendary Creature — Human Pirate\nPower/Toughness: 3/3\nAt the beginning of combat on your turn, you may return target Pirate creature card from your graveyard to the battlefield with a finality counter on it. It has base power and toughness 4/4. It gains haste until end of turn.",
    );
    add(
        &mut g,
        A,
        Battlefield,
        "Garruk's Uprising",
        "Type: Enchantment\nWhenever a creature you control with power 4 or greater enters, draw a card.",
    );
    add(
        &mut g,
        A,
        Graveyard,
        "Fathom Fleet Firebrand",
        "Type: Creature — Human Pirate\nPower/Toughness: 2/2",
    );
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(&mut g, &mut q);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Yes).unwrap();
    assert_eq!(g.stack.len(), 1);
    resolve(&mut g);
    assert!(g.players[0].graveyard.is_empty());
    assert_eq!(g.stack.len(), 2, "both entry triggers see the Pirate");
}

#[test]
fn phase_rules_delayed_cast_player() {
    let mut g = game();
    let bear = "Type: Creature — Bear\nPower/Toughness: 2/2";
    let x = add(&mut g, A, Battlefield, "Grizzly Bears", bear);
    let eq = add(
        &mut g,
        A,
        Battlefield,
        "Nuka-Nuke Launcher",
        "Type: Artifact — Equipment\nWhenever equipped creature attacks, until the end of defending player's next turn, that player gets two rad counters whenever they cast a spell.",
    );
    assert!(g.attach_object_to_target(eq, object::AttachmentTarget::Object(x)));
    g.refresh_continuous_state().unwrap();
    g.remove_summoning_sickness(x);
    let mut co = combat_state::CombatState::default();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    combat_state::declare_attackers(
        &mut g,
        &mut co,
        vec![(x, combat_state::AttackTarget::Player(B))],
    )
    .unwrap();
    g.combat = Some(co);
    drain(&mut g);
    assert_eq!(g.stack.len(), 1);
    resolve(&mut g);
    g.next_turn();
    g.turn.active_player = B;
    g.turn.priority_player = Some(B);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.combat = None;
    let spell = add(&mut g, B, Stack, "Grizzly Bears", bear);
    g.push_to_stack(StackEntry::new(spell, B));
    let e = TriggerEvent::new_with_provenance(
        events::SpellCastEvent::from_completed_cast(spell, B, Zone::Hand, &g),
        Default::default(),
    );
    g.queue_trigger_event(e.provenance(), e);
    drain(&mut g);
    assert_eq!(g.stack.len(), 2);
    resolve(&mut g);
    assert_eq!(g.players[1].counter_count(CounterType::Rad), 2);
    assert_eq!(g.players[0].counter_count(CounterType::Rad), 0);
}
