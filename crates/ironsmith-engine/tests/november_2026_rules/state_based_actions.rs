use ironsmith::object::CounterType::{MinusOneMinusOne, PlusOnePlusOne};
use ironsmith::rules::state_based::{StateBasedAction, check_state_based_actions};
use ironsmith::triggers::TriggerQueue;
use ironsmith::{CardDefinition, GameState, ObjectId, PlayerId, Zone};
use ironsmith_compiler_runtime::compile_to_runtime_definition;

fn compile(name: &str, text: &str) -> CardDefinition {
    compile_to_runtime_definition(name, text, false).unwrap()
}

fn put(game: &mut GameState, card: &CardDefinition, controller: PlayerId) -> ObjectId {
    game.create_object_from_definition(card, controller, Zone::Battlefield)
}

#[test]
fn mirror_gallery_uses_its_controllers_range_for_each_legend_group() {
    let gallery = compile(
        "Mirror Gallery",
        "Mana cost: {5}\nType: Artifact\nThe \"legend rule\" doesn't apply.",
    );
    let legend = compile(
        "Isamaru, Hound of Konda",
        "Mana cost: {W}\nType: Legendary Creature — Dog\nPower/Toughness: 2/2",
    );
    let seats: Vec<_> = (0..4).map(PlayerId).collect();
    for &source_seat in &seats {
        for range in [1, 2] {
            let mut g = GameState::new(["A", "B", "C", "D"].map(String::from).to_vec(), 20);
            let mut ranges = vec![2; seats.len()];
            ranges[source_seat.0 as usize] = range;
            g.enable_limited_range_of_influence(seats.clone(), ranges)
                .unwrap();
            let source = put(&mut g, &gallery, source_seat);
            for &controller in &seats {
                for _ in 0..2 {
                    put(&mut g, &legend, controller);
                }
            }
            for phased in [false, true, false] {
                if phased {
                    g.phase_out(source)
                } else {
                    g.phase_in(source)
                }
                g.refresh_continuous_state().unwrap();
                let violations: Vec<_> = check_state_based_actions(&g)
                    .into_iter()
                    .filter_map(|action| {
                        if let StateBasedAction::LegendRuleViolation {
                            player, permanents, ..
                        } = action
                        {
                            assert_eq!(permanents.len(), 2);
                            Some(player)
                        } else {
                            None
                        }
                    })
                    .collect();
                for &controller in &seats {
                    let opposite = (source_seat.0 + 2) % 4 == controller.0;
                    assert_eq!(
                        violations.contains(&controller),
                        phased || range == 1 && opposite
                    );
                }
            }
        }
    }
}

#[test]
fn simultaneous_death_removes_opposing_counters_retained_across_the_zone_change() {
    let card = compile(
        "Skullbriar, the Walking Grave",
        "Mana cost: {B}{G}\nType: Legendary Creature — Zombie Elemental\nPower/Toughness: 1/1\nHaste\nWhenever Skullbriar deals combat damage to a player, put a +1/+1 counter on it.\nCounters remain on Skullbriar as it moves to any zone other than a player's hand or library.",
    );
    for plus in 0..=3 {
        for minus in 0..=4 {
            for marked in [0, 5] {
                let mut g = super::game();
                let permanent = put(&mut g, &card, super::A);
                for (kind, n) in [(PlusOnePlusOne, plus), (MinusOneMinusOne, minus)] {
                    if n > 0 {
                        g.object_mut(permanent).unwrap().counters.insert(kind, n);
                    }
                }
                g.set_damage_marked(permanent, marked);
                let mut queue = TriggerQueue::new();
                ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut queue).unwrap();
                let dies = marked + minus >= 1 + plus;
                let graveyard = &g.player(super::A).unwrap().graveyard;
                assert_eq!(graveyard.len(), usize::from(dies));
                let resulting = graveyard.last().copied().unwrap_or(permanent);
                let counters = &g.object(resulting).unwrap().counters;
                let cancelled = plus.min(minus);
                assert_eq!(
                    counters.get(&PlusOnePlusOne).copied().unwrap_or(0),
                    plus - cancelled
                );
                assert_eq!(
                    counters.get(&MinusOneMinusOne).copied().unwrap_or(0),
                    minus - cancelled
                );
            }
        }
    }
}

