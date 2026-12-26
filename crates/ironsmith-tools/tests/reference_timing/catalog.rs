//! Gameplay checks for the catalog review. Start at the relevant event or
//! stack entry so unrelated casting choices cannot satisfy an assertion.
use ironsmith::card::CardBuilder;
use ironsmith::combat_state::{AttackTarget, AttackerInfo, CombatState};
use ironsmith::decision::{DecisionMaker, SelectFirstDecisionMaker};
use ironsmith::decisions::context::{BooleanContext, SelectObjectsContext, TargetsContext};
use ironsmith::events::combat::{AttackEventTarget, CreatureAttackedEvent};
use ironsmith::events::{
    BeginningOfCombatEvent, BeginningOfEndStepEvent, BeginningOfUpkeepEvent, DamageEvent,
    DamageTarget, cause::EventCause,
};
use ironsmith::game_loop::{
    drain_pending_trigger_events, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
};
use ironsmith::game_state::{StackEntry, Target};
use ironsmith::mana::ManaSymbol;
use ironsmith::object::CounterType;
use ironsmith::static_abilities::StaticAbilityId as Keyword;
use ironsmith::triggers::{TriggerEvent, TriggerQueue, check_delayed_triggers, check_triggers};
use ironsmith::{
    AbilityKind, CardDefinition, CardId, CardType, GameState, ObjectId, Phase, PlayerId,
    PowerToughness, Step, Zone,
};
const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);
const FIELD: Zone = Zone::Battlefield;

struct Choices {
    yes: bool,
    pick: Option<ObjectId>,
}
impl DecisionMaker for Choices {
    fn answers_player_choices(&self) -> bool {
        false
    }
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.yes
    }
    fn decide_targets(&mut self, _g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(id) = self.pick {
            assert!(
                c.requirements
                    .iter()
                    .any(|r| r.legal_targets.contains(&Target::Object(id))),
                "illegal choice {id:?}"
            );
            vec![Target::Object(id)]
        } else {
            vec![]
        }
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(id) = self.pick
            && c.candidates.iter().any(|o| o.id == id && o.legal)
        {
            return vec![id];
        }
        SelectFirstDecisionMaker.decide_objects(g, c)
    }
}

fn game() -> GameState {
    let mut g = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    g.turn.active_player = A;
    g.turn.phase = Phase::FirstMain;
    g.turn.turn_number = 3;
    g.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Red, 10);
    g
}

fn creature(g: &mut GameState, p: PlayerId, z: Zone) -> ObjectId {
    let card = CardBuilder::new(CardId::new(), "Visitor")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 7))
        .build();
    g.create_object_from_card(&card, p, z)
}

