use super::{A, game};
use ironsmith::decision::SelectFirstDecisionMaker;
use ironsmith::{
    CardType, CounterType, GameState, ObjectId, PlayerId, StackEntry, Subtype, Target, Zone,
};

fn place(g: &mut GameState, name: &str, zone: Zone) -> ObjectId {
    let block = match name {
        "Pull from the Deep" => {
            "Mana cost: {2}{U}{U}\nType: Sorcery\nReturn up to one target instant card and up to one target sorcery card from your graveyard to your hand. Exile Pull from the Deep."
        }
        "Lightning Bolt" => {
            "Mana cost: {R}\nType: Instant\nLightning Bolt deals 3 damage to any target."
        }
        "Divination" => "Mana cost: {2}{U}\nType: Sorcery\nDraw two cards.",
        "Thwart the Grave" => {
            "Mana cost: {4}{B}{B}\nType: Sorcery\nThis spell costs {1} less to cast for each creature in your party. (Your party consists of up to one each of Cleric, Rogue, Warrior, and Wizard.)\nReturn target creature card and up to one target Cleric, Rogue, Warrior, or Wizard creature card from your graveyard to the battlefield."
        }
        "Fugitive Wizard" => "Mana cost: {U}\nType: Creature — Human Wizard\nPower/Toughness: 1/1",
        "Dance of the Manse" => {
            "Mana cost: {X}{W}{U}\nType: Sorcery\nReturn up to X target artifact and/or non-Aura enchantment cards each with mana value X or less from your graveyard to the battlefield. If X is 6 or more, those permanents are 4/4 creatures in addition to their other types."
        }
        "Containment Priest" => {
            "Mana cost: {1}{W}\nType: Creature — Human Cleric\nPower/Toughness: 2/2\nFlash\nIf a nontoken creature would enter and it wasn't cast, exile it instead."
        }
        "Grafdigger's Cage" => {
            "Mana cost: {1}\nType: Artifact\nCreature cards in graveyards and libraries can't enter the battlefield.\nPlayers can't cast spells from graveyards or libraries."
        }
        "Sol Ring" => "Mana cost: {1}\nType: Artifact\n{T}: Add {C}{C}.",
        "Storm of Souls" => {
            "Mana cost: {4}{W}{W}\nType: Sorcery\nReturn all creature cards from your graveyard to the battlefield. Each of them is a 1/1 Spirit with flying in addition to its other types. Exile Storm of Souls."
        }
        "Colossal Dreadmaw" => {
            "Mana cost: {4}{G}{G}\nType: Creature — Dinosaur\nPower/Toughness: 6/6\nTrample (This creature can deal excess combat damage to the player or planeswalker it's attacking.)"
        }
        "Mentor of the Meek" => {
            "Mana cost: {2}{W}\nType: Creature — Human Soldier\nPower/Toughness: 2/2\nWhenever another creature you control with power 2 or less enters, you may pay {1}. If you do, draw a card."
        }
        "Elemental Bond" => {
            "Mana cost: {2}{G}\nType: Enchantment\nWhenever a creature you control with power 3 or greater enters, draw a card."
        }
        "Master Biomancer" => {
            "Mana cost: {2}{G}{U}\nType: Creature — Elf Wizard\nPower/Toughness: 2/4\nEach other creature you control enters with a number of additional +1/+1 counters on it equal to this creature's power and as a Mutant in addition to its other types."
        }
        "Glorious Anthem" => {
            "Mana cost: {1}{W}{W}\nType: Enchantment\nCreatures you control get +1/+1."
        }
        "Opalescence" => {
            "Mana cost: {2}{W}{W}\nType: Enchantment\nEach other non-Aura enchantment is a creature in addition to its other types and has base power and base toughness each equal to its mana value."
        }
        "Show and Tell" => {
            "Mana cost: {2}{U}\nType: Sorcery\nEach player may put an artifact, creature, enchantment, or land card from their hand onto the battlefield."
        }
        "Bonesplitter" => {
            "Mana cost: {1}\nType: Artifact — Equipment\nEquipped creature gets +2/+0.\nEquip {1}"
        }
        "Chandra's Ignition" => {
            "Mana cost: {3}{R}{R}\nType: Sorcery\nTarget creature you control deals damage equal to its power to each other creature and each opponent."
        }
        "Role Reversal" => {
            "Mana cost: {U}{U}{R}\nType: Sorcery\nExchange control of two target permanents that share a permanent type."
        }
        "Shifting Loyalties" => {
            "Mana cost: {5}{U}\nType: Sorcery\nExchange control of two target permanents that share a card type. (Artifact, creature, enchantment, land, and planeswalker are card types.)"
        }
        "Legerdemain" => {
            "Mana cost: {2}{U}{U}\nType: Sorcery\nExchange control of target artifact or creature and another target permanent that shares one of those types with it. (This effect lasts indefinitely.)"
        }
        "Trade the Helm" => {
            "Mana cost: {4}{U}\nType: Sorcery\nExchange control of target artifact or creature you control and target artifact or creature an opponent controls.\nCycling {2} ({2}, Discard this card: Draw a card.)"
        }
        "Shrewd Negotiation" => {
            "Mana cost: {4}{U}\nType: Sorcery\nExchange control of target artifact you control and target artifact or creature you don't control."
        }
        "Political Trickery" => {
            "Mana cost: {2}{U}\nType: Sorcery\nExchange control of target land you control and target land an opponent controls. (This effect lasts indefinitely.)"
        }
        "Seat of the Synod" => "Type: Artifact Land\n{T}: Add {U}.",
        "Puca's Mischief" => {
            "Mana cost: {3}{U}\nType: Enchantment\nAt the beginning of your upkeep, you may exchange control of target nonland permanent you control and target nonland permanent an opponent controls with equal or lesser mana value."
        }
        "Daring Thief" => {
            "Mana cost: {2}{U}\nType: Creature — Human Rogue\nPower/Toughness: 2/3\nInspired — Whenever this creature becomes untapped, you may exchange control of target nonland permanent you control and target permanent an opponent controls that shares a card type with it."
        }
        "Chromeshell Crab" => {
            "Mana cost: {4}{U}\nType: Creature — Crab Beast\nPower/Toughness: 3/3\nMorph {4}{U} (You may cast this card face down as a 2/2 creature for {3}. Turn it face up any time for its morph cost.)\nWhen this creature is turned face up, you may exchange control of target creature you control and target creature an opponent controls."
        }
        "Spawnbroker" => {
            "Mana cost: {2}{U}\nType: Creature — Human Wizard\nPower/Toughness: 1/1\nWhen this creature enters, you may exchange control of target creature you control and target creature with power less than or equal to that creature's power an opponent controls."
        }
        "The Last Agni Kai" => {
            "Mana cost: {1}{R}\nType: Instant\nTarget creature you control fights target creature an opponent controls. If the creature the opponent controls is dealt excess damage this way, add that much {R}.\nUntil end of turn, you don't lose unspent red mana as steps and phases end."
        }
        "Thorin, Mountain-king" => {
            "Mana cost: {3}{R}\nType: Legendary Creature — Dwarf Noble\nPower/Toughness: 3/4\nTrample\nWhen Thorin enters, attach any number of target Equipment you control to target creature you control. When one or more Equipment become attached to that creature this way, that creature deals damage equal to its power to up to one target creature."
        }
        "Leonin Shikari" => {
            "Mana cost: {1}{W}\nType: Creature — Cat Soldier\nPower/Toughness: 2/2\nYou may activate equip abilities any time you could cast an instant."
        }
        "Elvish Refueler" => {
            "Mana cost: {2}{G}\nType: Creature — Elf Druid\nPower/Toughness: 2/3\nDuring your turn, as long as you haven't activated an exhaust ability this turn, you may activate exhaust abilities as though they haven't been activated.\nExhaust — {1}{G}: Put a +1/+1 counter on this creature. (Activate each exhaust ability only once.)"
        }
        "Camera Launcher" => {
            "Mana cost: {3}\nType: Artifact Creature — Construct\nPower/Toughness: 2/2\nExhaust — {3}: Put a +1/+1 counter on this creature. Create a 1/1 colorless Thopter artifact creature token with flying. (Activate each exhaust ability only once.)"
        }
        "Rusted Relic" => {
            "Mana cost: {4}\nType: Artifact\nMetalcraft — This artifact is a 5/5 Golem artifact creature as long as you control three or more artifacts."
        }
        "March of the Machines" => {
            "Mana cost: {3}{U}\nType: Enchantment\nEach noncreature artifact is an artifact creature with power and toughness each equal to its mana value. (Equipment that's a creature can't equip a creature.)"
        }
        "Abuelo's Awakening" => {
            "Mana cost: {X}{3}{W}\nType: Sorcery\nReturn target artifact or non-Aura enchantment card from your graveyard to the battlefield with X additional +1/+1 counters on it. It's a 1/1 Spirit creature with flying in addition to its other types."
        }
        "Afterlife from the Loam" => {
            "Mana cost: {5}{B}{B}{B}\nType: Sorcery\nDelve (Each card you exile from your graveyard while casting this spell pays for {1}.)\nFor each player, choose up to one target creature card in that player's graveyard. Put those cards onto the battlefield under your control. They're Zombies in addition to their other types."
        }
        "Call a Surprise Witness" => {
            "Mana cost: {1}{W}\nType: Sorcery\nReturn target creature card with mana value 3 or less from your graveyard to the battlefield. Put a flying counter on it. It's a Spirit in addition to its other types."
        }
        "Ever After" => {
            "Mana cost: {4}{B}{B}\nType: Sorcery\nReturn up to two target creature cards from your graveyard to the battlefield. Each of those creatures is a black Zombie in addition to its other colors and types. Put Ever After on the bottom of its owner's library."
        }
        "Ghouls' Night Out" => {
            "Mana cost: {3}{B}{B}\nType: Sorcery\nFor each player, choose a creature card in that player's graveyard. Put those cards onto the battlefield under your control. They're black Zombies in addition to their other colors and types and they gain decayed. (A creature with decayed can't block. When it attacks, sacrifice it at end of combat.)"
        }
        "Relive the Past" => {
            "Mana cost: {5}{G}{W}\nType: Sorcery\nReturn up to one target artifact card, up to one target land card, and up to one target non-Aura enchantment card from your graveyard to the battlefield. They are 5/5 Elemental creatures in addition to their other types."
        }
        _ => panic!("unknown fixture {name}"),
    };
    let definition =
        ironsmith_compiler_runtime::compile_to_runtime_definition(name, block, false).unwrap();
    g.create_object_from_definition(&definition, A, zone)
}

