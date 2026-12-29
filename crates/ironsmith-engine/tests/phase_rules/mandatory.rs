use ironsmith::{game_state::StackEntry, *};

// Deliberately keep choosing the Dragon even when the Aura has a legal
// alternative. Repeating that decision must never force a draw.
struct ChooseDragon;
impl decision::DecisionMaker for ChooseDragon {
    fn decide_objects(
        &mut self,
        g: &GameState,
        c: &decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|v| {
                v.legal
                    && g.object(v.id)
                        .is_some_and(|o| o.name == "Worldgorger Dragon")
            })
            .map(|v| v.id)
            .take(1)
            .collect()
    }
}
fn play(side: &str, extra_host: bool) -> bool {
    let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
    let a = PlayerId::from_index(0);
    let b = PlayerId::from_index(1);
    g.turn.active_player = a;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.priority_player = Some(a);
    let mut add = |name: &str, owner, zone| {
        let text = match name {
            "Worldgorger Dragon" => {
                "Type: Creature — Nightmare Dragon\nPower/Toughness: 7/7\nFlying, trample\nWhen this creature enters, exile all other permanents you control.\nWhen this creature leaves the battlefield, return the exiled cards to the battlefield under their owners' control."
            }
            "Animate Dead" => {
                "Type: Enchantment — Aura\nEnchant creature card in a graveyard\nWhen this Aura enters, if it's on the battlefield, it loses \"enchant creature card in a graveyard\" and gains \"Enchant creature put onto the battlefield with this Aura.\" Return enchanted creature card to the battlefield under your control and attach this Aura to it. When this Aura leaves the battlefield, that creature's controller sacrifices it.\nEnchanted creature gets -1/-0."
            }
            "Painter's Servant" => {
                "Type: Artifact Creature — Scarecrow\nPower/Toughness: 1/3\nAs this creature enters, choose a color.\nAll cards that aren't on the battlefield, spells, and permanents are the chosen color in addition to their other colors."
            }
            "Vanquisher's Banner" => {
                "Type: Artifact\nAs this artifact enters, choose a creature type.\nCreatures you control of the chosen type get +1/+1.\nWhenever you cast a creature spell of the chosen type, draw a card."
            }
            "Soul Warden" => {
                "Type: Creature — Human Cleric\nPower/Toughness: 1/1\nWhenever another creature enters, you gain 1 life."
            }
            "Altar of the Brood" => {
                "Type: Artifact\nWhenever another permanent you control enters, each opponent mills a card."
            }
            "Swarming Goblins" => {
                "Type: Creature — Goblin\nPower/Toughness: 4/3\nWhen this creature enters, roll a d20.\n1—9 | Create a 1/1 red Goblin creature token.\n10—19 | Create two of those tokens.\n20 | Create three of those tokens."
            }
            "Scholarship Sponsor" => {
                "Type: Creature — Human Advisor\nPower/Toughness: 3/3\nWhen this creature enters, each player who controls fewer lands than the player who controls the most lands searches their library for a number of basic land cards less than or equal to the difference, puts those cards onto the battlefield tapped, then shuffles."
            }
            "Monoxa, Midway Manager" => {
                "Type: Legendary Creature — Human Employee\nPower/Toughness: 3/3\nWhenever you roll a 3 or higher, this creature gains first strike until end of turn. If the roll was 4 or higher, it gains menace until end of turn. If the roll was 5 or higher, it gains lifelink until end of turn.\n{6}: Roll a six-sided die."
            }

            "Grizzly Bears" => "Type: Creature — Bear\nPower/Toughness: 2/2",
            "Glowing One" => {
                "Type: Creature — Zombie Mutant\nPower/Toughness: 2/2\nDeathtouch\nWhenever this creature deals combat damage to a player, that player gets four rad counters.\nWhenever a player mills a nonland card, you gain 1 life."
            }
            "Ajani's Pridemate" => {
                "Type: Creature — Cat Soldier\nPower/Toughness: 2/2\nWhenever you gain life, put a +1/+1 counter on this creature."
            }
            "Zellix, Sanity Flayer" => {
                "Type: Legendary Creature — Horror\nPower/Toughness: 2/3\nHive Mind — Whenever a player mills one or more creature cards, you create a 1/1 black Horror creature token.\n{1}, {T}: Target player mills three cards.\nChoose a Background."
            }
            "Threshold" => {
                "Type: Enchantment\nWhenever you gain life, if you have 30 or more life, you win the game."
            }
            "Different tokens" => {
                "Type: Creature — Goblin\nPower/Toughness: 4/3\nWhen this creature enters, roll a d20.\n1—19 | Create a 1/1 red Goblin creature token.\n20 | Create a 4/4 green Beast creature token."
            }
            "Beast prize" => {
                "Type: Enchantment\nWhenever a Beast you control enters, you win the game."
            }
            "Forest" => "Type: Basic Land — Forest",
            "Sol Ring" => "Type: Artifact\n{T}: Add {C}{C}.",
            _ => unreachable!(),
        };
        let d =
            ironsmith_compiler_runtime::compile_to_runtime_definition(name, text, false).unwrap();
        g.create_object_from_definition(&d, owner, zone)
    };
    if !side.is_empty() {
        add(side, a, Zone::Battlefield);
    }
    if side == "Different tokens" {
        add("Beast prize", a, Zone::Battlefield);
    }
    if side == "Threshold" {
        add("Soul Warden", a, Zone::Battlefield);
        add("Grizzly Bears", a, Zone::Battlefield);
    }
    if side == "Soul Warden" {
        // Two identical observers in each period, for the Bear and the Dragon.
        add("Grizzly Bears", a, Zone::Battlefield);
    }
    if side == "Scholarship Sponsor" {
        add("Forest", b, Zone::Battlefield);
        add("Sol Ring", a, Zone::Library);
    }
    if side == "Swarming Goblins" {
        add("Monoxa, Midway Manager", b, Zone::Battlefield);
    }
    if side == "Altar of the Brood" {
        add("Glowing One", b, Zone::Battlefield);
        add("Ajani's Pridemate", b, Zone::Battlefield);
        add("Zellix, Sanity Flayer", b, Zone::Battlefield);
        for _ in 0..4 {
            add("Sol Ring", b, Zone::Library);
        }
    }
    let dragon = add("Worldgorger Dragon", a, Zone::Graveyard);
    if extra_host {
        add("Soul Warden", b, Zone::Graveyard);
    }
    let aura = add("Animate Dead", a, Zone::Stack);
    g.push_to_stack(StackEntry::new(aura, a).with_targets(vec![Target::Object(dragon)]));
    let mut queue = TriggerQueue::new();
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut dm = ChooseDragon;
    for _ in 0..100 {
        let progress = game_loop::apply_priority_response_with_dm(
            &mut g,
            &mut queue,
            &mut state,
            &PriorityResponse::PriorityAction(LegalAction::PassPriority),
            &mut dm,
        )
        .unwrap();
        let progress = if matches!(progress, GameProgress::StackResolved) {
            game_loop::advance_priority_with_dm(&mut g, &mut queue, &mut dm).unwrap()
        } else {
            progress
        };
        match progress {
            GameProgress::GameOver(r) => {
                if side == "Different tokens" {
                    assert!(matches!(r, GameResult::Winner(player) if player == a));
                    return false;
                }
                if side == "Threshold" {
                    assert!(matches!(r, GameResult::Winner(player) if player == a));
                    assert!(g.players[0].life >= 30);
                    return false;
                }
                assert!(matches!(r, GameResult::Draw));
                if side == "Soul Warden" {
                    assert!(g.players[0].life > 20);
                }
                if side == "Altar of the Brood" {
                    assert!(g.players[1].library.is_empty());
                }
                return true;
            }
            GameProgress::Continue => panic!(
                "loop stopped with {side}, life {}, won {}",
                g.players[0].life, g.players[0].has_won
            ),
            _ => {}
        }
    }
    assert_ne!(side, "Threshold", "life threshold should end the game");
    false
}
#[test]
fn phase_rules_forced_aura_return_draws() {
    for side in [
        "",
        "Soul Warden",
        "Scholarship Sponsor",
        "Swarming Goblins",
        "Painter's Servant",
        "Vanquisher's Banner",
        "Altar of the Brood",
    ] {
        assert!(play(side, false), "forced cycle with {side} did not draw");
    }
}
#[test]
fn phase_rules_another_graveyard_creature_can_break_the_loop() {
    assert!(!play("", true));
}

#[test]
fn phase_rules_life_threshold_prevents_early_draw() {
    assert!(!play("Threshold", false));
}

#[test]
fn phase_rules_unseen_die_face_can_change_the_token() {
    assert!(!play("Different tokens", false));
}
