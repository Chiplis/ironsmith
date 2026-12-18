use super::*;

fn stamped_activation_identity(definition: [u8; 32]) -> String {
    let hex = definition.iter().map(|byte| format!("{byte:02x}")).collect::<String>();
    format!("activated:definition:{hex}")
}

/// Triggered automation preferences key on the compiler's authored
/// occurrence stamp, never on the runtime acquisition identity: acquisition
/// hashes the host's per-incarnation ObjectId (CR 400.7), so a card that
/// leaves and returns to a zone would otherwise lose every saved preference.
/// Unstamped triggers already use the host-free structural identity.
pub(super) fn triggered_automation_identity(
    effects: Option<&ironsmith::resolution::ResolutionProgram>,
    fallback: Option<ironsmith::triggers::TriggerIdentity>,
) -> Option<String> {
    if let Some(definition) = effects.and_then(|effects| effects.retained_trigger_definition()) {
        let hex = definition.0.iter().map(|byte| format!("{byte:02x}")).collect::<String>();
        return Some(format!("trigger:definition:{hex}"));
    }
    fallback.map(|identity| format!("trigger:{}", identity.0))
}

pub(super) fn activated_automation_identity(
    ability: &ironsmith::ability::ActivatedAbility,
    index: usize,
) -> String {
    if let Some(definition) = ability.effects.activation_definition {
        return stamped_activation_identity(definition.0);
    }
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    // Include costs, timing and choices, not just the effects they resolve.
    format!("{ability:?}").hash(&mut hash);
    format!("activated:{index}:{}", hash.finish())
}

fn stack_activation_automation_identity(entry: &StackEntry, source: Option<&ironsmith::object::Object>) -> Option<String> {
    if let Some(definition) = entry.activation_definition.or_else(|| entry.ability_effects.as_ref()
        .and_then(|effects| effects.activation_definition)) {
        return Some(stamped_activation_identity(definition.0));
    }
    let index = entry.ability_index?;
    // Payment may sacrifice the source or modal selection may narrow its
    // effects. Match the complete definition captured at activation instead.
    let ability = entry.source_snapshot.as_ref().and_then(|snapshot| snapshot.abilities.get(index))
        .or_else(|| source.and_then(|source| source.abilities.get(index)))?;
    let ironsmith::ability::AbilityKind::Activated(activated) = &ability.kind else { return None; };
    Some(activated_automation_identity(activated, index))
}

const DETERMINISTIC_MATCH_SEED_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const DETERMINISTIC_MATCH_SEED_PRIME: u64 = 0x0000_0100_0000_01b3;

fn mix_match_seed_bytes(seed: &mut u64, bytes: &[u8]) {
    for &byte in bytes {
        *seed ^= byte as u64;
        *seed = seed.wrapping_mul(DETERMINISTIC_MATCH_SEED_PRIME);
    }
    *seed ^= 0xff;
    *seed = seed.wrapping_mul(DETERMINISTIC_MATCH_SEED_PRIME);
}

fn mix_match_seed_str(seed: &mut u64, value: &str) {
    mix_match_seed_bytes(seed, value.as_bytes());
}

fn mix_match_seed_u64(seed: &mut u64, value: u64) {
    mix_match_seed_bytes(seed, &value.to_le_bytes());
}