// Bind the compiler's actual announcement slots, including empty choices and
// repeated object IDs in separate slots. Resolve through the normal stack.
fn resolve(g: &mut GameState, name: &str, x: u32, slots: &[&[ObjectId]]) {
    let spell = place(g, name, Zone::Stack);
    g.object_mut(spell).unwrap().x_value = Some(x);
    let requirements = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        g.object(spell).unwrap().spell_effect.as_deref().unwrap(),
        A,
        Some(spell),
        None,
    );
    let mut entry = StackEntry::new(spell, A);
    entry.x_value = Some(x);
    assert_eq!(slots.len(), requirements.len(), "{name}");
    for (ids, requirement) in slots.iter().zip(requirements) {
        let start = entry.targets.len();
        for id in *ids {
            let target = Target::Object(*id);
            assert!(
                requirement.legal_targets.contains(&target),
                "{name} {target:?}"
            );
            entry.targets.push(target);
        }
        entry
            .target_assignments
            .push(ironsmith::game_state::TargetAssignment {
                spec: requirement.spec,
                range: start..entry.targets.len(),
            });
    }
    g.push_to_stack(entry);
    ironsmith::game_loop::resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker).unwrap().expect_complete();
}

#[test]
fn ignition_uses_one_source_for_the_whole_table() {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    let source = super::creature(&mut g, "Source", 2, 2);
    let other = super::creature(&mut g, "Other", 3, 3);
    resolve(&mut g, "Chandra's Ignition", 0, &[&[source]]);
    assert_eq!(g.damage_on(source), 0);
    assert_eq!(g.damage_on(other), 2);
    assert_eq!(g.player(A).unwrap().life, 20);
    for opponent in [PlayerId(1), PlayerId(2)] {
        assert_eq!(g.player(opponent).unwrap().life, 18);
    }
}