fn artifact(g: &mut GameState) -> ObjectId {
    let card = CardBuilder::new(CardId::new(), "Relic")
        .card_types(vec![CardType::Artifact])
        .build();
    g.create_object_from_card(&card, A, FIELD)
}
#[track_caller]
fn resolve(g: &mut GameState, yes: bool, pick: Option<ObjectId>) {
    assert!(!g.stack.is_empty());
    resolve_stack_entry_with(g, &mut Choices { yes, pick })
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
#[track_caller]
fn trigger(g: &mut GameState, event: Option<TriggerEvent>, yes: bool, pick: Option<ObjectId>) {
    let mut q = TriggerQueue::new();
    if let Some(event) = event {
        for e in check_triggers(g, &event) {
            q.add(e)
        }
        for e in check_delayed_triggers(g, &event) {
            q.add(e)
        }
    } else {
        drain_pending_trigger_events(g, &mut q)
    }
    put_triggers_on_stack_with_dm(g, &mut q, &mut Choices { yes, pick }).unwrap();
    assert_eq!(g.stack.len(), 1);
    resolve(g, yes, pick)
}

fn spell(g: &mut GameState, d: &CardDefinition, ids: &[ObjectId]) {
    let id = g.create_object_from_definition(d, A, Zone::Stack);
    g.push_to_stack(
        StackEntry::new(id, A).with_targets(ids.iter().copied().map(Target::Object).collect()),
    );
    resolve(g, false, None);
}

fn activate(g: &mut GameState, d: &CardDefinition, target: Option<ObjectId>) -> ObjectId {
    let id = g.create_object_from_definition(d, A, FIELD);
    let effects = d
        .abilities
        .iter()
        .find_map(|a| {
            if let AbilityKind::Activated(ab) = &a.kind {
                Some(ab.effects.clone())
            } else {
                None
            }
        })
        .unwrap();
    g.push_to_stack(
        StackEntry::ability(id, A, effects)
            .with_targets(target.into_iter().map(Target::Object).collect()),
    );
    resolve(g, true, target);
    id
}

fn attack(g: &mut GameState, id: ObjectId) -> TriggerEvent {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.combat = Some(CombatState {
        attackers: vec![AttackerInfo {
            creature: id,
            target: AttackTarget::Player(B),
        }],
        ..Default::default()
    });
    g.mark_creature_attacked_this_turn(id);
    TriggerEvent::new(
        CreatureAttackedEvent::new(id, AttackEventTarget::Player(B)),
        Default::default(),
    )
}

fn combat(g: &mut GameState) -> TriggerEvent {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    TriggerEvent::new(BeginningOfCombatEvent::new(A), Default::default())
}

fn end(g: &mut GameState) {
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::End);
    trigger(
        g,
        Some(TriggerEvent::new(
            BeginningOfEndStepEvent::new(A),
            Default::default(),
        )),
        true,
        None,
    );
}

fn damage(source: ObjectId, combat: bool) -> TriggerEvent {
    TriggerEvent::new(
        DamageEvent::with_cause(
            source,
            DamageTarget::Player(B),
            2,
            combat,
            EventCause::effect(),
        ),
        Default::default(),
    )
}

#[test]
fn wolf_strike_deals_base_damage_by_day_and_boosted_damage_at_night() {
    let d = ironsmith_tools::parse_card_definition_with_runtime_builder(
        "Wolf Strike",
        r#"Mana cost: {2}{G}
Type: Instant
First printed set: Innistrad: Crimson Vow
Target creature you control gets +2/+0 until end of turn if it's night. Then it deals damage equal to its power to target creature you don't control."#,
        false,
    ).unwrap();
    for day in [true, false] {
        let mut g = game();
        g.set_daytime(day);
        let ally = creature(&mut g, A, FIELD);
        let enemy = creature(&mut g, B, FIELD);
        spell(&mut g, &d, &[ally, enemy]);
        assert_eq!(g.damage_on(enemy), if day { 3 } else { 5 });
        assert_eq!(g.damage_on(ally), 0);
    }
}

#[test]
fn balduvian_atrocity_grants_haste_and_sacrifices_the_returned_creature() {
    let d = ironsmith_tools::parse_card_definition_with_runtime_builder(
        "Balduvian Atrocity",
        r#"Mana cost: {2}{B}
Type: Creature — Phyrexian Berserker
First printed set: Dominaria United
Power/Toughness: 2/3
Kicker {R} (You may pay an additional {R} as you cast this spell.)
Menace
When this creature enters, if it was kicked, return target creature card with mana value 3 or less from your graveyard to the battlefield. It gains haste. Sacrifice it at the beginning of the next end step."#,
        false,
    ).unwrap();
    let mut g = game();
    let card = creature(&mut g, A, Zone::Graveyard);
    let stable = g.object(card).unwrap().stable_id;
    let id = g.create_object_from_definition(&d, A, Zone::Stack);
    let obj = g.object_mut(id).unwrap();
    obj.optional_costs_paid = ironsmith::cost::OptionalCostsPaid::from_costs(&obj.optional_costs);
    obj.optional_costs_paid.mark_label_paid("Kicker");
    let id = g.move_object_by_effect(id, FIELD).unwrap();
    assert!(g.object(id).unwrap().optional_costs_paid.was_kicked());
    trigger(&mut g, None, true, Some(card));
    let returned = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(returned).unwrap().zone, FIELD);
    assert!(g.object_has_static_ability_id(returned, Keyword::Haste));
    assert!(!g.object_has_static_ability_id(id, Keyword::Haste));
    end(&mut g);
    assert_eq!(
        g.object(g.find_object_by_stable_id(stable).unwrap())
            .unwrap()
            .zone,
        Zone::Graveyard
    );
    assert!(g.battlefield.contains(&id));
}

