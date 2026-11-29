use crate::cards::builders::{
    CardTextError, DamageBySpec, EffectAst, ReferenceImports, TagKey, TriggerSpec,
};
use crate::effect::{Effect, EventValueSpec};
use crate::filter::ObjectRef;
use crate::model::ast::TriggerIntroSurfaceAst;
use crate::target::{ChooseSpec, ObjectFilter, PlayerFilter};
use crate::triggers::Trigger;

use super::LoweredEffects;

fn after_exact_prefix<'a>(value: &'a str, prefix: &str) -> Option<&'a str> {
    value.starts_with(prefix).then(|| &value[prefix.len()..])
}

fn one_or_more_subject_description(filter: &crate::target::ObjectFilter) -> String {
    fn has_subtype_named(filter: &crate::target::ObjectFilter, word: &str) -> bool {
        filter
            .subtypes
            .iter()
            .any(|subtype| subtype.to_string().eq_ignore_ascii_case(word))
            || filter
                .any_of
                .iter()
                .any(|branch| has_subtype_named(branch, word))
    }

    let pluralize_word = |word: &str| {
        let lower = word.to_ascii_lowercase();
        let plural = match lower.as_str() {
            "elf" => "elves".to_string(),
            "dwarf" => "dwarves".to_string(),
            "wolf" => "wolves".to_string(),
            "werewolf" => "werewolves".to_string(),
            "mouse" => "mice".to_string(),
            "plains" | "urzas" | "myr" | "merfolk" | "equipment" => word.to_string(),
            _ if lower.ends_with('y')
                && lower.len() > 1
                && !matches!(
                    lower.as_bytes().get(lower.len() - 2).copied(),
                    Some(b'a' | b'e' | b'i' | b'o' | b'u')
                ) =>
            {
                format!("{}ies", &word[..word.len() - 1])
            }
            _ if lower.ends_with('s')
                || lower.ends_with('x')
                || lower.ends_with('z')
                || lower.ends_with("ch")
                || lower.ends_with("sh") =>
            {
                format!("{word}es")
            }
            _ => format!("{word}s"),
        };
        if word.chars().next().is_some_and(char::is_uppercase) {
            let mut chars = plural.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        } else {
            plural
        }
    };
    let description = filter
        .description()
        .split_whitespace()
        .map(|word| {
            let bare_word = word.trim_end_matches(',');
            let punctuation = &word[bare_word.len()..];
            let is_subtype = has_subtype_named(filter, bare_word);
            if is_subtype
                || matches!(
                    bare_word,
                    "artifact"
                        | "battle"
                        | "card"
                        | "creature"
                        | "enchantment"
                        | "land"
                        | "permanent"
                        | "planeswalker"
                        | "player"
                        | "source"
                        | "spell"
                        | "token"
                )
            {
                format!("{}{punctuation}", pluralize_word(bare_word))
            } else {
                word.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let description = after_exact_prefix(&description, "a ")
        .or_else(|| after_exact_prefix(&description, "an "))
        .unwrap_or(&description);
    let description = if filter.other {
        after_exact_prefix(description, "another ")
            .map(|rest| format!("other {rest}"))
            .unwrap_or_else(|| description.to_string())
    } else {
        description.to_string()
    };
    format!("one or more {description}")
}

fn describe_source_and_or_one_or_more_other_enters(
    left: &TriggerSpec,
    right: &TriggerSpec,
) -> Option<String> {
    fn pair<'a>(
        source: &'a TriggerSpec,
        others: &'a TriggerSpec,
    ) -> Option<(
        &'a crate::target::SourceReferenceSurface,
        &'a crate::target::ObjectFilter,
    )> {
        let TriggerSpec::ThisEntersBattlefieldWithSurface {
            surface,
            subject_number: ironsmith_core::trigger_model::TriggerSubjectNumber::Singular,
            origin_condition: source_origin,
        } = source
        else {
            return None;
        };
        let TriggerSpec::EntersBattlefieldOneOrMore {
            filter,
            cause_filter: None,
            origin_condition: other_origin,
        } = others
        else {
            return None;
        };
        (source_origin == other_origin
            && filter.other
            && filter.union_connective() == crate::filter::ObjectFilterUnionConnective::AndOr)
            .then_some((surface, filter))
    }

    let (surface, filter) = pair(left, right).or_else(|| pair(right, left))?;
    Some(format!(
        "Whenever {} and/or {} enter",
        surface.display_text(),
        one_or_more_subject_description(filter),
    ))
}

fn damage_source_description(
    source: &crate::target::ObjectFilter,
    source_surface: &crate::triggers::DamageSourceSurface,
) -> String {
    let description = source.description();
    if *source_surface == crate::triggers::DamageSourceSurface::Source {
        description
            .split_whitespace()
            .map(|word| if word == "permanent" { "source" } else { word })
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        description
    }
}

fn indefinite_subject_description(description: String) -> String {
    let lower = description.to_ascii_lowercase();
    if [
        "a ",
        "an ",
        "another ",
        "any ",
        "each ",
        "every ",
        "all ",
        "one or more ",
        "this ",
        "that ",
        "the ",
    ]
    .iter()
    .any(|prefix| lower.starts_with(prefix))
    {
        return description;
    }
    let article = if lower
        .chars()
        .next()
        .is_some_and(|ch| matches!(ch, 'a' | 'e' | 'i' | 'o' | 'u'))
    {
        "an"
    } else {
        "a"
    };
    format!("{article} {description}")
}

fn strip_indefinite_article(description: &str) -> &str {
    after_exact_prefix(description, "a ")
        .or_else(|| after_exact_prefix(description, "an "))
        .unwrap_or(description)
}

fn repeated_intro_branch_description(trigger: &TriggerSpec) -> Option<String> {
    let TriggerSpec::WithIntro { intro, trigger } = trigger else {
        return None;
    };
    let intro = match intro {
        TriggerIntroSurfaceAst::When => "When",
        TriggerIntroSurfaceAst::Whenever => "Whenever",
        TriggerIntroSurfaceAst::At => "At",
    };
    let body = match trigger.as_ref() {
        TriggerSpec::AttacksOneOrMore(filter) if filter.controller == Some(PlayerFilter::You) => {
            let mut described_filter = filter.clone();
            described_filter.controller = None;
            format!(
                "you attack with {}",
                one_or_more_subject_description(&described_filter)
            )
        }
        TriggerSpec::Dies(filter) => format!(
            "{} dies",
            indefinite_subject_description(filter.description())
        ),
        _ => {
            let description = compile_trigger_spec((**trigger).clone()).display();
            ["Whenever ", "When ", "At "]
                .into_iter()
                .find_map(|prefix| description.strip_prefix(prefix))
                .unwrap_or(&description)
                .to_string()
        }
    };
    Some(format!("{intro} {body}"))
}

fn describe_damage_to_object_and_player_union(
    left: &TriggerSpec,
    right: &TriggerSpec,
) -> Option<String> {
    let (source, target, source_surface, player_source, player, player_source_surface) =
        match (left, right) {
            (
                TriggerSpec::DealsDamageTo {
                    source,
                    target,
                    source_surface,
                    recipient_is_source_target: false,
                    noncombat_only: false,
                    amount_equals_target_toughness: false,
                },
                TriggerSpec::DealsDamageToPlayer {
                    source: player_source,
                    player,
                    source_surface: player_source_surface,
                    ..
                },
            ) => (
                source,
                target,
                source_surface,
                player_source,
                player,
                player_source_surface,
            ),
            (
                TriggerSpec::DealsDamageToPlayer {
                    source: player_source,
                    player,
                    source_surface: player_source_surface,
                    ..
                },
                TriggerSpec::DealsDamageTo {
                    source,
                    target,
                    source_surface,
                    recipient_is_source_target: false,
                    noncombat_only: false,
                    amount_equals_target_toughness: false,
                },
            ) => (
                source,
                target,
                source_surface,
                player_source,
                player,
                player_source_surface,
            ),
            _ => return None,
        };

    if source != player_source
        || source_surface != player_source_surface
        || *player != PlayerFilter::Any
        || !target.union_is_one_or_more()
        || target.union_connective() != crate::filter::ObjectFilterUnionConnective::AndOr
    {
        return None;
    }
    let target_description = one_or_more_subject_description(target);
    let target_description =
        after_exact_prefix(&target_description, "one or more ").unwrap_or(&target_description);
    Some(format!(
        "Whenever {} deals damage to one or more {target_description} and/or players",
        damage_source_description(source, source_surface),
    ))
}

pub fn compile_trigger_spec(mut trigger: TriggerSpec) -> Trigger {
    let mut intro_surfaces = Vec::new();
    while let TriggerSpec::WithIntro {
        intro,
        trigger: inner,
    } = trigger
    {
        intro_surfaces.push(intro);
        trigger = *inner;
    }

    let mut compiled = compile_trigger_spec_without_intro(trigger);
    for intro in intro_surfaces.into_iter().rev() {
        compiled = compiled.with_intro_surface(match intro {
            TriggerIntroSurfaceAst::When => crate::triggers::TriggerIntroSurface::When,
            TriggerIntroSurfaceAst::Whenever => crate::triggers::TriggerIntroSurface::Whenever,
            TriggerIntroSurfaceAst::At => crate::triggers::TriggerIntroSurface::At,
        });
    }
    compiled
}

fn compile_trigger_spec_without_intro(trigger: TriggerSpec) -> Trigger {
    match trigger {
        TriggerSpec::WithIntro { .. } => {
            unreachable!("leading trigger intro surfaces are removed before lowering")
        }
        TriggerSpec::ZoneChange(event) => Trigger::new(event),
        TriggerSpec::ExternallyInvoked { class } => Trigger::custom(format!("externally-triggered:{class}"), format!("Externally triggered ability named {class}")),
        TriggerSpec::StateBased { display, .. } => Trigger::state_based(display),
        TriggerSpec::StateBasedObjects { filter, display } => Trigger::state_based_objects(filter, display),
        TriggerSpec::AnyOf(branches) => {
            let play_description = match branches.as_slice() {
                [
                    TriggerSpec::SpellCast {
                        filter: Some(cast_filter),
                        caster,
                        mana_source_filter: None,
                        timing: None,
                        during_turn: None,
                        min_spells_this_turn: None,
                        exact_spells_this_turn: None,
                        from_not_hand: false,
                    },
                    TriggerSpec::PlayerPlaysLand { player, filter },
                ] if caster == player && cast_filter == filter => {
                    let object = filter.description().replacen("permanent", "card", 1);
                    let object = indefinite_subject_description(object);
                    let verb = if player == &PlayerFilter::You {
                        "play"
                    } else {
                        "plays"
                    };
                    Some(format!("Whenever {} {verb} {object}", player.description()))
                }
                _ => None,
            };
            let zones: Vec<_> = branches.iter().map(crate::lower::base_trigger_functional_zones).collect();
            let same_zones = zones.windows(2).all(|pair| pair[0].len() == pair[1].len()
                && pair[0].iter().all(|zone| pair[1].contains(zone)));
            let trigger = Trigger::any_of(branches.into_iter().zip(zones).map(|(branch, zones)| {
                let trigger = compile_trigger_spec(branch);
                if same_zones { trigger } else { Trigger::zone_gated(trigger, zones) }
            }).collect());
            if let Some(description) = play_description {
                trigger.with_display_label(description)
            } else {
                trigger
            }
        }
        TriggerSpec::ConditionQualified {
            trigger,
            condition,
            surface,
        } => {
            // The qualification is checked against the triggering event, so
            // it may read that event's amount ("deals 5 or more damage").
            let mut condition_ctx = super::EffectLoweringContext::new();
            condition_ctx.allow_life_event_value = true;
            let condition =
                super::compile_condition_from_predicate_ast(&condition, &mut condition_ctx, &None)
                    .expect("grammar-proven trigger qualification must lower");
            Trigger::condition_qualified(compile_trigger_spec(*trigger), condition, surface)
        }
        TriggerSpec::ThisAttacks => Trigger::this_attacks(),
        TriggerSpec::ThisAttacksWhileYouControl(filter) => {
            Trigger::this_attacks_while_you_control(filter)
        }
        TriggerSpec::ThisAndAnotherAttackDifferentPlayers => {
            Trigger::this_and_another_attack_different_players()
        }
        TriggerSpec::ThisAttacksPlayerWhoControlsAtLeast { count, filter } => {
            Trigger::this_attacks_player_who_controls_at_least(count as usize, filter)
        }
        TriggerSpec::ThisAttacksWithNOthers {
            other_count,
            display_subject,
            other_filter,
            other_surface,
            subject_filter: Some(subject_filter),
        } => Trigger::filtered_subject_attacks_with_n_others(
            subject_filter,
            other_count as usize,
            display_subject,
            other_filter,
            other_surface,
        ),
        TriggerSpec::ThisAttacksWithNOthers {
            other_count,
            display_subject,
            other_filter,
            other_surface,
            subject_filter: None,
        } => Trigger::this_attacks_with_n_others_display_subject_filter_and_other_surface(
            other_count as usize,
            display_subject,
            other_filter,
            other_surface,
        ),
        TriggerSpec::ThisAttacksWithExactlyNOthers(other_count) => {
            Trigger::this_attacks_with_exact_n_others(other_count as usize)
        }
        TriggerSpec::ThisAttacksAndIsntBlocked => Trigger::this_attacks_and_isnt_blocked(),
        TriggerSpec::ThisAttacksWhileSaddled => Trigger::this_attacks_while_saddled(),
        TriggerSpec::ThisAttacksPlayerWithMostLife => Trigger::this_attacks_player_with_most_life(),
        TriggerSpec::Attacks(filter) => Trigger::attacks(filter),
        TriggerSpec::AttacksAndIsntBlocked(filter) => Trigger::attacks_and_isnt_blocked(filter),
        TriggerSpec::AttacksAndIsntBlockedOneOrMore(filter) => {
            Trigger::attacks_and_isnt_blocked_one_or_more(filter)
        }
        TriggerSpec::AttacksWhileSaddled(filter) => Trigger::attacks_while_saddled(filter),
        TriggerSpec::AttacksOneOrMore(filter) => Trigger::attacks_one_or_more(filter),
        TriggerSpec::PlayersAttackedOneOrMore(player_filter) => {
            Trigger::players_attacked_one_or_more(player_filter)
        }
        TriggerSpec::PlayerAttacksOneOrMore { attacker, target } => {
            Trigger::player_attacks_one_or_more(attacker, target)
        }
        TriggerSpec::PlayerAttacksTargetWithOneOrMore { attacker, target } => {
            Trigger::player_attacks_target_with_one_or_more(attacker, target)
        }
        TriggerSpec::AttacksOneOrMoreWithMinTotal {
            filter,
            min_total_attackers,
            per_attacking_player: true,
        } => Trigger::player_attacks_with_min_total(filter, min_total_attackers as usize),
        TriggerSpec::AttacksOneOrMoreWithMinTotal {
            filter,
            min_total_attackers,
            per_attacking_player: false,
        } => Trigger::attacks_one_or_more_with_min_total(filter, min_total_attackers as usize),
        TriggerSpec::AttacksOneOrMoreWithExactTotal {
            filter,
            total_attackers,
        } => Trigger::attacks_one_or_more_with_exact_total(filter, total_attackers as usize),
        TriggerSpec::AttacksOneOrMoreWithAggregate {
            filter,
            metric,
            comparison,
        } => Trigger::attacks_one_or_more_with_aggregate(filter, metric, comparison),
        TriggerSpec::AttacksAlone(filter) => Trigger::attacks_alone(filter),
        TriggerSpec::AttacksPlayerAlone(filter) => Trigger::attacks_player_alone(filter),
        TriggerSpec::BecomesBlockedOneOrMore(filter) => {
            Trigger::becomes_blocked_one_or_more(filter)
        }
        TriggerSpec::KeywordActionOneOrMore {
            action,
            player,
            source_filter,
        } => Trigger::keyword_action_matching_object_one_or_more(action, player, source_filter),
        TriggerSpec::AttacksYouOrPlaneswalkerYouControl(filter) => Trigger::attacks_you(filter),
        TriggerSpec::AttacksYouOrPlaneswalkerYouControlOneOrMore(filter) => {
            Trigger::attacks_you_one_or_more(filter)
        }
        TriggerSpec::ThisBlocks => Trigger::this_blocks(),
        TriggerSpec::ThisBlocksObject {
            filter,
            min_blocked_objects,
        } => match min_blocked_objects {
            Some(minimum) => Trigger::this_blocks_objects_with_minimum(filter, minimum as usize),
            None => Trigger::this_blocks_object(filter),
        },
        TriggerSpec::Blocks(filter) => Trigger::blocks(filter),
        TriggerSpec::BlocksOneOrMore(filter) => Trigger::blocks_one_or_more(filter),
        TriggerSpec::BlocksOrBecomesBlockedByObject { subject, other } => {
            Trigger::blocks_or_becomes_blocked_by_object(subject, other)
        }
        TriggerSpec::BlocksObjectWithLesserPower { blocker, blocked } => {
            Trigger::blocks_object_with_lesser_power(blocker, blocked)
        }
        TriggerSpec::BlocksObject { blocker, blocked } => Trigger::blocks_object(blocker, blocked),
        TriggerSpec::ThisBecomesBlocked => Trigger::this_becomes_blocked(),
        TriggerSpec::BecomesBlocked(filter) => Trigger::becomes_blocked(filter),
        TriggerSpec::ThisBecomesBlockedByObject(filter) => {
            Trigger::this_becomes_blocked_by_object(filter)
        }
        TriggerSpec::BecomesBlockedByObjectWithLesserPower { blocked, blocker } => {
            Trigger::becomes_blocked_by_object_with_lesser_power(blocked, blocker)
        }
        TriggerSpec::ThisDies => Trigger::this_dies(),
        TriggerSpec::ThisDiesOrIsExiled => Trigger::this_dies_or_is_exiled(),
        TriggerSpec::ThisDiesOrIsExiledWithSurface(surface) => {
            Trigger::this_dies_or_is_exiled_with_surface(surface.clone())
        }
        TriggerSpec::ThisExiledFromBattlefieldDuringCostOfAbilityWithMarker { marker } => {
            Trigger::new(
                crate::triggers::zone_changes::ZoneChangeTrigger::new()
                    .from(crate::zone::Zone::Battlefield)
                    .to(crate::zone::Zone::Exile)
                    .filter(crate::target::ObjectFilter::creature())
                    .this()
                    .cause_filter(Some(
                        if marker == "craft" {
                            crate::events::cause::CauseFilter::from_cost()
                                .with_ability_kind(ironsmith_core::CauseAbilityKindFilter::ActivatedKeywordCost(
                                    ironsmith_core::ActivatedAbilityKeyword::Craft))
                                .with_controller(crate::events::cause::ControllerFilter::You)
                        } else {
                            crate::events::cause::CauseFilter::from_cost()
                                .with_source(crate::target::ObjectFilter::default().with_ability_marker(marker))
                                .with_controller(crate::events::cause::ControllerFilter::You)
                        },
                    )),
            )
        }
        TriggerSpec::ThisLeavesBattlefield => Trigger::this_leaves_battlefield(),
        TriggerSpec::ThisPhasesOut => Trigger::this_phases_out(),
        TriggerSpec::SourceManaAbilityResolves => Trigger::source_mana_ability_resolves(),
        TriggerSpec::PlayerAttackDeclaration {
            attacker,
            defender,
            grouping,
        } => Trigger::player_attack_declaration(attacker, defender, grouping),
        TriggerSpec::CardsMilled {
            player,
            filter,
            one_or_more,
            per_player,
        } => Trigger::cards_milled(player, filter, one_or_more, per_player),
        TriggerSpec::PhasingChanged {
            filter,
            phased_in,
            one_or_more,
        } => Trigger::phasing_changed(filter, phased_in, one_or_more),
        TriggerSpec::ThisLeavesBattlefieldWithSurface(surface) => Trigger::new(
            crate::triggers::ZoneChangeTrigger::new()
                .from(crate::zone::Zone::Battlefield)
                .this()
                .this_surface(surface.clone()),
        ),
        TriggerSpec::ThisMutates => Trigger::this_mutates(),
        TriggerSpec::PermanentMutates(filter) => Trigger::permanent_mutates(filter.clone()),
        TriggerSpec::PlayerTurnsFaceUp { player, filter } => {
            Trigger::player_turns_face_up(player.clone(), filter.clone())
        }
        TriggerSpec::PermanentTransformsInto {
            filter,
            destination,
        } => Trigger::permanent_transforms_into(filter.clone(), destination.clone()),
        TriggerSpec::ThisBecomesMonstrous => Trigger::this_becomes_monstrous(),
        TriggerSpec::ThisClassBecomesLevel(level) => Trigger::class_becomes_level(level),
        TriggerSpec::PlayerChangesTapState {
            player,
            filter,
            tapped,
            one_or_more,
            during_untap_step,
        } => Trigger::player_changes_tap_state(
            player,
            filter,
            tapped,
            one_or_more,
            during_untap_step,
        ),
        TriggerSpec::CharacteristicGained(trigger) => Trigger::characteristic_gained(trigger),
        TriggerSpec::ControlChanged(trigger) => Trigger::control_changed(trigger),
        TriggerSpec::RingBearerChosen(player) => Trigger::ring_bearer_chosen(player),
        TriggerSpec::PlayerBecomesTargeted {
            player,
            source_controller,
            source_kind,
        } => Trigger::player_becomes_targeted(player, source_controller, source_kind),
        TriggerSpec::AttachmentChangedToPlayer { attachment, recipient, attached } => Trigger::attachment_changed_to_player(attachment, recipient, attached),
        TriggerSpec::AttachmentChanged {
            attachment,
            recipient,
            attached,
        } => Trigger::attachment_changed(attachment, recipient, attached),
        TriggerSpec::ThisBecomesTapped => Trigger::becomes_tapped(),
        TriggerSpec::PermanentTappedToPayCost { filter, cost_kind } => Trigger::permanent_tapped_to_pay_cost(filter, cost_kind),
        TriggerSpec::PermanentBecomesTapped(filter) => Trigger::permanent_becomes_tapped(filter),
        TriggerSpec::PermanentBecomesTappedOneOrMore(filter) => {
            let display = format!(
                "Whenever {} become tapped",
                one_or_more_subject_description(&filter),
            );
            Trigger::permanent_becomes_tapped_one_or_more(filter).with_display_label(display)
        }
        TriggerSpec::ThisAndOtherBecomeTapped { other } => {
            let other_surface = other.description();
            let other_surface = other_surface.strip_prefix("another ").map(|rest| format!("other {rest}")).unwrap_or(other_surface);
            let display = format!("Whenever this and at least one {other_surface} become tapped");
            Trigger::source_and_other_become_tapped(other).with_display_label(display)
        }
        TriggerSpec::PermanentBecomesUntapped {
            filter,
            one_or_more,
        } => {
            let display = one_or_more.then(|| {
                format!(
                    "Whenever {} become untapped",
                    one_or_more_subject_description(&filter),
                )
            });
            let trigger = Trigger::permanent_becomes_untapped(filter, one_or_more);
            if let Some(display) = display {
                trigger.with_display_label(display)
            } else {
                trigger
            }
        }
        TriggerSpec::ThisBecomesUntapped => Trigger::becomes_untapped(),
        TriggerSpec::ThisTurnedFaceUp => Trigger::this_is_turned_face_up(),
        TriggerSpec::TurnedFaceUp(filter) => Trigger::turned_face_up(filter),
        TriggerSpec::BecomesTargetedByAbilitySource { target, source } => {
            Trigger::becomes_targeted_by_ability_source(target, source)
        }
        TriggerSpec::ThisBecomesTargeted => Trigger::becomes_targeted(),
        TriggerSpec::BecomesTargeted(filter) => Trigger::becomes_targeted_object(filter),
        TriggerSpec::ThisBecomesTargetedBySpell(filter) => {
            Trigger::becomes_targeted_by_spell(filter)
        }
        TriggerSpec::ThisBecomesTargetedByStackObject(filter) => {
            Trigger::becomes_targeted_by_stack_object(filter)
        }
        TriggerSpec::BecomesTargetedByStackObject {
            target,
            stack_object,
        } => Trigger::becomes_targeted_object_by_stack_object(target, stack_object),
        TriggerSpec::BecomesTargetedBySourceController {
            target,
            source_controller,
        } => Trigger::becomes_targeted_by_source_controller(target, source_controller),
        TriggerSpec::PlayerOrObjectBecomesTargetedBySourceController {
            player,
            object,
            source_controller,
            source_kind,
            once_per_stack_object,
        } => Trigger::player_or_object_becomes_targeted_by_source_controller_batched(
            player,
            object,
            source_controller,
            source_kind,
            once_per_stack_object,
        ),
        TriggerSpec::ThisDealsDamage => Trigger::this_deals_damage(),
        TriggerSpec::ThisDealsDamageToPlayer { player, amount } => {
            Trigger::this_deals_damage_to_player(player, amount)
        }
        TriggerSpec::ThisDealsDamageTo(filter) => Trigger::this_deals_damage_to(filter),
        TriggerSpec::ThisDealsCombatDamage => Trigger::this_deals_combat_damage(),
        TriggerSpec::ThisDealsCombatDamageTo(filter) => {
            Trigger::this_deals_combat_damage_to(filter)
        }
        TriggerSpec::DealsDamage {
            source,
            source_surface,
        } => Trigger::deals_damage_with_source_surface(source, source_surface),
        TriggerSpec::DealsDamageTo {
            source,
            target,
            source_surface,
            recipient_is_source_target,
            noncombat_only,
            amount_equals_target_toughness,
        } => {
            if noncombat_only || amount_equals_target_toughness {
                Trigger::deals_damage_to_qualified(
                    source,
                    target,
                    source_surface,
                    noncombat_only,
                    amount_equals_target_toughness,
                )
            } else if recipient_is_source_target {
                Trigger::deals_damage_to_source_target(source, target)
            } else {
                Trigger::deals_damage_to_with_source_surface(source, target, source_surface)
            }
        }
        TriggerSpec::DealsDamageToPlayer {
            source,
            player,
            source_surface,
            damaged_player_one_or_more: true,
        } => Trigger::deals_damage_to_players_one_or_more(source, player, source_surface),
        TriggerSpec::DealsDamageToPlayer {
            source,
            player,
            source_surface,
            damaged_player_one_or_more: false,
        } => Trigger::deals_damage_to_player_with_source_surface(source, player, source_surface),
        TriggerSpec::DealsExactDamageToObjectOrPlayer {
            source,
            object,
            player,
            player_first,
            amount,
            source_surface,
        } => {
            let source_description = damage_source_description(&source, &source_surface);
            let object_description = indefinite_subject_description(object.description());
            let player_description = player.description();
            let recipients = if player_first {
                format!(
                    "{player_description} or {}",
                    strip_indefinite_article(&object_description)
                )
            } else {
                format!(
                    "{object_description} or {}",
                    strip_indefinite_article(&player_description)
                )
            };
            let display = format!(
                "Whenever {source_description} deals exactly {amount} damage to {recipients}"
            );
            Trigger::deals_exact_damage_to_object_or_player_with_source_surface(
                source,
                object,
                player,
                player_first,
                amount,
                source_surface,
            )
            .with_display_label(display)
        }
        TriggerSpec::DealsNoncombatDamageToPlayer {
            source,
            player,
            source_surface,
            damaged_player_one_or_more,
            during_turn,
        } => {
            let source_description =
                indefinite_subject_description(damage_source_description(&source, &source_surface));
            let player_description =
                if damaged_player_one_or_more && player == PlayerFilter::Opponent {
                    "one or more of your opponents".to_string()
                } else {
                    player.description()
                };
            let turn_description = match during_turn.as_ref() {
                Some(PlayerFilter::You) => " during your turn",
                Some(PlayerFilter::Opponent) => " during an opponent's turn",
                _ => "",
            };
            let mut source_without_grouping = source.clone();
            source_without_grouping.set_union_one_or_more(false);
            let display = if source_surface == crate::triggers::DamageSourceSurface::Filter
                && source_without_grouping == ObjectFilter::default()
            {
                let verb = if damaged_player_one_or_more || player == PlayerFilter::You {
                    "are"
                } else {
                    "is"
                };
                format!(
                    "Whenever {player_description} {verb} dealt noncombat damage{turn_description}"
                )
            } else {
                format!(
                    "Whenever {source_description} deals noncombat damage to {player_description}{turn_description}"
                )
            };
            Trigger::deals_noncombat_damage_to_player_qualified(
                source,
                player,
                source_surface,
                damaged_player_one_or_more,
                during_turn,
            )
            .with_display_label(display)
        }
        TriggerSpec::DealsCombatDamage(filter) => Trigger::deals_combat_damage(filter),
        TriggerSpec::DealsCombatDamageTo { source, target } => {
            Trigger::deals_combat_damage_to(source, target)
        }
        TriggerSpec::PlayerPlaysLand { player, filter } => {
            Trigger::player_plays_land(player, filter)
        }
        TriggerSpec::PlayerGivesGift(player) => Trigger::player_gives_gift(player),
        TriggerSpec::PlayerSearchesLibrary(player) => Trigger::player_searches_library(player),
        TriggerSpec::PlayerShufflesLibrary {
            player,
            caused_by_effect,
            source_controller_shuffles,
        } => Trigger::player_shuffles_library(player, caused_by_effect, source_controller_shuffles),
        TriggerSpec::PlayerAddsManaFromSource { player, filter } => {
            Trigger::player_adds_mana_from_source(player, filter)
        }
        TriggerSpec::PlayerTapsForMana { player, filter } => {
            Trigger::player_taps_for_mana(player, filter)
        }
        TriggerSpec::PlayerRollsPlanarDie { player } => Trigger::player_rolls_planar_die(player),
        TriggerSpec::PlayerRollsToVisitAttractions { player } => {
            Trigger::player_rolls_to_visit_attractions(player)
        }
        TriggerSpec::PlayerRollsResultMatching {
            player,
            result,
            natural,
        } => Trigger::player_rolls_result_matching(player, result, natural),
        TriggerSpec::PlayerRollsNthDie { player, ordinal } => {
            Trigger::player_rolls_nth_die(player, ordinal)
        }
        TriggerSpec::PlayerRollsResult { player, result } => {
            Trigger::player_rolls_result(player, result)
        }
        TriggerSpec::PlayerRollsHighestNaturalResult { player } => {
            Trigger::player_rolls_highest_natural_result(player)
        }
        TriggerSpec::PlayerRollsDie {
            player,
            one_or_more,
        } => Trigger::player_rolls_die_with_surface(player, one_or_more),
        TriggerSpec::PlayerCoinFlipResult { player, won } => {
            Trigger::player_coin_flip_result(player, won)
        }
        TriggerSpec::StackObjectAdded => Trigger::stack_object_added(),
        TriggerSpec::AbilityActivated {
            activator,
            filter,
            non_mana_only,
            loyalty_only,
            activation_cost_has_tap,
        } => Trigger::ability_activated_qualified_with_activation_cost_tap(
            activator,
            filter,
            non_mana_only,
            loyalty_only,
            activation_cost_has_tap,
        ),
        TriggerSpec::AbilityTriggered {
            caused_by_permanent_entering: true,
            ..
        } => Trigger::ability_triggered_by_permanent_entering(),
        TriggerSpec::AbilityTriggered {
            another,
            source_filter,
            caused_by_source_entering,
            caused_by_source_attacking,
            caused_by_permanent_entering: false,
        } => match source_filter {
            Some(source_filter) if caused_by_source_attacking => {
                Trigger::ability_triggered_by_source_attacking(source_filter)
            }
            source_filter => Trigger::ability_triggered_qualified(
                another,
                source_filter,
                caused_by_source_entering,
            ),
        },
        TriggerSpec::DamageReceived {
            target,
            combat,
            minimum,
            single_source,
        } => Trigger::damage_received(target, combat, minimum, single_source),
        TriggerSpec::ThisIsDealtDamage => Trigger::is_dealt_damage(ChooseSpec::Source),
        TriggerSpec::ThisIsDealtCombatDamage => Trigger::is_dealt_combat_damage(ChooseSpec::Source),
        TriggerSpec::IsDealtDamage(filter) => Trigger::is_dealt_damage(ChooseSpec::Object(filter)),
        TriggerSpec::IsDealtCombatDamage(filter) => {
            Trigger::is_dealt_combat_damage(ChooseSpec::Object(filter))
        }
        TriggerSpec::IsDealtExcessDamage { filter, combat_only } => {
            Trigger::is_dealt_excess_damage(ChooseSpec::Object(filter), combat_only)
        }
        TriggerSpec::IsDealtExcessNoncombatDamage(filter) => {
            Trigger::is_dealt_excess_noncombat_damage(ChooseSpec::Object(filter))
        }
        TriggerSpec::PlayerGainsLife {
            player,
            during_turn,
        } => Trigger::player_gains_life(player, during_turn),
        TriggerSpec::YouGainLife => Trigger::you_gain_life(),
        TriggerSpec::YouGainLifeCausedBy(source) => Trigger::you_gain_life_caused_by(source),
        TriggerSpec::YouGainLifeDuringTurn(during_turn) => {
            Trigger::you_gain_life_during_turn(during_turn)
        }
        TriggerSpec::PlayerPaysLife(player) => Trigger::player_pays_life(player),
        TriggerSpec::PlayerLosesLife(player) => Trigger::player_loses_life(player),
        TriggerSpec::PlayersLoseLifeOneOrMore(player) => {
            Trigger::players_lose_life_one_or_more(player)
        }
        TriggerSpec::OpponentsEachLoseExactLife { amount } => {
            Trigger::opponents_each_lose_exact_life(amount)
        }
        TriggerSpec::PlayerBecomesMonarch(player) => Trigger::player_becomes_monarch(player),
        TriggerSpec::PlayerLosesGame(player) => Trigger::player_loses_game(player),
        TriggerSpec::PlayerLosesLifeDuringTurn {
            player,
            during_turn,
        } => Trigger::player_loses_life_during_turn(player, during_turn),
        TriggerSpec::YouDrawCard => Trigger::you_draw_card(),
        TriggerSpec::PlayerDrawsCardDuringTurn {
            player,
            during_turn,
        } => Trigger::player_draws_card_during_turn(player, during_turn),
        TriggerSpec::PlayerDrawsFirstCardInOwnDrawStep(player) => {
            Trigger::player_draws_first_card_in_own_draw_step(player)
        }
        TriggerSpec::PlayerDrawsCard(player) => Trigger::player_draws_card(player),
        TriggerSpec::PlayerDrawsCardNotDuringTurn {
            player,
            during_turn,
        } => Trigger::player_draws_card_not_during_turn(player, during_turn),
        TriggerSpec::PlayerDrawsCardExceptFirstInDrawStep(player) => {
            Trigger::player_draws_card_except_first_in_draw_step(player)
        }
        TriggerSpec::PlayerDrawsCardOutsideOwnDrawStep(player) => {
            Trigger::player_draws_card_outside_own_draw_step(player)
        }
        TriggerSpec::PlayerDrawsNthCardEachTurn {
            player,
            card_number,
        } => Trigger::player_draws_nth_card_each_turn(player, card_number),
        TriggerSpec::PlayerDrawsNumberedCardsEachTurn {
            player,
            card_numbers,
        } => Trigger::player_draws_numbered_cards_each_turn(player, card_numbers),
        TriggerSpec::PlayerDiscardsCard {
            player,
            filter,
            cause_controller,
            effect_like_only,
            one_or_more,
        } => {
            if let Some(cause_controller) = cause_controller {
                if one_or_more {
                    Trigger::player_discards_cards_caused_by_controller(
                        player,
                        filter,
                        cause_controller,
                        effect_like_only,
                    )
                } else {
                    Trigger::player_discards_card_caused_by_controller(
                        player,
                        filter,
                        cause_controller,
                        effect_like_only,
                    )
                }
            } else if one_or_more {
                Trigger::player_discards_cards(player, filter)
            } else {
                Trigger::player_discards_card(player, filter)
            }
        }
        TriggerSpec::PlayerRevealsCard {
            player,
            filter,
            from_source,
            first_draw_pair,
        } => {
            let mut trigger = Trigger::player_reveals_card(player, filter, from_source);
            if let ironsmith_core::TriggerKind::PlayerRevealsCard { first_draw_pair: pair, .. } = &mut trigger.kind {
                *pair = first_draw_pair;
            }
            trigger
        },
        TriggerSpec::PlayerSacrifices {
            player,
            filter,
            one_or_more,
        } => Trigger::player_sacrifices_with_surface(player, filter, one_or_more),
        TriggerSpec::PermanentSacrificed(filter) => Trigger::permanent_sacrificed(filter),
        TriggerSpec::PermanentDestroyed(filter) => Trigger::permanent_destroyed(filter),
        TriggerSpec::TokensCreated {
            player,
            filter,
            one_or_more,
        } => Trigger::tokens_created(player, filter, one_or_more),
        // "Whenever one or more permanents you control leave the battlefield"
        // is a batch trigger: it fires once per event (CR 603.2c).
        TriggerSpec::LeavesBattlefield(filter) if filter.union_is_one_or_more() => Trigger::new(
            crate::triggers::zone_changes::ZoneChangeTrigger::new()
                .from(crate::zone::Zone::Battlefield)
                .filter(filter)
                .count(crate::triggers::CountMode::OneOrMore),
        ),
        TriggerSpec::LeavesBattlefield(filter) => Trigger::leaves_battlefield(filter),
        TriggerSpec::ExiledFromBattlefield(filter) => Trigger::new(
            crate::triggers::zone_changes::ZoneChangeTrigger::new()
                .from(crate::zone::Zone::Battlefield)
                .to(crate::zone::Zone::Exile)
                .filter(filter),
        ),
        TriggerSpec::LeavesBattlefieldWithoutDying {
            filter,
            one_or_more,
        } => Trigger::new(
            crate::triggers::zone_changes::ZoneChangeTrigger::new()
                .from(crate::zone::Zone::Battlefield)
                .to_any_except(crate::zone::Zone::Graveyard)
                .filter(filter)
                .count(if one_or_more {
                    crate::triggers::CountMode::OneOrMore
                } else {
                    crate::triggers::CountMode::One
                }),
        ),
        TriggerSpec::Dies(filter) => {
            let display = format!("Whenever {} dies", filter.description());
            Trigger::new(
                crate::triggers::zone_changes::ZoneChangeTrigger::new()
                    .from(crate::zone::Zone::Battlefield)
                    .to(crate::zone::Zone::Graveyard)
                    .filter(filter)
                    .graveyard_surface(crate::triggers::GraveyardTriggerSurface::Dies),
            )
            .with_display_label(display)
        }
        TriggerSpec::DiesOneOrMore(filter) => {
            let display = format!("Whenever {} die", one_or_more_subject_description(&filter));
            Trigger::new(
                crate::triggers::zone_changes::ZoneChangeTrigger::new()
                    .from(crate::zone::Zone::Battlefield)
                    .to(crate::zone::Zone::Graveyard)
                    .filter(filter)
                    .count(crate::triggers::CountMode::OneOrMore)
                    .graveyard_surface(crate::triggers::GraveyardTriggerSurface::Dies),
            )
            .with_display_label(display)
        }
        TriggerSpec::DiesDuringTurn {
            filter,
            one_or_more,
            during_turn,
        } => {
            let mut trigger = crate::triggers::zone_changes::ZoneChangeTrigger::new()
                .from(crate::zone::Zone::Battlefield)
                .to(crate::zone::Zone::Graveyard)
                .filter(filter)
                .during_turn(during_turn)
                .graveyard_surface(crate::triggers::GraveyardTriggerSurface::Dies);
            if one_or_more {
                trigger = trigger.count(crate::triggers::CountMode::OneOrMore);
            }
            Trigger::new(trigger)
        }
        TriggerSpec::DiesDuringCombat {
            filter,
            one_or_more,
        } => {
            let mut trigger = crate::triggers::zone_changes::ZoneChangeTrigger::new()
                .from(crate::zone::Zone::Battlefield)
                .to(crate::zone::Zone::Graveyard)
                .during_combat()
                .graveyard_surface(crate::triggers::GraveyardTriggerSurface::Dies);
            if let Some(filter) = filter {
                trigger = trigger.filter(filter);
            } else {
                trigger = trigger.this();
            }
            if one_or_more {
                trigger = trigger.count(crate::triggers::CountMode::OneOrMore);
            }
            Trigger::new(trigger)
        }
        TriggerSpec::PutIntoGraveyard(filter) => Trigger::new(
            crate::triggers::zone_changes::ZoneChangeTrigger::new()
                .to(crate::zone::Zone::Graveyard)
                .filter(filter)
                .graveyard_surface(crate::triggers::GraveyardTriggerSurface::PutIntoGraveyard),
        ),
        TriggerSpec::PutIntoGraveyardOneOrMore(filter) => Trigger::new(
            crate::triggers::zone_changes::ZoneChangeTrigger::new()
                .to(crate::zone::Zone::Graveyard)
                .filter(filter)
                .count(crate::triggers::CountMode::OneOrMore)
                .graveyard_surface(crate::triggers::GraveyardTriggerSurface::PutIntoGraveyard),
        ),
        TriggerSpec::PutIntoGraveyardFromZone {
            filter,
            from,
            one_or_more,
            cause_filter,
        } => {
            let trigger = crate::triggers::zone_changes::ZoneChangeTrigger::new()
                .from(from)
                .to(crate::zone::Zone::Graveyard)
                .filter(filter)
                .cause_filter(cause_filter)
                .graveyard_surface(crate::triggers::GraveyardTriggerSurface::PutIntoGraveyard);
            if one_or_more {
                Trigger::new(trigger.count(crate::triggers::CountMode::OneOrMore))
            } else {
                Trigger::new(trigger)
            }
        }
        TriggerSpec::PutIntoGraveyardFromAnyExcept {
            filter,
            excluded,
            one_or_more,
        } => {
            let mut trigger = crate::triggers::zone_changes::ZoneChangeTrigger::new()
                .from_any_except(excluded)
                .to(crate::zone::Zone::Graveyard)
                .filter(filter)
                .graveyard_surface(crate::triggers::GraveyardTriggerSurface::PutIntoGraveyard);
            if one_or_more {
                trigger = trigger.count(crate::triggers::CountMode::OneOrMore);
            }
            Trigger::new(trigger)
        }
        TriggerSpec::PutIntoExileFromZones {
            filter,
            from,
            one_or_more,
            during_turn,
            cause_filter,
        } => {
            let mut trigger = crate::triggers::zone_changes::ZoneChangeTrigger::new()
                .to(crate::zone::Zone::Exile)
                .filter(filter)
                .cause_filter(cause_filter);
            if !from.is_empty() {
                trigger = trigger.from_any_of(from);
            }
            if one_or_more {
                trigger = trigger.count(crate::triggers::CountMode::OneOrMore);
            }
            if let Some(during_turn) = during_turn {
                trigger = trigger.during_turn(during_turn);
            }
            Trigger::new(trigger)
        }
        TriggerSpec::CardsLeaveYourGraveyard {
            filter,
            one_or_more,
            during_your_turn,
        } => Trigger::cards_leave_your_graveyard(filter, one_or_more, during_your_turn),
        TriggerSpec::CounterPutOn {
            filter,
            cause_designation,
            activation_label,
            counter_type,
            source_controller,
            one_or_more,
            include_players,
            one_or_more_objects,
        } => {
            let mut trigger = crate::triggers::CounterPutOnTrigger::new(filter);
            trigger.activation_label = activation_label;
            trigger.cause_designation = cause_designation;
            if include_players {
                trigger = trigger.include_players();
            }
            if one_or_more_objects {
                trigger = trigger.one_or_more_objects();
            }
            if let Some(counter_type) = counter_type {
                trigger = trigger.counter_type(counter_type);
            }
            if let Some(source_controller) = source_controller {
                trigger = trigger.source_controller(source_controller);
            }
            if one_or_more {
                trigger = trigger.count(crate::triggers::CountMode::OneOrMore);
            }
            Trigger::new(trigger)
        }
        TriggerSpec::NthCounterPutOn {
            filter,
            counter_type,
            counter_number,
        } => Trigger::nth_counter_put_on(filter, counter_type, counter_number),
        TriggerSpec::CounterRemovedFrom {
            filter,
            source_controller,
            counter_type,
            last,
            one_or_more,
            caused_by_source,
        } => {
            let mut trigger = crate::triggers::CounterRemovedFromTrigger::new(filter);
            if let Some(player) = source_controller { trigger = trigger.source_controller(player); }
            if let Some(counter_type) = counter_type {
                trigger = trigger.counter_type(counter_type);
            }
            if last {
                trigger = trigger.last();
            }
            if one_or_more {
                trigger = trigger.one_or_more();
            }
            if caused_by_source {
                trigger = trigger.caused_by_source();
            }
            Trigger::new(trigger)
        }
        TriggerSpec::PlayerGetsCounters {
            player,
            counter_type,
            one_or_more,
        } => {
            let mut trigger = crate::triggers::PlayerGetsCountersTrigger::new(player);
            if let Some(counter_type) = counter_type {
                trigger = trigger.counter_type(counter_type);
            }
            if one_or_more {
                trigger = trigger.count(crate::triggers::CountMode::OneOrMore);
            }
            Trigger::new(trigger)
        }
        TriggerSpec::DiesCreatureDealtDamageByThisTurn { victim, damager } => match damager {
            DamageBySpec::ThisCreature => {
                Trigger::creature_dealt_damage_by_this_creature_this_turn_dies(victim)
            }
            DamageBySpec::EquippedCreature => {
                Trigger::creature_dealt_damage_by_equipped_creature_this_turn_dies(victim)
            }
            DamageBySpec::EnchantedCreature => {
                Trigger::creature_dealt_damage_by_enchanted_creature_this_turn_dies(victim)
            }
        },
        TriggerSpec::DiesCreatureDealtDamageByFilteredSourceThisTurn {
            victim,
            damager_filter,
        } => {
            Trigger::creature_dealt_damage_by_filtered_source_this_turn_dies(victim, damager_filter)
        }
        TriggerSpec::SpellCast {
            filter,
            mana_source_filter,
            caster,
            timing,
            during_turn,
            min_spells_this_turn,
            exact_spells_this_turn,
            from_not_hand,
        } => Trigger::spell_cast_qualified_with_mana_source(
            filter,
            mana_source_filter,
            caster,
            timing,
            during_turn,
            min_spells_this_turn,
            exact_spells_this_turn,
            from_not_hand,
        ),
        TriggerSpec::SpellCastSameNameCardInZone {
            filter,
            caster,
            zone,
            owner,
        } => Trigger::spell_cast_same_name_card_in_zone(filter, caster, zone, owner),
        TriggerSpec::NthSpellOfTurnCast { spell_number } => {
            Trigger::nth_spell_of_turn_cast(spell_number)
        }
        TriggerSpec::SpellCopied { filter, copier } => Trigger::spell_copied(filter, copier),
        TriggerSpec::SpellCountered { filter, controller } => {
            Trigger::spell_countered(filter, controller)
        }
        TriggerSpec::EntersBattlefield {
            mut filter,
            cause_filter,
            origin_condition,
            during_turn,
        } => {
            let during_turn_surface = during_turn.as_ref().and_then(|player| match player {
                PlayerFilter::You => Some(" during your turn"),
                PlayerFilter::Opponent => Some(" during an opponent's turn"),
                _ => None,
            });
            if filter.source {
                filter.source = false;
                let source_surface = filter.source_surface.take();
                let mut trigger = crate::triggers::zone_changes::ZoneChangeTrigger::new()
                    .to(crate::zone::Zone::Battlefield)
                    .filter(filter)
                    .this()
                    .cause_filter(cause_filter);
                if let Some(surface) = source_surface {
                    trigger = trigger.this_surface(surface);
                }
                if let Some(origin_condition) = origin_condition {
                    trigger = trigger.origin_condition(origin_condition);
                }
                if let Some(during_turn) = during_turn {
                    trigger = trigger.during_turn(during_turn);
                }
                Trigger::new(trigger)
            } else if let Some(origin_condition) = origin_condition {
                let display = format!(
                    "Whenever {} enters the battlefield{}{}",
                    indefinite_subject_description(filter.description()),
                    origin_condition.display_suffix(false),
                    during_turn_surface.unwrap_or_default(),
                );
                let mut trigger = crate::triggers::zone_changes::ZoneChangeTrigger::new()
                    .to(crate::zone::Zone::Battlefield)
                    .filter(filter)
                    .cause_filter(cause_filter)
                    .origin_condition(origin_condition);
                if let Some(during_turn) = during_turn {
                    trigger = trigger.during_turn(during_turn);
                }
                Trigger::new(trigger).with_display_label(display)
            } else {
                let display = if filter.has_player_puts_onto_battlefield_surface() {
                    format!(
                        "Whenever a player puts {} onto the battlefield{}",
                        indefinite_subject_description(filter.description()),
                        during_turn_surface.unwrap_or_default(),
                    )
                } else {
                    format!(
                        "Whenever {} enters the battlefield{}",
                        indefinite_subject_description(filter.description()),
                        during_turn_surface.unwrap_or_default(),
                    )
                };
                let mut trigger = crate::triggers::zone_changes::ZoneChangeTrigger::new()
                    .to(crate::zone::Zone::Battlefield)
                    .filter(filter)
                    .cause_filter(cause_filter);
                if let Some(during_turn) = during_turn {
                    trigger = trigger.during_turn(during_turn);
                }
                Trigger::new(trigger).with_display_label(display)
            }
        }
        TriggerSpec::EntersBattlefieldOneOrMore {
            filter,
            cause_filter,
            origin_condition,
        } => {
            if let Some(origin_condition) = origin_condition {
                let display = format!(
                    "Whenever {} enter the battlefield{}",
                    one_or_more_subject_description(&filter),
                    origin_condition.display_suffix(true),
                );
                Trigger::new(
                    crate::triggers::zone_changes::ZoneChangeTrigger::new()
                        .to(crate::zone::Zone::Battlefield)
                        .filter(filter)
                        .count(crate::triggers::CountMode::OneOrMore)
                        .cause_filter(cause_filter)
                        .origin_condition(origin_condition),
                )
                .with_display_label(display)
            } else {
                let display = format!(
                    "Whenever {} enter the battlefield",
                    one_or_more_subject_description(&filter),
                );
                Trigger::enters_battlefield_one_or_more(filter, cause_filter)
                    .with_display_label(display)
            }
        }
        TriggerSpec::EntersBattlefieldFromZone {
            mut filter,
            from,
            owner,
            one_or_more,
            cause_filter,
            excluded,
        } => {
            if let Some(owner) = owner {
                filter.owner = Some(owner);
            }
            let trigger = crate::triggers::ZoneChangeTrigger::new();
            let trigger = if excluded {
                trigger.from_any_except(from)
            } else {
                trigger.from(from)
            };
            let trigger = trigger
                .to(crate::zone::Zone::Battlefield)
                .filter(filter)
                .cause_filter(cause_filter);
            if one_or_more {
                Trigger::new(trigger.count(crate::triggers::CountMode::OneOrMore))
            } else {
                Trigger::new(trigger)
            }
        }
        TriggerSpec::EntersBattlefieldTapped {
            filter,
            cause_filter,
        } => Trigger::enters_battlefield_tapped(filter, cause_filter),
        TriggerSpec::EntersBattlefieldUntapped {
            filter,
            cause_filter,
        } => Trigger::enters_battlefield_untapped(filter, cause_filter),
        TriggerSpec::BeginningOfUpkeep(player) => Trigger::beginning_of_upkeep(player),
        TriggerSpec::BeginningOfDrawStep(player) => Trigger::beginning_of_draw_step(player),
        TriggerSpec::BeginningOfCombat(player) => Trigger::beginning_of_combat(player),
        TriggerSpec::BeginningOfAddedCombat => {
            unreachable!("added-combat starts are compiled as delayed triggers")
        }
        TriggerSpec::EndOfCombat => Trigger::end_of_combat(),
        TriggerSpec::BeginningOfEndStep(player) => Trigger::beginning_of_end_step(player),
        TriggerSpec::BeginningOfTheEndStep => Trigger::beginning_of_the_end_step(),
        TriggerSpec::BeginningOfMonarchEndStep => Trigger::beginning_of_monarch_end_step(),
        TriggerSpec::BeginningOfMainPhase { player, surface } => {
            Trigger::beginning_of_main_phase_with_surface(player, surface)
        }
        TriggerSpec::BeginningOfPrecombatMain(player) => {
            Trigger::beginning_of_precombat_main_phase(player)
        }
        TriggerSpec::BeginningOfPostcombatMain { player, surface } => {
            Trigger::beginning_of_postcombat_main_phase_with_surface(player, surface)
        }
        TriggerSpec::DayNightChanged => Trigger::day_night_changed(),
        TriggerSpec::DamageToPlayerPrevented(player) => {
            Trigger::damage_to_player_prevented(player.clone())
        }
        // As an ordinary triggered ability "this way" names the permanent's
        // own static prevention (Phyrexian Vindicator); delayed registrations
        // link to their shield instead.
        TriggerSpec::SpellCastThroughPreviousPermission => Trigger::spell_cast(None, PlayerFilter::You),
        TriggerSpec::PlayedOrCastThroughPreviousPermission(event) => compile_trigger_spec(*event),
        TriggerSpec::DamagePreventedThisWay { source_filter } => {
            Trigger::damage_prevented_by_source(source_filter.clone())
        }
        TriggerSpec::ThisEntersBattlefield { origin_condition } => match origin_condition {
            None => Trigger::this_enters_battlefield(),
            Some(origin_condition) => Trigger::new(
                crate::triggers::ZoneChangeTrigger::new()
                    .to(crate::zone::Zone::Battlefield)
                    .this()
                    .origin_condition(origin_condition),
            ),
        },
        TriggerSpec::ThisEntersBattlefieldWithSurface {
            surface,
            subject_number,
            origin_condition,
        } => {
            let mut trigger = crate::triggers::ZoneChangeTrigger::new()
                .to(crate::zone::Zone::Battlefield)
                .this()
                .this_surface(surface.clone())
                .this_subject_number(subject_number);
            if let Some(origin_condition) = origin_condition {
                trigger = trigger.origin_condition(origin_condition);
            }
            Trigger::new(trigger)
        }
        TriggerSpec::ThisEntersBattlefieldFromZone {
            mut subject_filter,
            from,
            owner,
        } => {
            if let Some(owner) = owner {
                subject_filter.owner = Some(owner);
            }
            Trigger::new(
                crate::triggers::ZoneChangeTrigger::new()
                    .from(from)
                    .to(crate::zone::Zone::Battlefield)
                    .filter(subject_filter)
                    .this(),
            )
        }
        TriggerSpec::ThisTransforms { destination_name } => {
            Trigger::transforms_with_destination(destination_name.clone())
        }
        TriggerSpec::PermanentTransforms(filter) => Trigger::permanent_transforms(filter.clone()),
        TriggerSpec::PermanentTransformsFromOwnNamedActivation {filter,label,activator} => Trigger {
            label: "permanent_transforms_from_own_named_activation".into(),
            kind: ironsmith_core::TriggerKind::PermanentTransformsFromOwnNamedActivation {filter,label,activator},
            intro_surface: None,
        },
        TriggerSpec::PermanentTransformsFromNamedActivation {filter,label} => Trigger {
            label: "permanent_transforms_from_named_activation".into(),
            kind: ironsmith_core::TriggerKind::PermanentTransformsFromNamedActivation {filter,label},
            intro_surface: None,
        },
        TriggerSpec::ThisTransformsWithSurface {
            surface,
            destination_name,
        } => Trigger::transforms_with_surface_and_destination(
            surface.clone(),
            destination_name.clone(),
        ),
        TriggerSpec::ThisDealsCombatDamageToPlayer {
            player,
            source_surface,
        } => match source_surface {
            Some(surface) => Trigger::this_deals_combat_damage_to_player_with_surface(
                player.clone(),
                surface.clone(),
            ),
            None => Trigger::this_deals_combat_damage_to_player(player.clone()),
        },
        TriggerSpec::DealsCombatDamageToPlayer { source, player } => {
            Trigger::deals_combat_damage_to_player(source, player)
        }
        TriggerSpec::DealsCombatDamageToPlayerOneOrMore {
            source,
            player,
            each_damaged_player,
            per_source_controller,
            recipient_passive,
            during_your_turn,
            object_recipient,
        } => {
            let unrestricted_source = {
                let mut bare = source.clone();
                bare.zone = None;
                bare == crate::filter::ObjectFilter::default()
            };
            let mut trigger = if recipient_passive && unrestricted_source {
                Trigger::players_are_dealt_combat_damage_one_or_more(player, during_your_turn)
            } else if recipient_passive {
                let mut trigger = Trigger::deals_combat_damage_to_player_one_or_more(source, player);
                if let crate::triggers::TriggerKind::DealsCombatDamageToPlayer {
                    recipient_passive: passive,
                    ..
                } = &mut trigger.kind
                {
                    *passive = true;
                }
                trigger
            } else if per_source_controller {
                Trigger::deals_combat_damage_per_source_controller(source, player, each_damaged_player)
            } else if each_damaged_player {
                Trigger::deals_combat_damage_to_each_player_one_or_more(source, player)
            } else {
                Trigger::deals_combat_damage_to_player_one_or_more(source, player)
            };
            if let crate::triggers::TriggerKind::DealsCombatDamageToPlayer {
                during_your_turn: turn_restricted,
                object_recipient: recipient_object,
                ..
            } = &mut trigger.kind {
                *turn_restricted = during_your_turn;
                *recipient_object = object_recipient;
            }
            trigger
        },
        TriggerSpec::YouCastThisSpell => Trigger::you_cast_this_spell(),
        TriggerSpec::NamedActionParticipant { label, player, participant_filter, performer_filter, one_or_more } =>
            Trigger::named_action_participant(label, player, participant_filter, performer_filter, one_or_more),
        TriggerSpec::NamedAction { label, player, source_filter, object_filter, minimum_amount } =>
            Trigger::named_action_with_minimum_amount(label, player, source_filter, object_filter, minimum_amount),
        TriggerSpec::KeywordAction {
            action,
            player,
            source_filter,
            during_your_turn,
        } => match (source_filter, during_your_turn) {
            (Some(filter), true) => {
                Trigger::keyword_action_matching_object_during_your_turn(action, player, filter)
            }
            (Some(filter), false) => {
                Trigger::keyword_action_matching_object(action, player, filter)
            }
            (None, true) => Trigger::keyword_action_during_your_turn(action, player),
            (None, false) => Trigger::keyword_action(action, player),
        },
        TriggerSpec::KeywordActionTaggedObject {
            action,
            player,
            source_filter,
            object_tag,
            object_filter,
            during_your_main_phase,
        } => {
            if during_your_main_phase {
                Trigger::keyword_action_matching_source_and_tagged_object_during_your_main_phase(
                    action,
                    player,
                    source_filter,
                    object_tag.key.clone(),
                    object_filter,
                )
            } else {
                Trigger::keyword_action_matching_source_and_tagged_object(
                    action,
                    player,
                    source_filter,
                    object_tag.key.clone(),
                    object_filter,
                )
            }
        }
        TriggerSpec::KeywordActionFromSource { action, player } => {
            Trigger::keyword_action_from_source(action, player)
        }
        TriggerSpec::WinsClash { player, surface } => {
            Trigger::wins_clash_with_surface(player, surface)
        }
        TriggerSpec::Expend { player, amount } => Trigger::expend(amount, player),
        TriggerSpec::SagaChapter(chapters) => Trigger::saga_chapter(chapters),
        TriggerSpec::DungeonRoom { room, leads_to } => Trigger::dungeon_room(room, leads_to),
        TriggerSpec::FinalChapterAbilityResolved(filter) => {
            Trigger::final_chapter_ability_resolved(filter)
        }
        TriggerSpec::FinalChapterAbilityTriggers(filter) => {
            Trigger::final_chapter_ability_triggers(filter)
        }
        TriggerSpec::HauntedCreatureDies => Trigger::custom(
            "haunted_creature_dies",
            "When the creature it haunts dies".to_string(),
        ),
        TriggerSpec::Either(left, right) => {
            let display = describe_damage_to_object_and_player_union(&left, &right);
            let source_and_or_other_display =
                describe_source_and_or_one_or_more_other_enters(&left, &right);
            let repeated_intro_display = repeated_intro_branch_description(&left)
                .zip(repeated_intro_branch_description(&right))
                .map(|(left, right)| {
                    let right = after_exact_prefix(&right, "Whenever ")
                        .map(|tail| format!("whenever {tail}"))
                        .or_else(|| {
                            after_exact_prefix(&right, "When ").map(|tail| format!("when {tail}"))
                        })
                        .or_else(|| {
                            after_exact_prefix(&right, "At ").map(|tail| format!("at {tail}"))
                        })
                        .unwrap_or(right);
                    format!("{left} and {right}")
                });
            // CR 113.6: when the arms are observed from different zones, the
            // ability functions from their union, but each arm keeps its own
            // zones ("cycle this card" after cycling; "cycle another card"
            // only while the permanent is on the battlefield).
            let left_zones = crate::lower::base_trigger_functional_zones(&left);
            let right_zones = crate::lower::base_trigger_functional_zones(&right);
            let same_zones = left_zones.len() == right_zones.len()
                && left_zones.iter().all(|zone| right_zones.contains(zone));
            let gate = |trigger: Trigger, zones: Vec<crate::zone::Zone>| {
                if same_zones {
                    trigger
                } else {
                    Trigger::zone_gated(trigger, zones)
                }
            };
            let trigger = Trigger::either(
                gate(compile_trigger_spec(*left), left_zones),
                gate(compile_trigger_spec(*right), right_zones),
            );
            if let Some(display) = display
                .or(source_and_or_other_display)
                .or(repeated_intro_display)
            {
                trigger.with_display_label(display)
            } else {
                trigger
            }
        }
    }
}

pub fn ensure_concrete_trigger_spec(trigger: &TriggerSpec) -> Result<(), CardTextError> {
    match trigger {
        TriggerSpec::BeginningOfAddedCombat => Err(CardTextError::ParseError(
            "the beginning of an added combat requires a delayed trigger".into(),
        )),
        TriggerSpec::WithIntro { trigger, .. } => ensure_concrete_trigger_spec(trigger),
        TriggerSpec::ZoneChange(event)
            if event.this
                // A source entering the battlefield looks forward, not back:
                // "When this creature enters during the declare attackers
                // step" (Portal Mage) is the ordinary ETB shape plus timing.
                && !(event.from.is_none()
                    && event.to == Some(crate::zone::Zone::Battlefield))
                && !matches!(
                    event.from,
                    Some(crate::zone::Zone::Battlefield | crate::zone::Zone::Graveyard)
                ) =>
        {
            Err(CardTextError::ParseError(
                "source zone-change trigger requires a supported look-back origin".into(),
            ))
        }
        TriggerSpec::Either(left, right) => {
            ensure_concrete_trigger_spec(left)?;
            ensure_concrete_trigger_spec(right)?;
            Ok(())
        }
        _ => Ok(()),
    }
}

fn trigger_binds_iterated_player(trigger: &TriggerSpec) -> bool {
    match trigger {
        TriggerSpec::WithIntro { trigger, .. }
        | TriggerSpec::ConditionQualified { trigger, .. } => trigger_binds_iterated_player(trigger),
        TriggerSpec::SpellCast { .. }
        | TriggerSpec::SpellCastSameNameCardInZone { .. }
        | TriggerSpec::NthSpellOfTurnCast { .. }
        | TriggerSpec::SpellCopied { .. }
        | TriggerSpec::SpellCountered { .. }
        | TriggerSpec::PlayerGainsLife { .. }
        | TriggerSpec::PlayerLosesLife(_)
        | TriggerSpec::PlayerPaysLife(_)
        | TriggerSpec::PlayersLoseLifeOneOrMore(_)
        | TriggerSpec::OpponentsEachLoseExactLife { .. }
        | TriggerSpec::PlayerLosesGame(_)
        | TriggerSpec::PlayerBecomesMonarch(_)
        | TriggerSpec::PlayerLosesLifeDuringTurn { .. }
        | TriggerSpec::PlayerDrawsCardDuringTurn { .. }
        | TriggerSpec::PlayerDrawsFirstCardInOwnDrawStep(_)
        | TriggerSpec::PlayerDrawsCard(_)
        | TriggerSpec::PlayerDrawsCardNotDuringTurn { .. }
        | TriggerSpec::PlayerDrawsCardExceptFirstInDrawStep(_)
        | TriggerSpec::PlayerDrawsCardOutsideOwnDrawStep(_)
        | TriggerSpec::PlayerDrawsNthCardEachTurn { .. }
        | TriggerSpec::PlayerDrawsNumberedCardsEachTurn { .. }
        | TriggerSpec::PlayerDiscardsCard { .. }
        | TriggerSpec::PlayerRevealsCard { .. }
        | TriggerSpec::PlayerPlaysLand { .. }
        | TriggerSpec::PlayerGivesGift(_)
        | TriggerSpec::PlayerSearchesLibrary(_)
        | TriggerSpec::PlayerShufflesLibrary { .. }
        | TriggerSpec::PlayerAddsManaFromSource { .. }
        | TriggerSpec::PlayerTapsForMana { .. }
        | TriggerSpec::PlayerRollsPlanarDie { .. } | TriggerSpec::PlayerRollsToVisitAttractions { .. }
        | TriggerSpec::PlayerRollsResult { .. }
        | TriggerSpec::PlayerRollsResultMatching { .. }
        | TriggerSpec::PlayerRollsNthDie { .. }
        | TriggerSpec::PlayerRollsHighestNaturalResult { .. }
        | TriggerSpec::PlayerRollsDie { .. }
        | TriggerSpec::PlayerCoinFlipResult { .. }
        | TriggerSpec::PlayerSacrifices { .. }
        | TriggerSpec::TokensCreated { .. }
        | TriggerSpec::ThisDealsDamageToPlayer { .. }
        | TriggerSpec::DealsDamageToPlayer { .. }
        | TriggerSpec::DealsExactDamageToObjectOrPlayer { .. }
        | TriggerSpec::DealsNoncombatDamageToPlayer { .. }
        | TriggerSpec::ThisDealsCombatDamageToPlayer { .. }
        | TriggerSpec::DealsCombatDamageToPlayer { .. }
        | TriggerSpec::BeginningOfUpkeep(_)
        | TriggerSpec::BeginningOfDrawStep(_)
        | TriggerSpec::BeginningOfCombat(_)
        | TriggerSpec::BeginningOfEndStep(_)
        | TriggerSpec::BeginningOfTheEndStep
        | TriggerSpec::BeginningOfMonarchEndStep
        | TriggerSpec::BeginningOfMainPhase { .. }
        | TriggerSpec::BeginningOfPrecombatMain(_)
        | TriggerSpec::BeginningOfPostcombatMain { .. }
        | TriggerSpec::DealsCombatDamageToPlayerOneOrMore { .. }
        | TriggerSpec::AttacksYouOrPlaneswalkerYouControl(_)
        | TriggerSpec::AttacksYouOrPlaneswalkerYouControlOneOrMore(_)
        | TriggerSpec::NamedActionParticipant { .. }
        | TriggerSpec::NamedAction { .. }
        | TriggerSpec::KeywordAction { .. }
        | TriggerSpec::KeywordActionTaggedObject { .. }
        | TriggerSpec::KeywordActionFromSource { .. }
        | TriggerSpec::WinsClash { .. }
        | TriggerSpec::Expend { .. } => true,
        TriggerSpec::DamageReceived { target, .. } => matches!(
            target.base(),
            ChooseSpec::Player(_) | ChooseSpec::SpecificPlayer(_) | ChooseSpec::SourceController
        ),
        TriggerSpec::StateBased { .. } => false,
        TriggerSpec::PlayerBecomesTargeted { .. } | TriggerSpec::PlayerTurnsFaceUp { .. } => true,
        TriggerSpec::BecomesTargetedBySourceController {
            source_controller, ..
        }
        | TriggerSpec::PlayerOrObjectBecomesTargetedBySourceController {
            source_controller, ..
        } => *source_controller != PlayerFilter::Any,
        // A card put into an owner-restricted graveyard binds "that player" to the
        // card's owner (e.g. "a card is put into an opponent's graveyard, … have
        // that player lose 2 life"); the runtime resolves it from the zone-change
        // event's owner. A graveyard with no owner restriction is ambiguous.
        TriggerSpec::PutIntoGraveyard(filter) | TriggerSpec::PutIntoGraveyardOneOrMore(filter) => {
            filter.owner.is_some()
        }
        TriggerSpec::Either(left, right) => {
            trigger_binds_iterated_player(left) && trigger_binds_iterated_player(right)
        }
        _ => false,
    }
}

pub use crate::trigger_players::inferred_trigger_player_filter;

pub fn trigger_binds_player_reference_context(trigger: &TriggerSpec) -> bool {
    trigger_binds_iterated_player(trigger)
        || inferred_trigger_player_filter(trigger)
            .as_ref()
            .is_some_and(PlayerFilter::mentions_iterated_player)
}

pub fn trigger_supports_event_value(trigger: &TriggerSpec, spec: &EventValueSpec) -> bool {
    if matches!(spec, EventValueSpec::Amount)
        && ironsmith_compiler_semantic::trigger_references::trigger_binds_grouped_zone_amount(trigger) {
        return true;
    }
    match spec {
        EventValueSpec::ManaSpentOnKeyword { .. } => match trigger {
            TriggerSpec::WithIntro { trigger, .. } | TriggerSpec::ConditionQualified { trigger, .. } =>
                trigger_supports_event_value(trigger, spec),
            TriggerSpec::KeywordActionFromSource { action, .. } => matches!(action,
                crate::events::KeywordActionKind::CumulativeUpkeepPaid
                | crate::events::KeywordActionKind::EchoCostPaid),
            _ => false,
        },
        EventValueSpec::CastSpell(quantity) => {
            ironsmith_compiler_semantic::trigger_references::trigger_cast_event_quantity(trigger) == Some(*quantity)
        }
        EventValueSpec::LoyaltyCountersRemovedToActivate
        | EventValueSpec::LifePaidToActivate
        | EventValueSpec::PermanentsSacrificedToActivate => match trigger {
            TriggerSpec::WithIntro { trigger, .. }
            | TriggerSpec::ConditionQualified { trigger, .. } => {
                trigger_supports_event_value(trigger, spec)
            }
            TriggerSpec::AbilityActivated { .. } => true,
            _ => false,
        },
        EventValueSpec::LifeChange {
            gained,
            for_controller,
        } => {
            let metric = if *gained {
                ironsmith_core::EffectMetric::LifeGained
            } else {
                ironsmith_core::EffectMetric::LifeLost
            };
            ironsmith_compiler_semantic::trigger_references::trigger_life_event_binding(trigger)
                .is_some_and(|event| {
                    event.metric == metric
                        && (!*for_controller || event.player == PlayerFilter::You)
                })
        }
        EventValueSpec::ExcessDamage => match trigger {
            TriggerSpec::WithIntro { trigger, .. }
            | TriggerSpec::ConditionQualified { trigger, .. } => {
                trigger_supports_event_value(trigger, spec)
            }
            TriggerSpec::ThisDealsDamageTo(_)
            | TriggerSpec::ThisDealsCombatDamageTo(_)
            | TriggerSpec::ThisIsDealtDamage
            | TriggerSpec::ThisIsDealtCombatDamage
            | TriggerSpec::IsDealtDamage(_)
            | TriggerSpec::IsDealtCombatDamage(_) => true,
            _ => false,
        },
        EventValueSpec::DieBatchTotal | EventValueSpec::DieResultsAtLeast(_) => {
            ironsmith_compiler_semantic::trigger_references::trigger_die_event_grouped(trigger)
                == Some(true)
        }
        EventValueSpec::DieResult => match trigger {
            TriggerSpec::WithIntro { trigger, .. }
            | TriggerSpec::ConditionQualified { trigger, .. } => {
                trigger_supports_event_value(trigger, spec)
            }
            TriggerSpec::PlayerRollsPlanarDie { .. } | TriggerSpec::PlayerRollsToVisitAttractions { .. }
            | TriggerSpec::PlayerRollsResult { .. }
            | TriggerSpec::PlayerRollsResultMatching { .. }
            | TriggerSpec::PlayerRollsHighestNaturalResult { .. }
            | TriggerSpec::PlayerRollsDie { .. } => true,
            TriggerSpec::Either(left, right) => {
                trigger_supports_event_value(left, spec)
                    && trigger_supports_event_value(right, spec)
            }
            _ => false,
        },
        EventValueSpec::Amount | EventValueSpec::LifeAmount => match trigger {
            TriggerSpec::WithIntro { trigger, .. }
            | TriggerSpec::ConditionQualified { trigger, .. } => {
                trigger_supports_event_value(trigger, spec)
            }
            TriggerSpec::SpellCast {
                filter: Some(filter),
                ..
            }
            | TriggerSpec::SpellCastSameNameCardInZone {
                filter: Some(filter),
                ..
            } if spell_cast_filter_binds_target_count(filter) => true,
            TriggerSpec::PlayerGainsLife { .. }
            | TriggerSpec::YouGainLife
            | TriggerSpec::YouGainLifeCausedBy(_)
            | TriggerSpec::YouGainLifeDuringTurn(_)
            | TriggerSpec::PlayerLosesLife(_)
            | TriggerSpec::PlayerPaysLife(_)
            | TriggerSpec::PlayersLoseLifeOneOrMore(_)
            | TriggerSpec::PlayerLosesLifeDuringTurn { .. }
            | TriggerSpec::ThisIsDealtDamage
            | TriggerSpec::DamageReceived { .. }
            | TriggerSpec::ThisIsDealtCombatDamage
            | TriggerSpec::IsDealtDamage(_)
            | TriggerSpec::IsDealtCombatDamage(_)
            | TriggerSpec::IsDealtExcessNoncombatDamage(_)
                    | TriggerSpec::IsDealtExcessDamage { .. }
            | TriggerSpec::ThisDealsDamage
            | TriggerSpec::ThisDealsDamageTo(_)
            | TriggerSpec::ThisDealsDamageToPlayer { .. }
            | TriggerSpec::DealsDamage { .. }
            | TriggerSpec::DealsDamageTo { .. }
            | TriggerSpec::DealsDamageToPlayer { .. }
            | TriggerSpec::DealsExactDamageToObjectOrPlayer { .. }
            | TriggerSpec::DealsNoncombatDamageToPlayer { .. }
            | TriggerSpec::ThisDealsCombatDamage
            | TriggerSpec::ThisDealsCombatDamageTo(_)
            | TriggerSpec::DealsCombatDamage(_)
            | TriggerSpec::DealsCombatDamageTo { .. }
            | TriggerSpec::ThisDealsCombatDamageToPlayer { .. }
            | TriggerSpec::DealsCombatDamageToPlayer { .. }
            | TriggerSpec::DealsCombatDamageToPlayerOneOrMore { .. }
            | TriggerSpec::AttacksOneOrMore(_)
            | TriggerSpec::AttacksOneOrMoreWithMinTotal { .. }
            | TriggerSpec::AttacksOneOrMoreWithExactTotal { .. }
            | TriggerSpec::AttacksOneOrMoreWithAggregate { .. }
            | TriggerSpec::AttacksYouOrPlaneswalkerYouControlOneOrMore(_)
            | TriggerSpec::NamedActionParticipant { .. }
        | TriggerSpec::NamedAction { .. }
        | TriggerSpec::KeywordAction { .. }
            | TriggerSpec::KeywordActionTaggedObject { .. }
            | TriggerSpec::KeywordActionFromSource { .. }
            | TriggerSpec::CounterPutOn { .. }
            | TriggerSpec::PlayerGetsCounters { .. }
            | TriggerSpec::NthCounterPutOn { .. }
            | TriggerSpec::CounterRemovedFrom { .. }
            | TriggerSpec::TokensCreated { .. }
            | TriggerSpec::EntersBattlefieldOneOrMore { .. } => true,
            // "Whenever damage that would be dealt to you is prevented, put
            // that many ..." (Selfless Squire): the prevented amount.
            TriggerSpec::DamageToPlayerPrevented(_)
            | TriggerSpec::DamagePreventedThisWay { .. } => matches!(spec, EventValueSpec::Amount),
            // "Whenever a mana ability of this creature resolves, ... equal
            // to the amount of mana this creature produced" (Tyvar).
            TriggerSpec::SourceManaAbilityResolves => matches!(spec, EventValueSpec::Amount),
            TriggerSpec::CardsMilled { .. }
            | TriggerSpec::PlayerChangesTapState { .. }
            | TriggerSpec::PhasingChanged { .. } => matches!(spec, EventValueSpec::Amount),
            TriggerSpec::PutIntoExileFromZones { one_or_more, .. } => *one_or_more,
            TriggerSpec::PlayerDiscardsCard { one_or_more, .. } => *one_or_more,
            TriggerSpec::StateBased { .. } => false,
            TriggerSpec::Either(left, right) => {
                trigger_supports_event_value(left, spec)
                    && trigger_supports_event_value(right, spec)
            }
            _ => false,
        },
        EventValueSpec::BlockersBeyondFirst { .. } => match trigger {
            TriggerSpec::WithIntro { trigger, .. }
            | TriggerSpec::ConditionQualified { trigger, .. } => {
                trigger_supports_event_value(trigger, spec)
            }
            TriggerSpec::ThisBecomesBlocked
            | TriggerSpec::BecomesBlocked(_)
            | TriggerSpec::ThisBecomesBlockedByObject(_) => true,
            TriggerSpec::Either(left, right) => {
                trigger_supports_event_value(left, spec)
                    && trigger_supports_event_value(right, spec)
            }
            _ => false,
        },
    }
}

use ironsmith_compiler_semantic::trigger_references::spell_cast_filter_binds_target_count;

pub fn compile_trigger_effects(
    trigger: Option<&TriggerSpec>,
    effects: &[EffectAst],
) -> Result<(Vec<Effect>, Vec<ChooseSpec>), CardTextError> {
    let lowered =
        compile_trigger_effects_with_imports(trigger, effects, &ReferenceImports::default())?;
    Ok((lowered.effects.to_vec(), lowered.choices))
}

pub fn compile_trigger_effects_with_imports(
    trigger: Option<&TriggerSpec>,
    effects: &[EffectAst],
    imports: &ReferenceImports,
) -> Result<LoweredEffects, CardTextError> {
    let prepared =
        super::stage_effects_with_trigger_context_for_lowering(trigger, effects, imports.clone())?;
    super::materialize_prepared_effects_with_trigger_context(&prepared)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graveyard_surface(trigger: TriggerSpec) -> crate::triggers::GraveyardTriggerSurface {
        let trigger = compile_trigger_spec(trigger);
        let crate::triggers::TriggerKind::ZoneChange(zone_change) = trigger.kind else {
            panic!("authored graveyard trigger did not lower to a zone-change trigger");
        };
        zone_change
            .graveyard_surface
            .expect("authored graveyard wording should be retained")
    }

    #[test]
    fn authored_graveyard_wording_survives_trigger_lowering() {
        assert_eq!(
            graveyard_surface(TriggerSpec::Dies(
                crate::target::ObjectFilter::planeswalker()
            )),
            crate::triggers::GraveyardTriggerSurface::Dies
        );
        assert_eq!(
            graveyard_surface(TriggerSpec::PutIntoGraveyardFromZone {
                filter: crate::target::ObjectFilter::creature(),
                from: crate::zone::Zone::Battlefield,
                one_or_more: false,
                cause_filter: None,
            }),
            crate::triggers::GraveyardTriggerSurface::PutIntoGraveyard
        );
    }

    #[test]
    fn each_player_phase_triggers_bind_relative_players_from_the_event() {
        for trigger in [
            TriggerSpec::BeginningOfUpkeep(PlayerFilter::Any),
            TriggerSpec::BeginningOfDrawStep(PlayerFilter::Any),
            TriggerSpec::BeginningOfCombat(PlayerFilter::Any),
            TriggerSpec::BeginningOfEndStep(PlayerFilter::Any),
            TriggerSpec::BeginningOfPrecombatMain(PlayerFilter::Any),
            TriggerSpec::BeginningOfPostcombatMain {
                player: PlayerFilter::Any,
                surface: ironsmith_core::trigger_model::PostcombatMainPhaseSurface::PostcombatMain,
            },
        ] {
            assert_eq!(
                inferred_trigger_player_filter(&trigger),
                Some(PlayerFilter::IteratedPlayer),
                "phase trigger must preserve its concrete event participant: {trigger:?}"
            );
            assert!(trigger_binds_player_reference_context(&trigger));
        }
    }

    #[test]
    fn non_phase_any_filter_does_not_claim_a_player_iteration_scope() {
        let trigger = TriggerSpec::WinsClash {
            player: PlayerFilter::Any,
            surface: ironsmith_core::ClashWinTriggerSurface::WinAClash,
        };
        assert_eq!(
            inferred_trigger_player_filter(&trigger),
            Some(PlayerFilter::Active)
        );
    }
}