#[test]
fn exchange_spells_require_a_complete_pair_before_casting() {
    let opponent = PlayerId(1);
    for name in [
        "Role Reversal",
        "Shifting Loyalties",
        "Legerdemain",
        "Political Trickery",
        "Trade the Helm",
        "Shrewd Negotiation",
    ] {
        let mut g = game();
        super::put(&mut g, "grizzly-bears", A, Zone::Battlefield);
        super::put(&mut g, "sol-ring", A, Zone::Battlefield);
        super::put(&mut g, "mountain", A, Zone::Battlefield);
        let spell = place(&mut g, name, Zone::Hand);
        let program = g.object(spell).unwrap().spell_effect.clone().unwrap();
        let can_cast = |game: &GameState| {
            ironsmith::game_loop::spell_has_legal_targets(
                game,
                program.flattened_default_effects(),
                A,
                Some(spell),
            )
        };
        assert!(!can_cast(&g), "{name} needs a second legal target");
        let partner = if name == "Political Trickery" {
            "mountain"
        } else {
            "hill-giant"
        };
        super::put(&mut g, partner, opponent, Zone::Battlefield);
        assert!(can_cast(&g), "{name} has a legal pair");
    }
}

#[test]
fn legerdemain_only_counts_the_types_named_in_its_first_clause() {
    let mut g = game();
    let opponent = PlayerId(1);
    let seat = place(&mut g, "Seat of the Synod", Zone::Battlefield);
    let mountain = super::put(&mut g, "mountain", opponent, Zone::Battlefield);
    let ring = super::put(&mut g, "sol-ring", opponent, Zone::Battlefield);
    let spell = place(&mut g, "Legerdemain", Zone::Hand);
    let requirements = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        &g,
        g.object(spell).unwrap().spell_effect.as_deref().unwrap(),
        A,
        Some(spell),
        None,
    );
    assert_eq!(requirements.len(), 2);
    let pairs = &requirements[1]
        .shared_player_group
        .as_ref()
        .unwrap()
        .pair_constraint
        .as_ref()
        .unwrap()
        .allowed_pairs;
    assert!(pairs.contains(&(Target::Object(seat), Target::Object(ring))));
    assert!(!pairs.contains(&(Target::Object(seat), Target::Object(mountain))));
    assert!(!pairs.contains(&(Target::Object(seat), Target::Object(seat))));
}