#[test]
fn last_ronin_grants_abilities_to_the_lone_attacker_during_combat() {
    let d = ironsmith_tools::parse_card_definition_with_runtime_builder(
        "The Last Ronin",
        r#"Mana cost: {4}{B}{G}
Type: Enchantment — Saga
First printed set: Teenage Mutant Ninja Turtles
(As this Saga enters and after your draw step, add a lore counter. Sacrifice after III.)
I — Destroy all creatures.
II — Mill four cards. When you do, return target creature card from your graveyard to your hand.
III — Whenever a creature you control attacks alone this turn, put three +1/+1 counters on it. It gains trample, lifelink, and indestructible until end of turn."#,
        false,
    ).unwrap();
    let mut g = game();
    let id = g.create_object_from_definition(&d, A, FIELD);
    let attacker = creature(&mut g, A, FIELD);
    g.object_mut(id)
        .unwrap()
        .counters
        .insert(CounterType::Lore, 2);
    let chapter = g.add_counters(id, CounterType::Lore, 1).unwrap();
    trigger(&mut g, Some(chapter), true, None);
    assert_eq!(g.effect_store.delayed_triggers.len(), 1);
    assert!(!g.object_has_static_ability_id(attacker, Keyword::Trample));
    g.move_object_by_effect(id, Zone::Graveyard).unwrap();
    let event = attack(&mut g, attacker);
    trigger(&mut g, Some(event), true, None);
    assert_eq!(g.counter_count(attacker, CounterType::PlusOnePlusOne), 3);
    for kw in [Keyword::Trample, Keyword::Lifelink, Keyword::Indestructible] {
        assert!(g.object_has_static_ability_id(attacker, kw));
    }
}

#[test]
fn azra_oddsmaker_only_draws_for_the_chosen_damage_source() {
    let d = ironsmith_tools::parse_card_definition_with_runtime_builder(
        "Azra Oddsmaker",
        r#"Mana cost: {1}{B}{R}
Type: Creature — Azra Warrior
First printed set: Battlebond
Power/Toughness: 3/3
At the beginning of combat on your turn, you may discard a card. If you do, choose a creature. Whenever that creature deals combat damage to a player this turn, you draw two cards."#,
        false,
    ).unwrap();
    for yes in [false, true] {
        let mut g = game();
        let id = g.create_object_from_definition(&d, A, FIELD);
        let picked = creature(&mut g, A, FIELD);
        creature(&mut g, A, Zone::Hand);
        for _ in 0..2 {
            creature(&mut g, A, Zone::Library);
        }
        let event = combat(&mut g);
        trigger(&mut g, Some(event), yes, Some(picked));
        assert_eq!(g.effect_store.delayed_triggers.len(), usize::from(yes));
        if yes {
            assert!(check_delayed_triggers(&mut g, &damage(id, true)).is_empty());
            trigger(&mut g, Some(damage(picked, true)), true, None);
            assert_eq!(g.player(A).unwrap().hand.len(), 2);
        }
    }
}

