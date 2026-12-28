//! "Whenever an ability of [filter] is activated" trigger.

use crate::events::EventKind;
use crate::events::spells::AbilityActivatedEvent;
use crate::filter::ObjectFilterExt as _;
use crate::filter::PlayerFilterExt;
use crate::target::{ObjectFilter, PlayerFilter};
use crate::triggers::TriggerEvent;
use crate::triggers::matcher_trait::{TriggerContext, TriggerMatcher};
use crate::zone::Zone;

#[derive(Debug, Clone, PartialEq)]
pub struct AbilityActivatedTrigger {
    pub activator: PlayerFilter,
    pub filter: ObjectFilter,
    pub non_mana_only: bool,
    pub loyalty_only: bool,
    pub activation_cost_has_tap: Option<bool>,
}

impl AbilityActivatedTrigger {
    pub fn new(activator: PlayerFilter, filter: ObjectFilter, non_mana_only: bool) -> Self {
        Self {
            activator,
            filter,
            non_mana_only,
            loyalty_only: false,
            activation_cost_has_tap: None,
        }
    }

    pub fn loyalty_only(mut self, loyalty_only: bool) -> Self {
        self.loyalty_only = loyalty_only;
        self
    }

    pub fn activation_cost_has_tap(mut self, activation_cost_has_tap: Option<bool>) -> Self {
        self.activation_cost_has_tap = activation_cost_has_tap;
        self
    }
}

fn activate_verb(subject: &str) -> &'static str {
    if subject.eq_ignore_ascii_case("you") || subject.eq_ignore_ascii_case("they") {
        "activate"
    } else {
        "activates"
    }
}