#[test]
fn optional_exchanges_bind_two_legal_endpoints_and_recheck_the_pair() {
    use ironsmith::decisions::context::{BooleanContext, TargetsContext};
    use ironsmith::events::{BeginningOfUpkeepEvent, PermanentUntappedEvent, TurnedFaceUpEvent};
    use ironsmith::game_loop::{put_triggers_on_stack_with_dm, resolve_stack_entry_with};
    use ironsmith::triggers::{TriggerEvent, TriggerQueue, check_triggers};

    struct Exchange {
        mine: ObjectId,
        theirs: ObjectId,
        partners: Vec<Target>,
        prompts: usize,
    }

    impl ironsmith::DecisionMaker for Exchange {
        fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
            true
        }

        fn decide_targets(&mut self, _: &GameState, ctx: &TargetsContext) -> Vec<Target> {
            let [slot] = ctx.requirements.as_slice() else {
                panic!("choose each endpoint once, in order");
            };
            self.prompts += 1;
            if self.prompts == 1 {
                assert!(slot.legal_targets.contains(&Target::Object(self.mine)));
                vec![Target::Object(self.mine)]
            } else {
                assert_eq!(self.prompts, 2);
                assert_eq!(slot.legal_targets, self.partners);
                vec![Target::Object(self.theirs)]
            }
        }
    }

    let opponent = PlayerId(1);
    for (name, pump) in [
        ("Spawnbroker", false),
        ("Spawnbroker", true),
        ("Puca's Mischief", false),
        ("Daring Thief", false),
        ("Chromeshell Crab", false),
    ] {
        let mut g = game();
        let mine = super::put(&mut g, "grizzly-bears", A, Zone::Battlefield);
        let theirs = super::put(&mut g, "grizzly-bears", opponent, Zone::Battlefield);
        let giant = super::put(&mut g, "hill-giant", opponent, Zone::Battlefield);
        let ring = super::put(&mut g, "sol-ring", opponent, Zone::Battlefield);
        let mut queue = TriggerQueue::new();
        g.take_pending_trigger_events();
        if name == "Spawnbroker" {
            let spell = place(&mut g, name, Zone::Stack);
            g.push_to_stack(StackEntry::new(spell, A));
            resolve_stack_entry_with(&mut g, &mut SelectFirstDecisionMaker).unwrap().expect_complete();
        } else {
            let source = place(&mut g, name, Zone::Battlefield);
            let event = match name {
                "Daring Thief" => {
                    TriggerEvent::new(PermanentUntappedEvent::new(source), Default::default())
                }
                "Chromeshell Crab" => {
                    TriggerEvent::new(TurnedFaceUpEvent::new(source, A), Default::default())
                }
                _ => TriggerEvent::new(BeginningOfUpkeepEvent::new(A), Default::default()),
            };
            for trigger in check_triggers(&g, &event) {
                queue.add(trigger);
            }
        }
        let mut partners = vec![Target::Object(theirs)];
        if matches!(name, "Daring Thief" | "Chromeshell Crab") {
            partners.push(Target::Object(giant));
        }
        if name == "Puca's Mischief" {
            partners.push(Target::Object(ring));
        }
        let mut dm = Exchange {
            mine,
            theirs,
            partners,
            prompts: 0,
        };
        put_triggers_on_stack_with_dm(&mut g, &mut queue, &mut dm).unwrap();
        assert_eq!(dm.prompts, 2, "{name}");
        assert_eq!(
            g.stack.last().unwrap().targets,
            [Target::Object(mine), Target::Object(theirs)]
        );
        let entry = g.stack.last().unwrap();
        let preview = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            &g,
            entry.ability_effects.as_ref().unwrap(),
            A,
            Some(entry.object_id),
            None,
        );
        assert_eq!(preview.len(), 2, "{name}");
        for (slot, target) in preview.iter().zip(&entry.targets) {
            assert!(slot.legal_targets.contains(target), "{name}");
        }
        if pump {
            g.add_counters(theirs, CounterType::PlusOnePlusOne, 1);
        }
        resolve_stack_entry_with(&mut g, &mut dm).unwrap().expect_complete();
        assert_eq!(
            g.controller_of_id(mine),
            Some(if pump { A } else { opponent }),
            "{name}"
        );
        assert_eq!(
            g.controller_of_id(theirs),
            Some(if pump { opponent } else { A }),
            "{name}"
        );
    }
}