#[test]
fn neyith_only_requires_blocks_after_payment() {
    let d = ironsmith_tools::parse_card_definition_with_runtime_builder(
        "Neyith of the Dire Hunt",
        r#"Mana cost: {2}{G}{G}
Type: Legendary Creature — Human Warrior
First printed set: Jumpstart
Power/Toughness: 3/3
Whenever one or more creatures you control fight or become blocked, draw a card.
At the beginning of combat on your turn, you may pay {2}{R/G}. If you do, double target creature's power until end of turn. That creature must be blocked this combat if able. ({R/G} can be paid with either {R} or {G}.)"#,
        false,
    ).unwrap();
    for yes in [false, true] {
        let mut g = game();
        g.create_object_from_definition(&d, A, FIELD);
        let target = creature(&mut g, A, FIELD);
        let event = combat(&mut g);
        trigger(&mut g, Some(event), yes, Some(target));
        assert_eq!(g.calculated_power(target), Some(if yes { 6 } else { 3 }));
        assert_eq!(g.must_be_blocked(target), yes);
    }
}

#[test]
fn krenko_only_creates_a_hasty_goblin_after_payment() {
    let d = ironsmith_tools::parse_card_definition_with_runtime_builder(
        "Krenko, Baron of Tin Street",
        r#"Mana cost: {2}{R}
Type: Legendary Creature — Goblin
First printed set: Murders at Karlov Manor
Power/Toughness: 3/3
Haste
{T}, Sacrifice an artifact: Put a +1/+1 counter on each Goblin you control.
Whenever an artifact is put into a graveyard from the battlefield, you may pay {R}. If you do, create a 1/1 red Goblin creature token. It gains haste until end of turn."#,
        false,
    ).unwrap();
    for yes in [false, true] {
        let mut g = game();
        let source = g.create_object_from_definition(&d, A, FIELD);
        let relic = artifact(&mut g);
        g.move_object_by_effect(relic, Zone::Graveyard).unwrap();
        trigger(&mut g, None, yes, None);
        assert_eq!(g.battlefield.len(), 1 + usize::from(yes));
        if yes {
            let token = *g.battlefield.iter().find(|&&x| x != source).unwrap();
            assert_eq!(g.calculated_power(token), Some(1));
            assert!(g.object_has_static_ability_id(token, Keyword::Haste));
        }
    }
}

#[test]
fn skirk_drill_sergeant_reveals_and_moves_only_on_payment() {
    let d = ironsmith_tools::parse_card_definition_with_runtime_builder(
        "Skirk Drill Sergeant",
        r#"Mana cost: {1}{R}
Type: Creature — Goblin
First printed set: Legions
Power/Toughness: 2/1
Whenever this creature or another Goblin dies, you may pay {2}{R}. If you do, reveal the top card of your library. If it's a Goblin permanent card, put it onto the battlefield. Otherwise, put it into your graveyard."#,
        false,
    ).unwrap();
    for (yes, goblin) in [(false, true), (false, false), (true, true), (true, false)] {
        let mut g = game();
        let source = g.create_object_from_definition(&d, A, FIELD);
        let card = if goblin {
            g.create_object_from_definition(&d, A, Zone::Library)
        } else {
            creature(&mut g, A, Zone::Library)
        };
        let stable = g.object(card).unwrap().stable_id;
        g.move_object_by_effect(source, Zone::Graveyard).unwrap();
        trigger(&mut g, None, yes, None);
        assert_eq!(
            g.object(g.find_object_by_stable_id(stable).unwrap())
                .unwrap()
                .zone,
            if !yes {
                Zone::Library
            } else if goblin {
                FIELD
            } else {
                Zone::Graveyard
            }
        );
    }
}