fn source_filter_phrase(filter: &ObjectFilter) -> String {
    let description = filter.description();
    // A self-reference ("this creature") is a demonstrative: no article.
    if filter.source {
        return description;
    }
    let lower = description.to_ascii_lowercase();
    if lower.starts_with("a ")
        || lower.starts_with("an ")
        || lower.starts_with("the ")
        || lower.starts_with("target ")
        || lower.starts_with("each ")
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

fn normalize_ability_marker(marker: &str) -> String {
    let normalized = marker.trim().to_ascii_lowercase();
    normalized
        .strip_suffix(" abilities")
        .or_else(|| normalized.strip_suffix(" ability"))
        .unwrap_or(&normalized)
        .trim()
        .to_string()
}

/// Whether a filter carries the activated ability's own targeting
/// constraints ("an ability that targets only this creature"). A permanent
/// source never targets, so these fields describe the activation's stack
/// entry rather than the source object.
fn filter_has_ability_target_constraints(filter: &ObjectFilter) -> bool {
    filter.targets_player.is_some()
        || filter.targets_object.is_some()
        || filter.targets_only_player.is_some()
        || filter.targets_only_object.is_some()
        || filter.target_count.is_some()
}

/// Split a trigger filter into its source part and the activation's
/// targeting part.
fn split_ability_target_constraints(filter: &ObjectFilter) -> (ObjectFilter, ObjectFilter) {
    let mut source = filter.clone();
    let mut targets = ObjectFilter::default();
    targets.targets_player = source.targets_player.take();
    targets.targets_object = source.targets_object.take();
    targets.targets_any_of = std::mem::take(&mut source.targets_any_of);
    targets.targets_only_player = source.targets_only_player.take();
    targets.targets_only_object = source.targets_only_object.take();
    targets.targets_only_any_of = std::mem::take(&mut source.targets_only_any_of);
    targets.target_count = source.target_count.take();
    targets.union_surface = source.union_surface.clone();
    (source, targets)
}

fn is_structural_ninjutsu_ability(ability: &crate::ability::Ability) -> bool {
    let crate::ability::AbilityKind::Activated(activated) = &ability.kind else {
        return false;
    };
    if ability.functional_zones != [Zone::Hand]
        || !activated.choices.is_empty()
        || !matches!(
            activated.timing,
            crate::ability::ActivationTiming::DuringCombat
        )
        || !activated.additional_restrictions.is_empty()
        || !activated.activation_restrictions.is_empty()
        || activated.activation_condition.is_some()
        || !activated.mana_usage_restrictions.is_empty()
    {
        return false;
    }

    let Some(costs) = activated.mana_cost.as_all() else {
        return false;
    };
    let has_ninjutsu_cost = costs.iter().any(|cost| {
        cost.effect_ref().is_some_and(|effect| {
            effect
                .downcast_ref::<crate::effects::NinjutsuCostEffect>()
                .is_some()
        })
    });
    let effects = activated.effects.flattened_default_effects();
    has_ninjutsu_cost
        && effects.len() == 1
        && effects[0]
            .downcast_ref::<crate::effects::NinjutsuEffect>()
            .is_some()
}

/// Embalm (CR 702.128a) and eternalize (CR 702.129a) are keyword activated
/// abilities built without an authored activation label. Recognize them by
/// their defining structure: a graveyard ability whose only effect creates a
/// token copy of its source that is a Zombie with no mana cost, white
/// (embalm) or black and 4/4 (eternalize).
fn is_structural_graveyard_copy_keyword_ability(
    ability: &crate::ability::Ability,
    marker: &str,
) -> bool {
    let crate::ability::AbilityKind::Activated(activated) = &ability.kind else {
        return false;
    };
    if ability.functional_zones != [Zone::Graveyard] {
        return false;
    }
    let effects = activated.effects.flattened_default_effects();
    let [effect] = effects else {
        return false;
    };
    let Some(copy) = effect.downcast_ref::<crate::effects::CreateTokenCopyEffect>() else {
        return false;
    };
    if !matches!(copy.target.base(), crate::target::ChooseSpec::Source)
        || !copy.clear_mana_cost
        || !copy.added_subtypes.contains(&crate::types::Subtype::Zombie)
    {
        return false;
    }
    match marker {
        "embalm" => {
            copy.set_colors == Some(crate::color::ColorSet::WHITE)
                && copy.set_base_power_toughness.is_none()
        }
        "eternalize" => {
            copy.set_colors == Some(crate::color::ColorSet::BLACK)
                && copy.set_base_power_toughness == Some((4, 4))
        }
        _ => false,
    }
}

fn activated_ability_has_marker(ability: &crate::ability::Ability, marker: &str) -> bool {
    let marker = normalize_ability_marker(marker);
    if marker.is_empty() {
        return false;
    }
    // "an eternalize or embalm ability": a disjunctive marker names an
    // ability carrying any one of the listed keywords.
    if marker.contains(" or ") {
        return marker
            .split(" or ")
            .any(|alternative| activated_ability_has_marker(ability, alternative));
    }
    if is_structural_graveyard_copy_keyword_ability(ability, &marker) {
        return true;
    }
    let crate::ability::AbilityKind::Activated(activated) = &ability.kind else {
        return false;
    };

    // A keyword attached directly to the activated program (for example
    // outlast) need not also carry a presentation label.
    if activated.effects.keyword.as_deref()
        .is_some_and(|keyword| normalize_ability_marker(keyword) == marker)
    {
        return true;
    }
    let has_presentation_marker = activated.additional_restrictions.iter().any(|restriction| {
        let Some(label) = restriction.strip_prefix("__ironsmith_activation_label:") else {
            return false;
        };
        let label = normalize_ability_marker(label);
        label == marker || label.split_whitespace().next() == Some(marker.as_str())
    });
    has_presentation_marker
        || (marker == "ninjutsu" && is_structural_ninjutsu_ability(ability))
        // CR 702.177a: an exhaust ability is identified by its once-only
        // activation restriction even when no presentation label survives.
        || (marker == "exhaust" && activated.is_exhaust_ability())
}

fn named_ability_phrase(marker: &str) -> String {
    let marker = normalize_ability_marker(marker);
    let article = if marker
        .chars()
        .next()
        .is_some_and(|ch| matches!(ch, 'a' | 'e' | 'i' | 'o' | 'u'))
    {
        "an"
    } else {
        "a"
    };
    format!("{article} {marker} ability")
}

impl TriggerMatcher for AbilityActivatedTrigger {
    fn matches(&self, event: &TriggerEvent, ctx: &TriggerContext) -> bool {
        if event.kind() != EventKind::AbilityActivated {
            return false;
        }
        let Some(e) = event.downcast::<AbilityActivatedEvent>() else {
            return false;
        };
        if self.non_mana_only && e.is_mana_ability {
            return false;
        }
        if self.loyalty_only && !e.is_loyalty_ability {
            return false;
        }
        if self.filter.has_x_in_cost && !e.activation_cost_has_x {
            return false;
        }
        if let Some(required) = self.activation_cost_has_tap
            && e.activation_cost_has_tap != required
        {
            return false;
        }
        if !self.activator.matches_player(e.activator, &ctx.filter_ctx) {
            return false;
        }

        let mut source_filter = self.filter.clone();
        source_filter.has_x_in_cost = false;
        if filter_has_ability_target_constraints(&source_filter) {
            let (source_only, target_filter) = split_ability_target_constraints(&source_filter);
            source_filter = source_only;
            // CR 603.2: the ability's targets are chosen as it is put on the
            // stack, before the activation event triggers anything.
            let Some(provenance) = e.stack_entry_provenance else {
                return false;
            };
            let Some(entry) = ctx
                .game
                .stack
                .iter()
                .find(|entry| entry.is_ability && entry.provenance == provenance)
            else {
                return false;
            };
            let targets_match = if let Some(obj) = ctx.game.object(e.source) {
                target_filter.matches_shared_tail(obj, &ctx.filter_ctx, ctx.game, Some(entry))
            } else if let Some(snapshot) = e.snapshot.as_ref() {
                target_filter.matches_shared_tail(snapshot, &ctx.filter_ctx, ctx.game, Some(entry))
            } else {
                false
            };
            if !targets_match {
                return false;
            }
        }
        if !source_filter.ability_markers.is_empty()
            || !source_filter.excluded_ability_markers.is_empty()
        {
            let Some(ability) = e.activated_ability.as_ref() else {
                return false;
            };
            if source_filter
                .ability_markers
                .iter()
                .any(|marker| !activated_ability_has_marker(ability, marker))
                || source_filter
                    .excluded_ability_markers
                    .iter()
                    .any(|marker| activated_ability_has_marker(ability, marker))
            {
                return false;
            }
            source_filter.ability_markers.clear();
            source_filter.excluded_ability_markers.clear();
        }
        if let Some(obj) = ctx.game.object(e.source) {
            source_filter.matches(obj, &ctx.filter_ctx, ctx.game)
        } else if let Some(snapshot) = e.snapshot.as_ref() {
            source_filter.matches_snapshot(snapshot, &ctx.filter_ctx, ctx.game)
        } else {
            false
        }
    }

    fn subscribed_kinds(&self) -> Option<Vec<EventKind>> {
        Some(vec![EventKind::AbilityActivated])
    }

    fn display_lead(&self) -> Option<crate::triggers::TriggerLead> {
        // The sentences without a reading are passive "Whenever" forms.
        Some(self.clause_reading().map_or(crate::triggers::TriggerLead::Whenever, |reading| reading.lead))
    }

    fn display(&self) -> String {
        match self.display_parts() {
            Ok(reading) => reading.text(),
            Err(passive) => passive,
        }
    }

    fn clause_reading(&self) -> Option<crate::triggers::TriggerClauseReading> {
        self.display_parts().ok()
    }
}

impl AbilityActivatedTrigger {
    /// "Whenever <activator> activate(s) <ability ...>" in typed parts; `Err`
    /// carries the passive "an ability of equipped creature is activated"
    /// sentence, which has no activating subject.
    fn display_parts(&self) -> Result<crate::triggers::TriggerClauseReading, String> {
        let subject = self.activator.description();
        let verb = activate_verb(&subject);
        let mut source_filter = self.filter.clone();
        source_filter.has_x_in_cost = false;
        let mut target_clause = None;
        if filter_has_ability_target_constraints(&source_filter) {
            let (source_only, target_filter) = split_ability_target_constraints(&source_filter);
            source_filter = source_only;
            let description = target_filter.description();
            target_clause = description
                .find("that targets")
                .map(|idx| description[idx..].to_string());
        }
        let named_marker = match (
            source_filter.ability_markers.as_slice(),
            source_filter.excluded_ability_markers.as_slice(),
        ) {
            ([marker], []) => Some(marker.clone()),
            _ => None,
        };
        if named_marker.is_some() {
            source_filter.ability_markers.clear();
        }
        let mut ability = if self.loyalty_only {
            "a loyalty ability".to_string()
        } else if let Some(marker) = named_marker.as_deref() {
            named_ability_phrase(marker)
        } else {
            "an ability".to_string()
        };
        if let Some(target_clause) = target_clause {
            ability = format!("{ability} {target_clause}");
        }
        let mut source_description = source_filter_phrase(&source_filter);
        // Battlefield is often implicit in permanent-filter prose, but an
        // activation can originate in other zones. Preserve this restriction.
        if source_filter.zone == Some(Zone::Battlefield)
            && source_filter.has_activation_source_battlefield_surface()
            && !source_description.contains("on the battlefield")
        {
            source_description.push_str(" on the battlefield");
        }
        if source_filter.chosen_creature_type {
            source_description = source_description.replace("of the chosen type", "of that type");
        }
        // "Whenever an ability of equipped creature is activated, if it
        // isn't a mana ability" (Illusionist's Bracers): any player's
        // activation of the attached creature's ability reads passively.
        let passive_attached = self.activator == PlayerFilter::Any
            && !self.loyalty_only
            && named_marker.is_none()
            && matches!(
                source_description.as_str(),
                "an equipped creature" | "the equipped creature" | "equipped creature"
            );
        // Everything after the verb (or, for the passive form, the whole
        // sentence): the later riders attach to it.
        let mut text = if passive_attached {
            format!("Whenever {ability} of equipped creature is activated")
        } else if source_filter == ObjectFilter::default() {
            ability
        } else {
            format!("{ability} of {}", source_description)
        };
        if self.filter.has_x_in_cost {
            text.push_str(" with {X} in its activation cost");
        }
        if self.non_mana_only && !self.loyalty_only {
            text.push_str(
                if passive_attached
                    || (source_filter.zone == Some(Zone::Battlefield)
                        && source_filter.has_activation_source_battlefield_surface())
                {
                    ", if it isn't a mana ability"
                } else {
                    " that isn't a mana ability"
                },
            );
        }
        match self.activation_cost_has_tap {
            Some(true) => text.push_str(" with {T} in its activation cost"),
            Some(false) => text.push_str(" without {T} in its activation cost"),
            None => {}
        }
        if passive_attached {
            return Err(text);
        }
        Ok(crate::triggers::TriggerClauseReading {
            lead: crate::triggers::TriggerLead::Whenever,
            event: crate::triggers::TriggerEventKind::ActivatesAbility,
            subject: crate::triggers::TriggerNounPhrase::bare(subject),
            subject_plural: false,
            subject_player: Some(self.activator.clone()),
            verb: verb.to_string(),
            object: Some(crate::triggers::TriggerNounPhrase::bare(text)),
            qualifiers: Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mana::{ManaCost, ManaSymbol};
    use crate::provenance::ProvNodeId;
    use crate::types::{CardType, Subtype};

    #[test]
    fn activation_source_zone_display_preserves_explicit_scope() {
        for kind in [CardType::Artifact, CardType::Creature, CardType::Land] {
            for zone in [None, Some(Zone::Battlefield), Some(Zone::Graveyard)] {
                let mut filter = ObjectFilter::default();
                filter.card_types = vec![kind];
                filter.zone = zone;
                filter.set_activation_source_battlefield_surface(zone == Some(Zone::Battlefield));
                let text =
                    AbilityActivatedTrigger::new(PlayerFilter::Opponent, filter, true).display();
                assert_eq!(
                    text.contains("on the battlefield"),
                    zone == Some(Zone::Battlefield),
                    "{text}"
                );
                assert!(text.contains("isn't a mana ability"), "{text}");
                if zone == Some(Zone::Graveyard) {
                    assert!(text.contains("graveyard"), "{text}");
                }
            }
        }
    }

    #[test]
    fn test_display() {
        let trigger =
            AbilityActivatedTrigger::new(PlayerFilter::Any, ObjectFilter::default(), false);
        assert!(trigger.display().contains("activates"));
    }

    #[test]
    fn named_ninjutsu_trigger_renders_and_matches_the_activated_ability() {
        let trigger = AbilityActivatedTrigger::new(
            PlayerFilter::You,
            ObjectFilter::default().with_ability_marker("ninjutsu"),
            false,
        );
        assert_eq!(
            trigger.display(),
            "Whenever you activate a ninjutsu ability"
        );

        let definition = crate::cards::builders::CardDefinitionBuilder::new(
            crate::ids::CardId::new(),
            "Ninjutsu Source",
        )
        .card_types(vec![CardType::Creature])
        .ninjutsu(ManaCost::from_pips(vec![vec![ManaSymbol::Blue]]))
        .build();
        let ability = definition
            .abilities
            .iter()
            .find(|ability| matches!(ability.kind, crate::ability::AbilityKind::Activated(_)))
            .cloned()
            .expect("ninjutsu builder should add an activated ability");

        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = crate::ids::PlayerId::from_index(0);
        let source = game.create_object_from_definition(&definition, alice, Zone::Hand);
        let ctx = TriggerContext::for_source(crate::ids::ObjectId::from_raw(999), alice, &game);
        let event = TriggerEvent::new_with_provenance(
            AbilityActivatedEvent::new(source, alice, false).with_activated_ability(Some(ability)),
            ProvNodeId::default(),
        );
        assert!(trigger.matches(&event, &ctx));

        let unspecified_ability_event = TriggerEvent::new_with_provenance(
            AbilityActivatedEvent::new(source, alice, false),
            ProvNodeId::default(),
        );
        assert!(!trigger.matches(&unspecified_ability_event, &ctx));
    }

    #[test]
    fn chosen_subtype_trigger_matches_only_activated_abilities_of_that_subtype() {
        let mut filter = ObjectFilter::planeswalker();
        filter.chosen_creature_type = true;
        let trigger = AbilityActivatedTrigger::new(PlayerFilter::You, filter, false);
        let ordinary =
            AbilityActivatedTrigger::new(PlayerFilter::You, ObjectFilter::planeswalker(), false);
        assert_eq!(
            trigger.display(),
            "Whenever you activate an ability of a planeswalker of that type"
        );

        let planeswalker = |name: &str, subtype| {
            crate::cards::builders::CardDefinitionBuilder::new(crate::ids::CardId::new(), name)
                .card_types(vec![CardType::Planeswalker])
                .subtypes(vec![subtype])
                .build()
        };
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = crate::ids::PlayerId::from_index(0);
        let trigger_source = game.create_object_from_definition(
            &crate::cards::builders::CardDefinitionBuilder::new(
                crate::ids::CardId::new(),
                "Subtype Chooser",
            )
            .card_types(vec![CardType::Creature])
            .build(),
            alice,
            Zone::Battlefield,
        );
        let jace = game.create_object_from_definition(
            &planeswalker("Jace Probe", Subtype::Jace),
            alice,
            Zone::Battlefield,
        );
        let chandra = game.create_object_from_definition(
            &planeswalker("Chandra Probe", Subtype::Chandra),
            alice,
            Zone::Battlefield,
        );
        game.set_chosen_subtype(trigger_source, Subtype::Jace);
        let ctx = TriggerContext::for_source(trigger_source, alice, &game);
        let event = |source| {
            TriggerEvent::new_with_provenance(
                AbilityActivatedEvent::new(source, alice, false),
                ProvNodeId::default(),
            )
        };

        assert!(trigger.matches(&event(jace), &ctx));
        assert!(!trigger.matches(&event(chandra), &ctx));
        assert!(ordinary.matches(&event(chandra), &ctx));
    }
}