#[test]
fn fight_rewards_only_excess_dealt_to_the_opposing_creature() {
    let mut g = game();
    let mine = super::creature(&mut g, "Fighter", 6, 1);
    let theirs = super::put(&mut g, "grizzly-bears", PlayerId(1), Zone::Battlefield);
    resolve(&mut g, "The Last Agni Kai", 0, &[&[mine], &[theirs]]);
    // Both fighters take excess damage. Only the four dealt to the Bears count.
    assert_eq!(g.player(A).unwrap().mana_pool.red, 4);
}

#[test]
fn thorin_offers_one_optional_damage_target_only_after_equipment_attaches() {
    use ironsmith::decisions::context::TargetsContext;
    use ironsmith::game_loop::{put_triggers_on_stack_with_dm, resolve_stack_entry_with};
    use ironsmith::object::AttachmentTarget;

    struct Choices {
        entry_targets: Vec<Target>,
        victim: ObjectId,
        deal_damage: bool,
        prompts: usize,
    }
    impl ironsmith::DecisionMaker for Choices {
        fn decide_targets(&mut self, _: &GameState, ctx: &TargetsContext) -> Vec<Target> {
            self.prompts += 1;
            if self.prompts == 1 {
                assert_eq!(ctx.requirements.len(), 2);
                return self.entry_targets.clone();
            }
            let [damage] = ctx.requirements.as_slice() else {
                panic!("expected one damage target requirement");
            };
            assert_eq!((damage.min_targets, damage.max_targets), (0, Some(1)));
            let target = Target::Object(self.victim);
            assert!(damage.legal_targets.contains(&target));
            self.deal_damage.then_some(target).into_iter().collect()
        }
    }

    for (count, deal_damage, expected_damage) in [(0, true, 0), (1, false, 0), (2, true, 5)] {
        let mut g = game();
        let host = place(&mut g, "Fugitive Wizard", Zone::Battlefield);
        let victim = super::put(&mut g, "colossal-dreadmaw", PlayerId(1), Zone::Battlefield);
        let equipment = [
            place(&mut g, "Bonesplitter", Zone::Battlefield),
            place(&mut g, "Bonesplitter", Zone::Battlefield),
        ];
        g.take_pending_trigger_events();
        let mut dm = Choices {
            entry_targets: equipment[..count]
                .iter()
                .copied()
                .chain([host])
                .map(Target::Object)
                .collect(),
            victim,
            deal_damage,
            prompts: 0,
        };
        let mut queue = ironsmith::TriggerQueue::new();
        let thorin = place(&mut g, "Thorin, Mountain-king", Zone::Stack);
        g.push_to_stack(StackEntry::new(thorin, A));
        resolve_stack_entry_with(&mut g, &mut dm).unwrap().expect_complete();
        put_triggers_on_stack_with_dm(&mut g, &mut queue, &mut dm).unwrap();
        assert_eq!(dm.prompts, 1);
        resolve_stack_entry_with(&mut g, &mut dm).unwrap().expect_complete();
        assert_eq!(dm.prompts, 1, "damage targets wait until the next trigger");
        for (index, id) in equipment.into_iter().enumerate() {
            assert_eq!(
                g.object(id).unwrap().attached_to,
                (index < count).then_some(AttachmentTarget::Object(host))
            );
        }
        put_triggers_on_stack_with_dm(&mut g, &mut queue, &mut dm).unwrap();
        assert_eq!(dm.prompts, if count == 0 { 1 } else { 2 });
        if count > 0 {
            assert_eq!(g.damage_on(victim), 0);
            resolve_stack_entry_with(&mut g, &mut dm).unwrap().expect_complete();
        }
        assert!(g.stack.is_empty());
        assert_eq!(g.damage_on(victim), expected_damage);
    }
}