#[test]
fn lorthos_taps_and_locks_only_paid_targets() {
    let d = ironsmith_tools::parse_card_definition_with_runtime_builder(
        "Lorthos, the Tidemaker",
        r#"Mana cost: {5}{U}{U}{U}
Type: Legendary Creature — Octopus
First printed set: Zendikar
Power/Toughness: 8/8
Whenever Lorthos attacks, you may pay {8}. If you do, tap up to eight target permanents. Those permanents don't untap during their controllers' next untap steps."#,
        false,
    ).unwrap();
    for yes in [false, true] {
        let mut g = game();
        let id = g.create_object_from_definition(&d, A, FIELD);
        let target = creature(&mut g, B, FIELD);
        let other = creature(&mut g, B, FIELD);
        let event = attack(&mut g, id);
        trigger(&mut g, Some(event), yes, Some(target));
        assert_eq!(g.is_tapped(target), yes);
        assert!(!g.is_tapped(other));
        g.next_turn();
        g.turn.phase = Phase::Beginning;
        g.turn.step = Some(Step::Untap);
        assert_eq!(g.can_untap_during_step(target, B), !yes);
        assert!(g.can_untap_during_step(other, B));
    }
}

#[test]
fn star_athlete_damages_the_controller_only_if_they_decline() {
    let d = ironsmith_tools::parse_card_definition_with_runtime_builder(
        "Star Athlete",
        r#"Mana cost: {1}{R}{R}
Type: Creature — Human Warrior
First printed set: Duskmourn: House of Horror Commander
Power/Toughness: 3/2
Menace
Whenever this creature attacks, choose up to one target nonland permanent. Its controller may sacrifice it. If they don't, this creature deals 5 damage to that player.
Blitz {3}{R} (If you cast this spell for its blitz cost, it gains haste and "When this creature dies, draw a card." Sacrifice it at the beginning of the next end step.)"#,
        false,
    ).unwrap();
    // Choosing no target leaves no controller to damage.
    let mut g = game();
    let id = g.create_object_from_definition(&d, A, FIELD);
    creature(&mut g, B, FIELD);
    let event = attack(&mut g, id);
    trigger(&mut g, Some(event), false, None);
    assert_eq!(
        (g.player(A).unwrap().life, g.player(B).unwrap().life),
        (20, 20)
    );
    for yes in [false, true] {
        let mut g = game();
        let id = g.create_object_from_definition(&d, A, FIELD);
        let target = creature(&mut g, B, FIELD);
        let event = attack(&mut g, id);
        trigger(&mut g, Some(event), yes, Some(target));
        assert_eq!(g.player(B).unwrap().life, if yes { 20 } else { 15 });
        assert_eq!(g.player(A).unwrap().life, 20);
        assert_eq!(g.battlefield.contains(&target), !yes);
    }
}

#[test]
fn aetherspark_counters_the_attachment_destination() {
    let d = ironsmith_tools::parse_card_definition_with_runtime_builder(
        "The Aetherspark",
        r#"Mana cost: {4}
Type: Legendary Artifact Planeswalker — Equipment
First printed set: Aetherdrift
Loyalty: 4
As long as The Aetherspark is attached to a creature, The Aetherspark can't be attacked and has "Whenever equipped creature deals combat damage during your turn, put that many loyalty counters on The Aetherspark."
+1: Attach The Aetherspark to up to one target creature you control. Put a +1/+1 counter on that creature.
−5: Draw two cards.
−10: Add ten mana of any one color."#,
        false,
    ).unwrap();
    let mut g = game();
    let unchosen = creature(&mut g, A, FIELD);
    let source = activate(&mut g, &d, None);
    assert_eq!(g.object(source).unwrap().attached_to, None);
    assert_eq!(g.counter_count(unchosen, CounterType::PlusOnePlusOne), 0);
    let mut g = game();
    let target = creature(&mut g, A, FIELD);
    let other = creature(&mut g, A, FIELD);
    let id = activate(&mut g, &d, Some(target));
    assert_eq!(
        g.object(id).unwrap().attached_to,
        Some(ironsmith::object::AttachmentTarget::Object(target))
    );
    assert_eq!(g.counter_count(target, CounterType::PlusOnePlusOne), 1);
    assert_eq!(g.counter_count(other, CounterType::PlusOnePlusOne), 0);
}