pub(super) fn deterministic_match_seed(
    player_names: &[String],
    starting_life: i32,
    format: MatchFormatInput,
    decks: Option<&[Vec<String>]>,
    commanders: Option<&[Vec<String>]>,
    opening_hand_size: usize,
) -> u64 {
    let mut seed = DETERMINISTIC_MATCH_SEED_OFFSET;
    mix_match_seed_str(&mut seed, "ironsmith-match-seed-v1");
    mix_match_seed_str(
        &mut seed,
        match format {
            MatchFormatInput::Normal => "normal",
            MatchFormatInput::FreeForAll => "free_for_all",
            MatchFormatInput::GrandMelee => "grand_melee",
            MatchFormatInput::TeamVsTeam => "team_vs_team",
            MatchFormatInput::Emperor => "emperor",
            MatchFormatInput::TwoHeadedGiant => "two_headed_giant",
            MatchFormatInput::AlternatingTeams => "alternating_teams",
            MatchFormatInput::Ante => "ante",
            MatchFormatInput::Planechase => "planechase",
            MatchFormatInput::Vanguard => "vanguard",
            MatchFormatInput::Archenemy => "archenemy",
            MatchFormatInput::SupervillainRumble => "supervillain_rumble",
            MatchFormatInput::ArchenemyCommander => "archenemy_commander",
            MatchFormatInput::ConspiracyDraft => "conspiracy_draft",
            MatchFormatInput::CommanderDraft => "commander_draft",
            MatchFormatInput::Commander => "commander",
            MatchFormatInput::PauperCommander => "pauper_commander",
            MatchFormatInput::Brawl => "brawl",
        },
    );
    mix_match_seed_u64(&mut seed, starting_life as i64 as u64);
    mix_match_seed_u64(&mut seed, opening_hand_size as u64);
    mix_match_seed_u64(&mut seed, player_names.len() as u64);
    for name in player_names {
        mix_match_seed_str(&mut seed, name);
    }

    if let Some(decks) = decks {
        mix_match_seed_u64(&mut seed, decks.len() as u64);
        for deck in decks {
            mix_match_seed_u64(&mut seed, deck.len() as u64);
            for card_name in deck {
                mix_match_seed_str(&mut seed, card_name);
            }
        }
    }

    if let Some(commanders) = commanders {
        mix_match_seed_u64(&mut seed, commanders.len() as u64);
        for commander_list in commanders {
            mix_match_seed_u64(&mut seed, commander_list.len() as u64);
            for commander_name in commander_list {
                mix_match_seed_str(&mut seed, commander_name);
            }
        }
    }

    if seed == 0 {
        0x9e37_79b9_7f4a_7c15
    } else {
        seed
    }
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct StackObjectSnapshot {
    pub(super) owner: Option<u8>,
    pub(super) source_kind: Option<&'static str>,
    pub(super) id: u64,
    pub(super) inspect_object_id: Option<u64>,
    /// The id a targeting decision names for this stack object. An ability
    /// has its own stack id, distinct from its source's object id.
    pub(super) target_object_id: Option<u64>,
    pub(super) stable_id: Option<u64>,
    pub(super) source_stable_id: Option<u64>,
    pub(super) controller: u8,
    pub(super) name: String,
    pub(super) mana_cost: Option<String>,
    /// Current spell colors; Some(empty) means colorless, None means unavailable.
    pub(super) colors: Option<Vec<&'static str>>,
    pub(super) effect_text: Option<String>,
    /// "Triggered", "Activated", or null for spells.
    pub(super) ability_kind: Option<String>,
    /// Compiled text of the specific ability effects (for inspector display).
    pub(super) ability_text: Option<String>,
    /// Full source ability, including its activation cost or trigger condition.
    pub(super) source_ability_text: Option<String>,
    /// Structural identity used by local ability automation preferences.
    pub(super) automation_identity: Option<String>,
    pub(super) targets: Vec<TargetChoiceView>,
}

// Resolve identity against the captured abilities first: the source may have
// transformed, lost abilities, or left play since this entry was created.
fn stack_source_ability_text(
    entry: &ironsmith::game_state::StackEntry,
    source: Option<&ironsmith::object::Object>,
) -> Option<String> {
    let abilities = entry
        .source_snapshot
        .as_ref()
        .map(|snapshot| snapshot.abilities.as_slice())
        .or_else(|| source.map(|object| object.abilities.as_slice()))?;
    let index = if let Some(identity) = entry.trigger_identity {
        abilities.iter().position(|ability| {
            matches!(&ability.kind,
            ironsmith::ability::AbilityKind::Triggered(triggered)
                if ironsmith::triggers::compute_trigger_identity(triggered) == identity)
        })
    } else {
        entry.ability_index.filter(|&index| {
            abilities.get(index).is_some_and(|ability| {
                matches!(ability.kind, ironsmith::ability::AbilityKind::Activated(_))
            })
        })
    }
    .or_else(|| {
        // Opening-hand actions are static abilities which schedule a delayed
        // trigger. Its identity is not that of a printed triggered ability.
        // Recover the authored line from the matching scheduled program, never
        // from an unrelated trigger (such as the source's cast ability).
        entry.triggering_event.as_ref()?;
        let effects = entry.ability_effects.as_ref()?;
        let mut matches = abilities.iter().enumerate().filter_map(|(index, ability)| {
            let ironsmith::ability::AbilityKind::Static(ability) = &ability.kind else {
                return None;
            };
            ability
                .pregame_action_effects()?
                .iter()
                .any(|effect| {
                    effect
                        .downcast_ref::<ironsmith::effects::ScheduleDelayedTriggerEffect>()
                        .is_some_and(|schedule| &schedule.effects == effects)
                })
                .then_some(index)
        });
        let index = matches.next()?;
        // Ambiguous programs cannot identify a specific printed line.
        matches.next().is_none().then_some(index)
    })?;
    let (compiled, labels): (&str, &[String]) = match (entry.source_snapshot.as_ref(), source) {
        (Some(snapshot), _) => (
            snapshot.compiled_card_text.as_str(),
            snapshot.ability_labels.as_slice(),
        ),
        (None, Some(object)) => (
            object.compiled_card_text.as_ref(),
            object.ability_labels.as_slice(),
        ),
        (None, None) => return None,
    };
    // Calculated abilities can omit printed keyword statics or include grants.
    // Their slot is not a printed-label index; use the captured origin instead.
    if let Some(origin) = entry.source_snapshot.as_ref()
        .and_then(|snapshot| snapshot.ability_origins.as_ref())
        .and_then(|origins| origins.get(index))
    {
        if let ironsmith::continuous::AbilityOrigin::Printed(printed_index) = origin {
            if let Some(label) = labels.get(*printed_index)
                .and_then(|line| normalize_stack_display_text(line))
            {
                return Some(label);
            }
        }
        return normalize_stack_display_text(
            &ironsmith::runtime_display::ability_surface_text(&abilities[index]),
        );
    }
    // The captured labels name the line each ability came from; the card
    // text is indexed directly only when it has exactly one line per ability.
    ironsmith::runtime_display::aligned_ability_label(labels, compiled, abilities.len(), index)
        .as_deref()
        .and_then(normalize_stack_display_text)
        .or_else(|| {
            normalize_stack_display_text(&ironsmith::runtime_display::ability_surface_text(
                &abilities[index],
            ))
        })
}

pub(super) fn build_stack_object_snapshot(
    game: &GameState,
    perspective: PlayerId,
    viewed_cards: Option<&ActiveViewedCards>,
    entry: &ironsmith::game_state::StackEntry,
) -> StackObjectSnapshot {
    let obj = game.object(entry.object_id);
    let source_kind = if entry.is_ability && obj.is_none() {
        match entry.object_id.0 {
            0 => Some("monarch"),
            value if value == u64::MAX - 1 => Some("initiative"),
            u64::MAX => Some("ring"),
            value
                if game
                    .players
                    .iter()
                    .any(|player| value == u64::MAX - 0x1_0000 - u64::from(player.id.0)) =>
            {
                Some("dungeon_room")
            }
            _ => None,
        }
    } else {
        None
    };
    let source_obj = entry
        .source_stable_id
        .and_then(|stable_id| game.find_object_by_stable_id(stable_id))
        .and_then(|id| game.object(id));
    let id = if entry.is_ability {
        let provenance_id = entry.provenance.raw();
        if provenance_id != 0 {
            provenance_id.saturating_mul(2).saturating_add(1)
        } else if entry.object_id.0 > JS_SAFE_INTEGER_MAX {
            // Rules sources (initiative, Ring, dungeon rooms) use u64
            // sentinels, not card ids. A stacked ability has its own safe id;
            // queued previews receive their display id from the caller.
            entry
                .ability_id
                .map(|id| id.0)
                .unwrap_or_else(|| pending_stack_preview_id(0))
        } else {
            entry.object_id.0.saturating_mul(2).saturating_add(1)
        }
    } else {
        entry.object_id.0.saturating_mul(2)
    };
    // Synthetic rules sources have no card to inspect. Do not expose their
    // internal u64 sentinels as JavaScript card identities.
    let source_stable_id = entry
        .source_stable_id
        .map(|stable_id| stable_id.0.0)
        .filter(|id| *id <= JS_SAFE_INTEGER_MAX);
    let target_object_id = Some(entry.target_id().0).filter(|id| *id <= JS_SAFE_INTEGER_MAX);
    let inspect_object_id = if entry.is_ability {
        source_obj.or(obj).map(|object| object.id.0)
    } else {
        obj.or(source_obj).map(|object| object.id.0)
    };
    let stable_id = obj.or(source_obj).map(|o| o.stable_id.0.0);
    let name = obj
        .map(|o| o.name.to_string())
        .or_else(|| source_obj.map(|o| o.name.to_string()))
        .or_else(|| entry.source_name.clone())
        .unwrap_or_else(|| format!("Object#{}", entry.object_id.0));
    let targets = entry
        .targets
        .iter()
        .enumerate()
        .map(|(index, target)| {
            target_choice_view(game, perspective, viewed_cards, None, index, target)
        })
        .collect();

    if entry.is_ability {
        let ability_kind = if entry.triggering_event.is_some() {
            "Triggered"
        } else {
            "Activated"
        };
        let source_ability_text = stack_source_ability_text(entry, source_obj.or(obj));
        // The ability's own printed line describes it best; only an ability
        // with no printed line falls back to a summary of its effects.
        let ability_text = source_ability_text
            .clone()
            .or_else(|| stack_entry_ability_text(game, entry, obj));
        StackObjectSnapshot {
            owner: Some(entry.controller.0),
            source_kind,
            id,
            inspect_object_id,
            target_object_id,
            stable_id,
            source_stable_id,
            controller: entry.controller.0,
            name,
            mana_cost: None,
            colors: None,
            effect_text: None,
            ability_kind: Some(ability_kind.to_string()),
            automation_identity: entry.trigger_identity
                .and_then(|identity| triggered_automation_identity(entry.ability_effects.as_ref(), Some(identity)))
                .or_else(|| stack_activation_automation_identity(entry, source_obj.or(obj))),
            source_ability_text,
            ability_text,
            targets,
        }
    } else {
        let effect_text = if let Some(o) = obj.or(source_obj) {
            let lines: Vec<_> = o
                .compiled_card_text
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .collect();
            if lines.is_empty() {
                None
            } else {
                Some(lines.join("; "))
            }
        } else {
            None
        };
        StackObjectSnapshot {
            owner: obj.or(source_obj).map(|object| object.owner.0),
            source_kind,
            id,
            inspect_object_id,
            target_object_id,
            stable_id,
            source_stable_id,
            controller: entry.controller.0,
            name,
            mana_cost: obj
                .or(source_obj)
                .and_then(|o| o.mana_cost.as_ref().map(|mc| mc.to_oracle())),
            colors: obj.or(source_obj).map(|object| {
                ui_snapshot::color_names(
                    game.current_characteristics(object.id)
                        .map(|chars| chars.colors)
                        .unwrap_or_else(|| object.colors()),
                )
            }),
            effect_text,
            ability_kind: None,
            ability_text: None,
            source_ability_text: None,
            automation_identity: None,
            targets,
        }
    }
}

pub(super) fn pending_stack_preview_id(index: usize) -> u64 {
    JS_SAFE_INTEGER_MAX
        .saturating_sub(100_000)
        .saturating_sub(index as u64)
}

pub(super) fn insert_pending_stack_object_snapshots(
    snapshot: &mut GameSnapshot,
    stack_objects: Vec<StackObjectSnapshot>,
) {
    if stack_objects.is_empty() {
        return;
    }

    let preview_names =
        stack_objects
            .iter()
            .map(|stack_object| match stack_object.ability_kind.as_deref() {
                Some(kind) => format!("{} ({kind})", stack_object.name),
                None => stack_object.name.clone(),
            });

    snapshot.stack_preview.splice(0..0, preview_names);
    let count = stack_objects.len();
    snapshot.stack_objects.splice(0..0, stack_objects);
    snapshot.stack_size += count;
}

#[cfg(test)]
mod source_ability_tests {
    use super::*;
    use ironsmith::effect::Effect;
    use ironsmith::game_state::StackEntry;
    use ironsmith::snapshot::ObjectSnapshot;
    use ironsmith_registry_test::compile_to_runtime_definition;

    #[test]
    fn inspector_automation_excludes_mana_and_static_abilities() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let definition = compile_to_runtime_definition("Automation Fixture",
            "Type: Artifact\n{T}: Add {G}.\n{2}: Draw a card.\nYou have no maximum hand size.", false).unwrap();
        let source = game.create_object_from_definition(&definition, alice, Zone::Battlefield);
        let preferences = crate::ui_snapshot::build_object_details_snapshot(&game, source, None)
            .unwrap().ability_preferences;
        assert_eq!(preferences.len(), 1);
        assert_eq!(preferences[0]["ability_kind"], "Activated");
    }

    #[test]
    fn synthetic_trigger_sources_are_safe_for_javascript_snapshots() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        for (raw, name, kind) in [
            (u64::MAX - 1, "The Initiative", "initiative"),
            (u64::MAX, "The Ring", "ring"),
            (u64::MAX - 0x1_0000, "Secret Entrance", "dungeon_room"),
        ] {
            let source = ObjectId::from_raw(raw);
            let pending = StackEntry::ability(source, alice, vec![Effect::draw(1)])
                .with_source_info(source.into(), name.into());
            let preview = build_stack_object_snapshot(&game, alice, None, &pending);
            assert_eq!(preview.target_object_id, None);
            assert_eq!(preview.source_stable_id, None);
            assert!(preview.id <= JS_SAFE_INTEGER_MAX);
            game.push_to_stack(pending);
            let entry = game.stack.last().unwrap();
            let snapshot = build_stack_object_snapshot(&game, alice, None, entry);
            assert_eq!(snapshot.name, name);
            assert_eq!(snapshot.source_kind, Some(kind));
            assert_eq!(snapshot.inspect_object_id, None);
            assert_eq!(snapshot.source_stable_id, None);
            assert_eq!(snapshot.target_object_id, Some(entry.target_id().0));
            // serde_json accepts all u64s; the browser's serializer only accepts
            // exact JS integers. Check every numeric field against that limit.
            let value = serde_json::to_value(&snapshot).unwrap();
            for (field, value) in value.as_object().unwrap() {
                if let Some(number) = value.as_u64() {
                    assert!(number <= JS_SAFE_INTEGER_MAX, "{name}: {field}={number}");
                }
            }
        }
    }

    #[test]
    fn trigger_automation_identity_survives_source_zone_changes() {
        // A rule saved for a graveyard trigger must still match after the card
        // returns to hand and goes back to the graveyard as a new object.
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let definition = compile_to_runtime_definition(
            "Zone Identity Fixture",
            "Type: Creature — Human\nPower/Toughness: 1/1\nWhenever an artifact you control enters, you may return this card from your graveyard to your hand.",
            false,
        ).expect("fixture should compile");
        let first = game.create_object_from_definition(&definition, alice, Zone::Graveyard);
        let view = |game: &GameState, object: ObjectId| {
            let obj = game.object(object).unwrap();
            // Live triggers read calculated abilities, which bind the host.
            let abilities = game.current_characteristics(object).unwrap().abilities.to_vec();
            let ironsmith::ability::AbilityKind::Triggered(triggered) = &abilities[0].kind
            else { panic!("expected triggered ability"); };
            assert!(triggered.effects.retained_trigger_definition().is_some(), "printed trigger is stamped");
            let entry = StackEntry::ability(object, alice, triggered.effects.clone())
                .with_source_stable_id(obj.stable_id)
                .with_trigger_identity(ironsmith::triggers::compute_trigger_identity(triggered));
            let snapshot = build_stack_object_snapshot(game, alice, None, &entry);
            let preferences = crate::ui_snapshot::build_object_details_snapshot(game, object, None)
                .unwrap().ability_preferences;
            assert_eq!(preferences[0]["automation_identity"], snapshot.automation_identity.clone().unwrap(),
                "inspector and stack keys agree");
            (snapshot.source_stable_id, snapshot.automation_identity.unwrap(),
                ironsmith::triggers::compute_trigger_identity(triggered))
        };
        let (first_stable, first_identity, first_acquisition) = view(&game, first);
        let in_hand = game.move_object(first, Zone::Hand, ironsmith::events::cause::EventCause::effect()).expect("move to hand");
        let second = game.move_object(in_hand, Zone::Graveyard, ironsmith::events::cause::EventCause::effect()).expect("move to graveyard");
        assert_ne!(first, second, "zone changes create a new object (CR 400.7)");
        let (second_stable, second_identity, second_acquisition) = view(&game, second);
        assert_ne!(first_acquisition, second_acquisition,
            "acquisition identity is per incarnation; automation must not use it");
        assert_eq!(first_stable, second_stable);
        assert_eq!(first_identity, second_identity);
    }

    #[test]
    fn stack_source_ability_text_preserves_identity_and_captured_source() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let definition = compile_to_runtime_definition(
        "Ability Identity Fixture",
        "Type: Artifact\n{1}: Draw a card.\n{2}: Draw a card.\nWhenever you gain life, draw a card.",
        false,
    ).expect("fixture should compile");
        let source = game.create_object_from_definition(&definition, alice, Zone::Battlefield);
        let captured = ObjectSnapshot::from_object(game.object(source).unwrap(), &game);
        let expected = ironsmith::runtime_display::compiled_text_lines(
            &game.object(source).unwrap().to_card_definition(),
        );
        assert_eq!(expected.len(), 3);
        let ironsmith::ability::AbilityKind::Activated(first_ability) = &captured.abilities[0].kind else { panic!("activated"); };
        let ironsmith::ability::AbilityKind::Activated(second_ability) = &captured.abilities[1].kind else { panic!("activated"); };
        assert_ne!(activated_automation_identity(first_ability, 0),
            activated_automation_identity(second_ability, 0), "costs distinguish otherwise identical abilities");
        let first = StackEntry::ability(source, alice, first_ability.effects.clone())
            .with_activation_definition(first_ability.effects.activation_definition)
            .with_source_stable_id(captured.stable_id)
            .with_ability_index(0)
            .with_source_snapshot(captured.clone());
        let second = StackEntry::ability(source, alice, second_ability.effects.clone())
            .with_activation_definition(second_ability.effects.activation_definition)
            .with_source_stable_id(captured.stable_id)
            .with_ability_index(1)
            .with_source_snapshot(captured.clone());
        let preferences = crate::ui_snapshot::build_object_details_snapshot(&game, source, None)
            .unwrap().ability_preferences;
        assert_eq!(preferences.len(), 3);
        // The source no longer has the abilities that were activated.
        game.object_mut(source).unwrap().abilities = Default::default();
        let first_view = build_stack_object_snapshot(&game, alice, None, &first);
        let second_view = build_stack_object_snapshot(&game, alice, None, &second);
        assert_eq!(preferences[0]["automation_identity"], first_view.automation_identity.clone().unwrap());
        assert_eq!(preferences[1]["automation_identity"], second_view.automation_identity.clone().unwrap());
        assert_eq!(preferences[0]["source_stable_id"], first_view.source_stable_id.unwrap());
        // Resolution choices can narrow effects and the source can lose its
        // abilities; neither changes the retained definition used by automation.
        {
            let mut narrowed = first.clone();
            narrowed.ability_effects = Some(vec![Effect::draw(7)].into());
            assert_eq!(first_view.automation_identity,
                build_stack_object_snapshot(&game, alice, None, &narrowed).automation_identity);
        }
        assert_ne!(first_view.automation_identity, second_view.automation_identity);
        assert_eq!(first_view.automation_identity,
            build_stack_object_snapshot(&game, alice, None, &first).automation_identity);
        assert_eq!(
            first_view.source_ability_text.as_deref(),
            Some(expected[0].as_str())
        );
        assert_eq!(
            second_view.source_ability_text.as_deref(),
            Some(expected[1].as_str())
        );
        let ironsmith::ability::AbilityKind::Triggered(triggered) = &captured.abilities[2].kind
        else {
            panic!("expected third ability to be triggered");
        };
        let trigger = StackEntry::ability(source, alice, triggered.effects.clone())
            .with_source_stable_id(captured.stable_id)
            .with_trigger_identity(ironsmith::triggers::compute_trigger_identity(triggered))
            .with_source_snapshot(captured);
        let trigger_view = build_stack_object_snapshot(&game, alice, None, &trigger);
        assert!(trigger_view.automation_identity.as_ref().unwrap().starts_with("trigger:"));
        assert!(trigger_view.automation_identity.as_ref().unwrap().starts_with("trigger:definition:"),
            "compiled triggers key on their authored occurrence stamp");
        assert_eq!(preferences[2]["automation_identity"], trigger_view.automation_identity.clone().unwrap());
        assert_eq!(preferences[2]["source_stable_id"], trigger_view.source_stable_id.unwrap());
        assert!(crate::ui_snapshot::build_object_details_snapshot(&game, source, None)
            .unwrap().ability_preferences.is_empty(), "ability loss removes inspector preferences");
        assert_eq!(
            trigger_view.source_ability_text.as_deref(),
            Some(expected[2].as_str())
        );
        assert_eq!(
            stack_source_ability_text(&second, None).as_deref(),
            Some(expected[1].as_str())
        );
        assert_eq!(
            serde_json::to_value(&second_view).unwrap()["source_ability_text"],
            expected[1]
        );
        let unknown = StackEntry::ability(source, alice, Vec::new());
        assert!(
            build_stack_object_snapshot(&game, alice, None, &unknown)
                .source_ability_text
                .is_none()
        );
    }
}