#[test]
fn return_clauses_resolve_each_announced_slot_including_an_empty_one() {
    for return_sorcery in [false, true] {
        let mut g = game();
        let bolt = place(&mut g, "Lightning Bolt", Zone::Graveyard);
        let divination = place(&mut g, "Divination", Zone::Graveyard);
        let bolt_key = g.object(bolt).unwrap().stable_id;
        let divination_key = g.object(divination).unwrap().stable_id;
        let sorceries = [divination];
        resolve(
            &mut g,
            "Pull from the Deep",
            0,
            &[&[bolt], if return_sorcery { &sorceries } else { &[] }],
        );
        assert_eq!(
            g.object(g.find_object_by_stable_id(bolt_key).unwrap())
                .unwrap()
                .zone,
            Zone::Hand
        );
        let expected = if return_sorcery {
            Zone::Hand
        } else {
            Zone::Graveyard
        };
        assert_eq!(
            g.object(g.find_object_by_stable_id(divination_key).unwrap())
                .unwrap()
                .zone,
            expected
        );
    }
}

#[test]
fn returning_one_card_for_two_legal_target_clauses_finishes_the_spell() {
    let mut g = game();
    let wizard = place(&mut g, "Fugitive Wizard", Zone::Graveyard);
    let key = g.object(wizard).unwrap().stable_id;
    resolve(&mut g, "Thwart the Grave", 0, &[&[wizard], &[wizard]]);
    assert_eq!(
        g.object(g.find_object_by_stable_id(key).unwrap())
            .unwrap()
            .zone,
        Zone::Battlefield
    );
}