#[test]
fn hit_the_mother_lode_uses_the_discovered_cards_mana_value() {
    let d = ironsmith_tools::parse_card_definition_with_runtime_builder(
        "Hit the Mother Lode",
        r#"Mana cost: {4}{R}{R}{R}
Type: Sorcery
First printed set: The Lost Caverns of Ixalan
Discover 10. If the discovered card's mana value is less than 10, create a number of tapped Treasure tokens equal to the difference. (To discover 10, exile cards from the top of your library until you exile a nonland card with mana value 10 or less. Cast it without paying its mana cost or put it into your hand. Put the rest on the bottom in a random order.)"#,
        false,
    ).unwrap();
    for cost in [3, 10] {
        let mut g = game();
        let c = CardBuilder::new(CardId::new(), "Discovery")
            .card_types(vec![CardType::Creature])
            .mana_cost(ironsmith::mana::ManaCost::from_symbols(vec![
                ManaSymbol::Generic(cost),
            ]))
            .power_toughness(PowerToughness::fixed(1, 1))
            .build();
        g.create_object_from_card(&c, A, Zone::Library);
        spell(&mut g, &d, &[]);
        assert_eq!(g.battlefield.len(), 10 - cost as usize);
        for &id in g.battlefield.iter() {
            assert!(g.is_tapped(id));
            assert!(
                g.calculated_subtypes(id)
                    .contains(&ironsmith::Subtype::Treasure)
            );
        }
    }
}

#[test]
fn flamebreak_prohibits_regeneration_only_for_damaged_creatures() {
    let d = ironsmith_tools::parse_card_definition_with_runtime_builder(
        "Flamebreak",
        r#"Mana cost: {R}{R}{R}
Type: Sorcery
First printed set: Darksteel
Flamebreak deals 3 damage to each creature without flying and each player. Creatures dealt damage this way can't be regenerated this turn."#,
        false,
    ).unwrap();
    let mut g = game();
    let victim = creature(&mut g, B, FIELD);
    let flyer = ironsmith_tools::parse_card_definition_with_runtime_builder(
        "Bird",
        "Type: Creature — Bird\nPower/Toughness: 2/5\nFlying",
        false,
    )
    .unwrap();
    let spared = g.create_object_from_definition(&flyer, B, FIELD);
    spell(&mut g, &d, &[]);
    assert_eq!(g.damage_on(victim), 3);
    assert_eq!(g.damage_on(spared), 0);
    assert!(!g.can_be_regenerated(victim));
    assert!(g.can_be_regenerated(spared));
}

#[test]
fn court_of_vantress_copies_the_original_choice_on_both_paths() {
    let d = ironsmith_tools::parse_card_definition_with_runtime_builder(
        "Court of Vantress",
        r#"Mana cost: {2}{U}{U}
Type: Enchantment
First printed set: Wilds of Eldraine Commander
When this enchantment enters, you become the monarch.
At the beginning of your upkeep, choose up to one other target enchantment or artifact. If you're the monarch, you may create a token that's a copy of it. If you're not the monarch, you may have this enchantment become a copy of it, except it has this ability."#,
        false,
    ).unwrap();
    for monarch in [true, false] {
        let mut g = game();
        let source = g.create_object_from_definition(&d, A, FIELD);
        let target = artifact(&mut g);
        g.set_monarch(Some(if monarch { A } else { B })).unwrap();
        g.turn.phase = Phase::Beginning;
        g.turn.step = Some(Step::Upkeep);
        trigger(
            &mut g,
            Some(TriggerEvent::new(
                BeginningOfUpkeepEvent::new(A),
                Default::default(),
            )),
            true,
            Some(target),
        );
        assert_eq!(g.battlefield.len(), if monarch { 3 } else { 2 });
        assert_eq!(
            g.calculated_card_types(source)
                .contains(&CardType::Artifact),
            !monarch
        );
        assert_eq!(
            g.battlefield
                .iter()
                .filter(|&&id| g.calculated_card_types(id).contains(&CardType::Artifact))
                .count(),
            2
        );
    }
}