#[test]
fn simultaneous_auras_choose_the_same_host_but_only_the_grant_controllers_aura_stays() {
    struct ChooseWhite;
    impl ironsmith::DecisionMaker for ChooseWhite {
        fn decide_colors(
            &mut self,
            _: &GameState,
            ctx: &ironsmith::decisions::context::ColorsContext,
        ) -> Vec<ironsmith::color::Color> {
            vec![ironsmith::color::Color::White; ctx.count as usize]
        }
    }
    let spell = compile(
        "Open the Vaults",
        "Mana cost: {4}{W}{W}\nType: Sorcery\nReturn all artifact and enchantment cards from all graveyards to the battlefield under their owners' control.",
    );
    let blessing = compile(
        "Benevolent Blessing",
        "Mana cost: {1}{W}\nType: Enchantment — Aura\nFlash\nEnchant creature\nAs this Aura enters, choose a color.\nEnchanted creature has protection from the chosen color. This effect doesn't remove Auras and Equipment you control that are already attached to it.",
    );
    let strength = compile(
        "Holy Strength",
        "Mana cost: {W}\nType: Enchantment — Aura\nEnchant creature\nEnchanted creature gets +1/+2.",
    );
    for first in [false, true] {
        for owner in [super::A, PlayerId(1)] {
            let mut g = super::game();
            let host = super::creature(&mut g, "Host", 2, 2);
            let mut auras = [(&blessing, super::A), (&strength, owner)];
            if !first {
                auras.reverse();
            }
            for (card, player) in auras {
                g.create_object_from_definition(card, player, Zone::Graveyard);
            }
            let spell = g.create_object_from_definition(&spell, super::A, Zone::Stack);
            g.push_to_stack(ironsmith::StackEntry::new(spell, super::A));
            ironsmith::game_loop::resolve_stack_entry_with(&mut g, &mut ChooseWhite).unwrap().expect_complete();

            let attachments = |g: &GameState| {
                g.object(host)
                    .unwrap()
                    .attachments
                    .iter()
                    .filter_map(|id| g.object(*id).map(|object| object.name.to_string()))
                    .collect::<Vec<_>>()
            };
            assert_eq!(attachments(&g).len(), 2, "both Auras can enter attached");
            let mut queue = TriggerQueue::new();
            ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut queue).unwrap();
            let attached = attachments(&g);
            assert!(attached.iter().any(|name| name == "Benevolent Blessing"));
            assert_eq!(
                attached.iter().any(|name| name == "Holy Strength"),
                owner == super::A
            );
        }
    }
}

#[test]
fn auras_entering_from_different_hands_distinguish_simultaneous_and_sequential_entries() {
    struct Accept;
    impl ironsmith::DecisionMaker for Accept {
        fn decide_boolean(
            &mut self,
            _: &GameState,
            _: &ironsmith::decisions::context::BooleanContext,
        ) -> bool {
            true
        }
    }

    let show = compile(
        "Show and Tell",
        "Mana cost: {2}{U}\nType: Sorcery\nEach player may put an artifact, creature, enchantment, or land card from their hand onto the battlefield.",
    );
    let eureka = compile(
        "Eureka",
        "Mana cost: {2}{G}{G}\nType: Sorcery\nStarting with you, each player may put a permanent card from their hand onto the battlefield. Repeat this process until no one puts a card onto the battlefield.",
    );
    let ornithopter = compile(
        "Ornithopter",
        "Mana cost: {0}\nType: Artifact Creature — Thopter\nPower/Toughness: 0/2\nFlying",
    );
    let strength = compile(
        "Holy Strength",
        "Mana cost: {W}\nType: Enchantment — Aura\nEnchant creature\nEnchanted creature gets +1/+2.",
    );
    for (spell, simultaneous) in [(&show, true), (&eureka, false)] {
        let mut g = super::game();
        let incoming = g.create_object_from_definition(&ornithopter, super::A, Zone::Hand);
        let key = g.object(incoming).unwrap().stable_id;
        let aura = g.create_object_from_definition(&strength, PlayerId(1), Zone::Hand);
        let id = g.create_object_from_definition(spell, super::A, Zone::Stack);
        g.push_to_stack(ironsmith::StackEntry::new(id, super::A));
        ironsmith::game_loop::resolve_stack_entry_with(&mut g, &mut Accept).unwrap().expect_complete();
        let host = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.object(host).unwrap().zone, Zone::Battlefield);
        assert_eq!(
            g.object(host).unwrap().attachments.len(),
            usize::from(!simultaneous)
        );
        assert_eq!(
            g.player(PlayerId(1)).unwrap().hand.contains(&aura),
            simultaneous
        );
    }
}