#[test]
fn conditional_animation_checks_the_incoming_creature_and_the_original_graveyard_card() {
    for (x, watcher, expected) in [
        (5, "Containment Priest", Zone::Battlefield),
        (6, "Containment Priest", Zone::Exile),
        (6, "Grafdigger's Cage", Zone::Battlefield),
    ] {
        let mut g = game();
        place(&mut g, watcher, Zone::Battlefield);
        let ring = place(&mut g, "Sol Ring", Zone::Graveyard);
        let key = g.object(ring).unwrap().stable_id;
        resolve(&mut g, "Dance of the Manse", x, &[&[ring]]);
        let id = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.object(id).unwrap().zone, expected, "{watcher} X={x}");
        assert_eq!(
            g.current_has_card_type(id, CardType::Creature),
            x >= 6 && expected == Zone::Battlefield
        );
    }
}

#[test]
fn entry_power_determines_which_abilities_trigger() {
    let mut g = game();
    let mentor = place(&mut g, "Mentor of the Meek", Zone::Battlefield);
    let bond = place(&mut g, "Elemental Bond", Zone::Battlefield);
    place(&mut g, "Colossal Dreadmaw", Zone::Graveyard);
    g.take_pending_trigger_events();
    resolve(&mut g, "Storm of Souls", 0, &[]);
    let mut triggers = ironsmith::TriggerQueue::new();
    ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut triggers).unwrap();
    assert_eq!(
        triggers
            .entries
            .iter()
            .filter(|e| e.source == mentor)
            .count(),
        1
    );
    assert_eq!(
        triggers.entries.iter().filter(|e| e.source == bond).count(),
        0
    );
}

#[test]
fn animated_anthem_enters_as_a_mutant_using_biomancers_pre_entry_power() {
    let mut g = game();
    place(&mut g, "Opalescence", Zone::Battlefield);
    let biomancer = place(&mut g, "Master Biomancer", Zone::Battlefield);
    let anthem = place(&mut g, "Glorious Anthem", Zone::Hand);
    let key = g.object(anthem).unwrap().stable_id;
    resolve(&mut g, "Show and Tell", 0, &[]);
    let id = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(g.current_power(biomancer), Some(3));
    assert!(g.current_has_subtype(id, Subtype::Mutant));
    assert_eq!(g.counter_count(id, CounterType::PlusOnePlusOne), 2);
}