#[test]
fn vizier_returns_only_an_attacker_actually_exiled() {
    let d = ironsmith_tools::parse_card_definition_with_runtime_builder(
        "Vizier of Deferment",
        r#"Mana cost: {2}{W}
Type: Creature — Human Cleric
First printed set: Amonkhet
Power/Toughness: 2/2
Flash
When this creature enters, you may exile target creature if it attacked or blocked this turn. Return that card to the battlefield under its owner's control at the beginning of the next end step."#,
        false,
    ).unwrap();
    for (attacked, yes) in [(false, true), (true, false), (true, true)] {
        let mut g = game();
        let target = creature(&mut g, B, FIELD);
        let stable = g.object(target).unwrap().stable_id;
        if attacked {
            g.mark_creature_attacked_this_turn(target);
        }
        let id = g.create_object_from_definition(&d, A, Zone::Hand);
        g.move_object_by_effect(id, FIELD).unwrap();
        trigger(&mut g, None, yes, Some(target));
        let exiled = attacked && yes;
        assert_eq!(g.battlefield.contains(&target), !exiled);
        assert_eq!(g.effect_store.delayed_triggers.len(), usize::from(exiled));
        if exiled {
            end(&mut g);
            let returned = g.find_object_by_stable_id(stable).unwrap();
            assert_ne!(target, returned);
            assert_eq!(g.object(returned).unwrap().zone, FIELD);
            assert_eq!(g.controller_of_id(returned), Some(B));
        }
    }
}

#[test]
fn bloodfeather_phoenix_gains_haste_only_after_the_paid_return() {
    let d = ironsmith_tools::parse_card_definition_with_runtime_builder(
        "Bloodfeather Phoenix",
        r#"Mana cost: {1}{R}
Type: Creature — Phoenix
First printed set: March of the Machine
Power/Toughness: 2/2
Flying
This creature can't block.
Whenever an instant or sorcery spell you control deals damage to an opponent or battle, you may pay {R}. If you do, return this card from your graveyard to the battlefield. It gains haste until end of turn."#,
        false,
    ).unwrap();
    for yes in [false, true] {
        let mut g = game();
        let card = g.create_object_from_definition(&d, A, Zone::Graveyard);
        let stable = g.object(card).unwrap().stable_id;
        let instant = CardBuilder::new(CardId::new(), "Burn")
            .card_types(vec![CardType::Instant])
            .build();
        let source = g.create_object_from_card(&instant, A, Zone::Stack);
        trigger(&mut g, Some(damage(source, false)), yes, None);
        let current = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(
            g.object(current).unwrap().zone,
            if yes { FIELD } else { Zone::Graveyard }
        );
        if yes {
            assert!(g.object_has_static_ability_id(current, Keyword::Haste));
        }
    }
}

#[test]
fn wishing_well_exiles_only_the_spell_cast_by_the_reflexive_trigger() {
    let d = ironsmith_tools::parse_card_definition_with_runtime_builder(
        "Wishing Well",
        r#"Mana cost: {3}{U}
Type: Artifact
First printed set: Bloomburrow
{T}: Put a coin counter on this artifact. When you do, you may cast target instant or sorcery card with mana value equal to the number of coin counters on this artifact from your graveyard without paying its mana cost. If that spell would be put into your graveyard, exile it instead. Activate only as a sorcery."#,
        false,
    ).unwrap();
    let mut g = game();
    let spell = ironsmith_tools::parse_card_definition_with_runtime_builder(
        "Research",
        "Mana cost: {U}\nType: Sorcery\nDraw a card.",
        false,
    )
    .unwrap();
    let other = g.create_object_from_definition(&spell, A, Zone::Graveyard);
    let card = g.create_object_from_definition(&spell, A, Zone::Graveyard);
    let stable = g.object(card).unwrap().stable_id;
    creature(&mut g, A, Zone::Library);
    let source = activate(&mut g, &d, None);
    trigger(&mut g, None, true, Some(card));
    assert_eq!(g.stack.len(), 1);
    assert_eq!(
        g.object(g.find_object_by_stable_id(stable).unwrap())
            .unwrap()
            .zone,
        Zone::Stack
    );
    resolve(&mut g, true, None);
    assert_eq!(
        g.object(g.find_object_by_stable_id(stable).unwrap())
            .unwrap()
            .zone,
        Zone::Exile
    );
    assert_eq!(g.object(other).unwrap().zone, Zone::Graveyard);
    assert!(g.battlefield.contains(&source));
    assert_eq!(g.player(A).unwrap().hand.len(), 1);
}

#[test]
fn god_pharaohs_gift_grants_haste_to_the_zombie_copy() {
    let d = ironsmith_tools::parse_card_definition_with_runtime_builder(
        "God-Pharaoh's Gift",
        r#"Mana cost: {7}
Type: Artifact
First printed set: Hour of Devastation
At the beginning of combat on your turn, you may exile a creature card from your graveyard. If you do, create a token that's a copy of that card, except it's a 4/4 black Zombie. It gains haste until end of turn."#,
        false,
    ).unwrap();
    let mut g = game();
    g.create_object_from_definition(&d, A, FIELD);
    let untouched = creature(&mut g, A, Zone::Graveyard);
    let event = combat(&mut g);
    trigger(&mut g, Some(event), false, Some(untouched));
    assert_eq!(g.object(untouched).unwrap().zone, Zone::Graveyard);
    assert_eq!(g.battlefield.len(), 1);
    let mut g = game();
    let source = g.create_object_from_definition(&d, A, FIELD);
    let card = creature(&mut g, A, Zone::Graveyard);
    let event = combat(&mut g);
    trigger(&mut g, Some(event), true, Some(card));
    assert_eq!(g.battlefield.len(), 2);
    let token = *g.battlefield.iter().find(|&&x| x != source).unwrap();
    assert_eq!(g.calculated_power(token), Some(4));
    assert!(
        g.calculated_subtypes(token)
            .contains(&ironsmith::Subtype::Zombie)
    );
    assert!(g.object_has_static_ability_id(token, Keyword::Haste));
}

#[test]
fn clinging_mists_locks_only_attackers_at_fateful_hour() {
    let d = ironsmith_tools::parse_card_definition_with_runtime_builder(
        "Clinging Mists",
        r#"Mana cost: {2}{G}
Type: Instant
First printed set: Dark Ascension
Prevent all combat damage that would be dealt this turn.
Fateful hour — If you have 5 or less life, tap all attacking creatures. Those creatures don't untap during their controller's next untap step."#,
        false,
    ).unwrap();
    for life in [5, 6] {
        let mut g = game();
        g.player_mut(A).unwrap().life = life;
        g.turn.active_player = B;
        let attacker = creature(&mut g, B, FIELD);
        let idle = creature(&mut g, B, FIELD);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.combat = Some(CombatState {
            attackers: vec![AttackerInfo {
                creature: attacker,
                target: AttackTarget::Player(A),
            }],
            ..Default::default()
        });
        spell(&mut g, &d, &[]);
        assert_eq!(g.is_tapped(attacker), life == 5);
        assert!(!g.is_tapped(idle));
        g.next_turn();
        g.next_turn();
        g.turn.phase = Phase::Beginning;
        g.turn.step = Some(Step::Untap);
        assert_eq!(g.can_untap_during_step(attacker, B), life > 5);
        assert!(g.can_untap_during_step(idle, B));
    }
}