#[test]
fn phased_out_grant_sources_stop_modifying_activation_rules() {
    let mut g = game();
    let shikari = place(&mut g, "Leonin Shikari", Zone::Battlefield);
    let equipment = place(&mut g, "Bonesplitter", Zone::Battlefield);
    let refueler = place(&mut g, "Elvish Refueler", Zone::Battlefield);
    let launcher = place(&mut g, "Camera Launcher", Zone::Battlefield);
    let exhaust = g
        .object(launcher)
        .unwrap()
        .abilities_vec()
        .iter()
        .position(
            |a| matches!(&a.kind, ironsmith::AbilityKind::Activated(a) if a.is_exhaust_ability()),
        )
        .unwrap();
    g.record_ability_activation(launcher, exhaust);
    g.next_turn();
    g.next_turn();
    assert!(g.exhaust_ability_activated(launcher, exhaust));
    g.turn.active_player = A;
    g.turn.phase = ironsmith::Phase::FirstMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
    for symbol in [ironsmith::ManaSymbol::Red, ironsmith::ManaSymbol::Colorless] {
        g.player_mut(A).unwrap().mana_pool.add(symbol, 10);
    }
    let can_activate = |g: &GameState, permanent| {
        ironsmith::compute_legal_actions(g, A).unwrap()
        .iter().any(|a| matches!(a, ironsmith::LegalAction::ActivateAbility { source, .. } if *source == permanent))
    };
    assert!(can_activate(&g, launcher));
    g.phase_out(refueler);
    assert!(!can_activate(&g, launcher));
    g.turn.active_player = PlayerId(1);
    assert!(can_activate(&g, equipment));
    g.phase_out(shikari);
    assert!(!can_activate(&g, equipment));
}

#[test]
fn adding_a_creature_subtype_waits_for_animation_in_layer_four() {
    let mut g = game();
    place(&mut g, "March of the Machines", Zone::Battlefield);
    place(&mut g, "Master Biomancer", Zone::Battlefield);
    let relic = place(&mut g, "Rusted Relic", Zone::Hand);
    let key = g.object(relic).unwrap().stable_id;
    resolve(&mut g, "Show and Tell", 0, &[]);
    let id = g.find_object_by_stable_id(key).unwrap();
    assert!(g.current_has_card_type(id, CardType::Creature));
    assert!(g.current_has_subtype(id, Subtype::Mutant));
    assert!(!g.current_has_subtype(id, Subtype::Golem));
}

#[test]
fn printed_arrival_descriptions_compile_into_every_corresponding_move() {
    use ironsmith::effect::Effect;
    use ironsmith::effects::MoveToZoneEffect;
    type Entry = ironsmith_core::effect::BattlefieldEntryTypeChanges;
    fn collect(effect: &Effect, entries: &mut Vec<Entry>) {
        if let Some(movement) = effect.downcast_ref::<MoveToZoneEffect>()
            && movement.zone == Zone::Battlefield
        {
            entries.push(
                movement
                    .entry_type_changes
                    .clone()
                    .expect("entry description"),
            );
        }
        effect.visit_child_effects(&mut |child| collect(child, entries));
    }
    for (name, moves, subtype, pt, minimum_x) in [
        (
            "Abuelo's Awakening",
            1,
            Some(Subtype::Spirit),
            Some((1, 1)),
            None,
        ),
        (
            "Afterlife from the Loam",
            1,
            Some(Subtype::Zombie),
            None,
            None,
        ),
        (
            "Call a Surprise Witness",
            1,
            Some(Subtype::Spirit),
            None,
            None,
        ),
        ("Dance of the Manse", 1, None, Some((4, 4)), Some(6)),
        ("Ever After", 1, Some(Subtype::Zombie), None, None),
        ("Ghouls' Night Out", 1, Some(Subtype::Zombie), None, None),
        (
            "Relive the Past",
            3,
            Some(Subtype::Elemental),
            Some((5, 5)),
            None,
        ),
        (
            "Storm of Souls",
            1,
            Some(Subtype::Spirit),
            Some((1, 1)),
            None,
        ),
    ] {
        let mut g = game();
        let spell = place(&mut g, name, Zone::Hand);
        let mut entries = Vec::new();
        for effect in g
            .object(spell)
            .unwrap()
            .spell_effect
            .as_ref()
            .unwrap()
            .flattened_default_effects()
        {
            collect(effect, &mut entries);
        }
        assert_eq!(entries.len(), moves, "{name}");
        for entry in entries {
            assert!(
                subtype.is_none_or(|t| entry.added_subtypes.contains(&t)),
                "{name}"
            );
            assert_eq!(entry.base_power_toughness, pt, "{name}");
            assert_eq!(entry.minimum_x, minimum_x, "{name}");
        }
    }
}
