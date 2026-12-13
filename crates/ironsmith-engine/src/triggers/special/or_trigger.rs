//! Or trigger combinator - matches if any of the inner triggers match.

use crate::target::{ObjectFilter, PlayerFilter};
use crate::triggers::matcher_trait::{TriggerContext, TriggerMatcher};
use crate::triggers::{
    AbilityActivatedTrigger, AttacksTrigger, AttacksYouTrigger, BlocksTrigger, CountMode,
    DealsDamageToTrigger, DealsDamageTrigger, PermanentBecomesTappedTrigger, PlayerRelation,
    SpellCastTrigger, SpellCopiedTrigger, ThisAttacksTrigger, ThisBlocksTrigger,
    ThisDealsDamageToTrigger, ThisDealsDamageTrigger, TransformsTrigger, Trigger, TriggerEvent,
    ZoneChangeTrigger, ZonePattern,
};
use crate::types::{CardType, Subtype};
use crate::zone::Zone;

fn object_filter_is_your_commander(filter: &ObjectFilter, card_types: &[CardType]) -> bool {
    if filter.card_types != card_types {
        return false;
    }
    let mut normalized = filter.clone();
    normalized.zone = None;
    normalized.card_types.clear();
    normalized
        == ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
            owner: Some(PlayerFilter::You),
            is_commander: true,
            ..Default::default()
        })
}

fn object_filter_is_plain_card_type(filter: &ObjectFilter, card_type: CardType) -> bool {
    if filter.card_types.len() != 1 || filter.card_types[0] != card_type {
        return false;
    }
    let mut normalized = filter.clone();
    normalized.zone = None;
    normalized.card_types.clear();
    normalized == ObjectFilter::default()
}

fn object_filter_is_plain_subtype(filter: &ObjectFilter, subtype: Subtype) -> bool {
    if filter.subtypes.len() != 1 || filter.subtypes[0] != subtype {
        return false;
    }
    let mut normalized = filter.clone();
    normalized.zone = None;
    normalized.subtypes.clear();
    normalized == ObjectFilter::default()
}

fn is_this_enters_battlefield_trigger(trigger: &ZoneChangeTrigger) -> bool {
    trigger.this_object
        && trigger.from == ZonePattern::Any
        && trigger.to == ZonePattern::Specific(Zone::Battlefield)
        && trigger.player == PlayerRelation::Any
        && trigger.cause_filter.is_none()
        && trigger.origin_condition.is_none()
        && trigger.during_turn.is_none()
        && trigger.timing.is_none()
        && trigger.count_mode == CountMode::Each
}

fn is_this_dies_trigger(trigger: &ZoneChangeTrigger) -> bool {
    trigger.this_object
        && trigger.from == ZonePattern::Specific(Zone::Battlefield)
        && trigger.to == ZonePattern::Specific(Zone::Graveyard)
        && trigger.player == PlayerRelation::Any
        && trigger.cause_filter.is_none()
        && trigger.during_turn.is_none()
        && trigger.timing.is_none()
        && trigger.count_mode == CountMode::Each
}

fn strip_leading_article(text: &str) -> &str {
    text.strip_prefix("a ")
        .or_else(|| text.strip_prefix("an "))
        .or_else(|| text.strip_prefix("the "))
        .unwrap_or(text)
}

/// The attacker/blocker subject keeps its article ("a creature you
/// control"), except an attachment subject ("enchanted creature").
fn combat_pair_subject(filter: &ObjectFilter) -> String {
    let described = filter.description();
    // "an equipped creature you control other than Rhuk": the
    // other-than-source description carries its own determiner.
    let attachment = !(filter.other && filter.has_other_than_source_surface())
        && (filter.tagged_constraints.iter().any(|constraint| {
            constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                && matches!(constraint.tag.as_str(), "enchanted" | "equipped")
        }) || described.starts_with("an enchanted ")
            || described.starts_with("an equipped "));
    if attachment {
        strip_leading_article(&described).to_string()
    } else {
        described
    }
}

fn pluralize_damage_recipient(text: &str) -> String {
    let text = strip_leading_article(text);
    if text.ends_with('s') {
        return text.to_string();
    }
    if let Some(stem) = text.strip_suffix("card") {
        return format!("{stem}cards");
    }
    if let Some(stem) = text.strip_suffix('y')
        && !stem
            .chars()
            .last()
            .is_some_and(|ch| matches!(ch.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u'))
    {
        return format!("{stem}ies");
    }
    format!("{text}s")
}

fn source_or_matching_subject(filter: &ObjectFilter) -> Option<String> {
    if !filter.source {
        return Some(filter.description());
    }
    let source_text = filter.source_surface.as_ref()?.display_text();
    let mut other_filter = filter.clone();
    other_filter.source = false;
    other_filter.source_surface = None;
    let other_subject = strip_leading_article(&other_filter.description()).to_string();
    if other_subject.is_empty() {
        return None;
    }
    Some(format!("{source_text} or another {other_subject}"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CastOrActivateComponent {
    InstantOrSorcery,
    LoyaltyAbility,
}

/// A trigger that matches if any of the inner triggers match.
///
/// This is useful for cards like Tivit, Seller of Secrets which trigger
/// "whenever ~ enters the battlefield or deals combat damage to a player".
///
/// # Example
///
/// ```ignore
/// let trigger = Trigger::or(vec![
///     Trigger::this_enters_battlefield(),
///     Trigger::this_deals_combat_damage_to_player(PlayerFilter::Any),
/// ]);
/// ```
#[derive(Debug, Clone)]
pub struct OrTrigger {
    /// The inner triggers - matches if any of these match.
    pub triggers: Vec<Trigger>,
}

impl OrTrigger {
    /// "Whenever you play a land or cast a spell from anywhere other than
    /// your hand" (Shadow of the Goblin): one origin restriction shared by
    /// the land play and the spell cast is written once, after both verbs.
    fn land_or_spell_not_from_hand_display(&self) -> Option<String> {
        let [land, spell] = self.triggers.as_slice() else {
            return None;
        };
        let land = land.downcast_ref::<crate::triggers::PlayerPlaysLandTrigger>()?;
        let spell = spell.downcast_ref::<crate::triggers::SpellCastTrigger>()?;
        if land.filter.excluded_cast_origin_zone != Some(crate::zone::Zone::Hand)
            || !spell.from_not_hand
            || land.player != spell.caster
            || land.player != crate::target::PlayerFilter::You
        {
            return None;
        }
        const ORIGIN: &str = " from anywhere other than your hand";
        let land_text = land.display();
        let land_text = land_text.strip_suffix(ORIGIN)?;
        let spell_text = spell.display();
        let spell_body = spell_text.strip_prefix("Whenever you ")?;
        if !spell_body.ends_with(ORIGIN) {
            return None;
        }
        Some(format!("{land_text} or {spell_body}"))
    }
}

impl OrTrigger {
    /// Create a new OrTrigger with the given triggers.
    pub fn new(triggers: Vec<Trigger>) -> Self {
        Self { triggers }
    }

    /// Create an OrTrigger from exactly two triggers.
    pub fn two(a: Trigger, b: Trigger) -> Self {
        Self::new(vec![a, b])
    }

    fn serial_zone_change_disjunction_display(&self) -> Option<String> {
        fn collect(trigger: &Trigger, displays: &mut Vec<String>) -> bool {
            if let Some(or_trigger) = trigger.downcast_ref::<OrTrigger>() {
                return or_trigger
                    .triggers
                    .iter()
                    .all(|branch| collect(branch, displays));
            }
            if trigger.downcast_ref::<ZoneChangeTrigger>().is_none()
                && trigger
                    .downcast_ref::<crate::triggers::CardsLeaveYourGraveyardTrigger>()
                    .is_none()
            {
                return false;
            }
            displays.push(trigger.display());
            true
        }

        let mut displays = Vec::new();
        if !self
            .triggers
            .iter()
            .all(|trigger| collect(trigger, &mut displays))
            || displays.len() < 3
        {
            return None;
        }
        let intro = if displays[0].starts_with("Whenever ") {
            "Whenever"
        } else if displays[0].starts_with("When ") {
            "When"
        } else {
            return None;
        };
        let bodies = displays
            .iter()
            .map(|display| {
                display
                    .strip_prefix("Whenever ")
                    .or_else(|| display.strip_prefix("When "))
                    .unwrap_or(display)
            })
            .collect::<Vec<_>>();
        Some(format!("{intro} {}", bodies.join(", or ")))
    }

    /// "Whenever you waterbend, earthbend, firebend, or airbend": a serial
    /// disjunction of your single-word keyword actions shares one subject.
    fn you_keyword_actions_display(&self) -> Option<String> {
        fn collect(trigger: &Trigger, verbs: &mut Vec<String>) -> bool {
            if let Some(or_trigger) = trigger.downcast_ref::<OrTrigger>() {
                return or_trigger
                    .triggers
                    .iter()
                    .all(|branch| collect(branch, verbs));
            }
            if trigger
                .downcast_ref::<crate::triggers::KeywordActionTrigger>()
                .is_none()
            {
                return false;
            }
            let display = trigger.display();
            let Some(verb) = display.strip_prefix("Whenever you ") else {
                return false;
            };
            if verb.is_empty() || verb.contains(' ') {
                return false;
            }
            verbs.push(verb.to_string());
            true
        }
        let mut verbs = Vec::new();
        if !self.triggers.iter().all(|trigger| collect(trigger, &mut verbs)) || verbs.len() < 2 {
            return None;
        }
        let last = verbs.pop()?;
        if verbs.len() == 1 {
            return Some(format!("Whenever you {} or {last}", verbs[0]));
        }
        Some(format!("Whenever you {}, or {last}", verbs.join(", ")))
    }

    fn reciprocal_enchanted_opponent_attacks_display(&self) -> Option<String> {
        let [you_attack, they_attack] = self.triggers.as_slice() else {
            return None;
        };
        let you_attack = you_attack.downcast_ref::<AttacksTrigger>()?;
        let they_attack = they_attack.downcast_ref::<AttacksYouTrigger>()?;
        if !you_attack.one_or_more
            || you_attack.min_total_attackers != 1
            || you_attack.max_total_attackers.is_some()
            || !they_attack.one_or_more
        {
            return None;
        }

        let mut your_attack_filter = you_attack.filter.clone();
        let attacked_player = your_attack_filter
            .attacking_player_or_planeswalker_controlled_by
            .take()?;
        if !matches!(
            &attacked_player,
            PlayerFilter::TaggedPlayer(tag) if tag.as_str() == "enchanted"
        ) || your_attack_filter.targets_only_player.is_some()
            || your_attack_filter != ObjectFilter::creature().you_control()
        {
            return None;
        }

        let their_attack_filter = ObjectFilter::creature().controlled_by(attacked_player);
        if they_attack.filter != their_attack_filter {
            return None;
        }

        Some(
            "Whenever you attack enchanted opponent or a planeswalker they control or when they attack you or a planeswalker you control"
                .to_string(),
        )
    }

    fn self_attacks_or_blocks_display(&self) -> Option<String> {
        let [first, second] = self.triggers.as_slice() else {
            return None;
        };
        // Explicit inner introductions may intentionally differ. The parser
        // puts the authored introduction on the outer Or trigger, so the
        // ordinary source-scoped pair has no inner surface to erase here.
        if first.intro_surface().is_some() || second.intro_surface().is_some() {
            return None;
        }
        let action = if first.downcast_ref::<ThisAttacksTrigger>().is_some()
            && second.downcast_ref::<ThisBlocksTrigger>().is_some()
        {
            "attacks or blocks"
        } else if first.downcast_ref::<ThisBlocksTrigger>().is_some()
            && second.downcast_ref::<ThisAttacksTrigger>().is_some()
        {
            "blocks or attacks"
        } else if let (Some(attacks), Some(_)) = (
            first.downcast_ref::<AttacksTrigger>(),
            second.downcast_ref::<ThisBlocksTrigger>(),
        ) {
            // "Whenever Ashcoat attacks or blocks": a named source attack
            // paired with the source's own block shares one subject.
            if !attacks.filter.is_source_only()
                || attacks.one_or_more
                || attacks.min_total_attackers != 1
                || attacks.max_total_attackers.is_some()
            {
                return None;
            }
            return Some(format!(
                "Whenever {} attacks or blocks",
                combat_pair_subject(&attacks.filter)
            ));
        } else if let (Some(attacks), Some(blocks)) = (
            first.downcast_ref::<AttacksTrigger>(),
            second.downcast_ref::<BlocksTrigger>(),
        ) {
            if attacks.one_or_more
                || attacks.min_total_attackers != 1
                || attacks.max_total_attackers.is_some()
                || blocks.one_or_more
                || attacks.filter != blocks.filter
            {
                return None;
            }
            return Some(format!(
                "Whenever {} attacks or blocks",
                combat_pair_subject(&attacks.filter)
            ));
        } else if let (Some(blocks), Some(attacks)) = (
            first.downcast_ref::<BlocksTrigger>(),
            second.downcast_ref::<AttacksTrigger>(),
        ) {
            if blocks.one_or_more
                || attacks.one_or_more
                || attacks.min_total_attackers != 1
                || attacks.max_total_attackers.is_some()
                || attacks.filter != blocks.filter
            {
                return None;
            }
            return Some(format!(
                "Whenever {} blocks or attacks",
                combat_pair_subject(&attacks.filter)
            ));
        } else {
            return None;
        };
        Some(format!("Whenever this creature {action}"))
    }

    fn self_enters_or_attacks_display(&self) -> Option<String> {
        let [first, second] = self.triggers.as_slice() else {
            return None;
        };
        let (zone_change, attacks_first, named_attacks) = if let (Some(zone_change), Some(_)) = (
            first.downcast_ref::<ZoneChangeTrigger>(),
            second.downcast_ref::<ThisAttacksTrigger>(),
        ) {
            (zone_change, false, None)
        } else if let (Some(_), Some(zone_change)) = (
            first.downcast_ref::<ThisAttacksTrigger>(),
            second.downcast_ref::<ZoneChangeTrigger>(),
        ) {
            (zone_change, true, None)
        } else if let (Some(zone_change), Some(attacks)) = (
            first.downcast_ref::<ZoneChangeTrigger>(),
            second.downcast_ref::<AttacksTrigger>(),
        ) {
            (zone_change, false, Some(attacks))
        } else if let (Some(attacks), Some(zone_change)) = (
            first.downcast_ref::<AttacksTrigger>(),
            second.downcast_ref::<ZoneChangeTrigger>(),
        ) {
            (zone_change, true, Some(attacks))
        } else {
            return None;
        };

        if !is_this_enters_battlefield_trigger(zone_change) {
            return None;
        }
        if let Some(attacks) = named_attacks {
            if attacks.one_or_more
                || attacks.min_total_attackers != 1
                || attacks.max_total_attackers.is_some()
            {
                return None;
            }
            let mut attack_filter = attacks.filter.clone();
            let attack_surface = attack_filter.source_surface.take();
            attack_filter.source = false;
            if attack_filter != ObjectFilter::default()
                || attack_surface != zone_change.this_object_surface
            {
                return None;
            }
        }

        let subject = zone_change.this_subject_text("creature");
        let action = if attacks_first {
            "attacks or enters"
        } else {
            "enters or attacks"
        };
        Some(format!("Whenever {subject} {action}"))
    }

    fn self_enters_or_dies_display(&self) -> Option<String> {
        let [first, second] = self.triggers.as_slice() else {
            return None;
        };
        let (enters, dies) = if let (Some(enters), Some(dies)) = (
            first.downcast_ref::<ZoneChangeTrigger>(),
            second.downcast_ref::<ZoneChangeTrigger>(),
        ) {
            if is_this_enters_battlefield_trigger(enters) && is_this_dies_trigger(dies) {
                (enters, dies)
            } else if is_this_enters_battlefield_trigger(dies) && is_this_dies_trigger(enters) {
                (dies, enters)
            } else {
                return None;
            }
        } else {
            return None;
        };

        let subject = enters.this_subject_text("creature");
        if subject != dies.this_subject_text("creature") {
            return None;
        }
        Some(format!("When {subject} enters or dies"))
    }

    fn your_commander_enters_or_attacks_display(&self) -> Option<String> {
        let [first, second] = self.triggers.as_slice() else {
            return None;
        };
        let (zone_change, attacks, attacks_first) = if let (Some(zone_change), Some(attacks)) = (
            first.downcast_ref::<ZoneChangeTrigger>(),
            second.downcast_ref::<AttacksTrigger>(),
        ) {
            (zone_change, attacks, false)
        } else if let (Some(attacks), Some(zone_change)) = (
            first.downcast_ref::<AttacksTrigger>(),
            second.downcast_ref::<ZoneChangeTrigger>(),
        ) {
            (zone_change, attacks, true)
        } else {
            return None;
        };

        if zone_change.this_object
            || zone_change.from != ZonePattern::Any
            || zone_change.to != ZonePattern::Specific(Zone::Battlefield)
            || zone_change.player != PlayerRelation::Any
            || zone_change.cause_filter.is_some()
            || zone_change.origin_condition.is_some()
            || zone_change.during_turn.is_some()
            || zone_change.timing.is_some()
            || zone_change.count_mode != CountMode::Each
            || zone_change.this_object_surface.is_some()
            || !object_filter_is_your_commander(&zone_change.object_filter, &[])
            || attacks.one_or_more
            || attacks.min_total_attackers != 1
            || attacks.max_total_attackers.is_some()
            || !object_filter_is_your_commander(&attacks.filter, &[CardType::Creature])
        {
            return None;
        }

        let action = if attacks_first {
            "attacks or enters"
        } else {
            "enters or attacks"
        };
        Some(format!("Whenever your commander {action}"))
    }

    fn self_enters_or_transforms_display(&self) -> Option<String> {
        let [first, second] = self.triggers.as_slice() else {
            return None;
        };
        let (zone_change, transforms) = if let (Some(zone_change), Some(transforms)) = (
            first.downcast_ref::<ZoneChangeTrigger>(),
            second.downcast_ref::<TransformsTrigger>(),
        ) {
            (zone_change, transforms)
        } else if let (Some(transforms), Some(zone_change)) = (
            first.downcast_ref::<TransformsTrigger>(),
            second.downcast_ref::<ZoneChangeTrigger>(),
        ) {
            (zone_change, transforms)
        } else {
            return None;
        };

        if !zone_change.this_object
            || zone_change.from != ZonePattern::Any
            || zone_change.to != ZonePattern::Specific(Zone::Battlefield)
            || zone_change.player != crate::triggers::PlayerRelation::Any
            || zone_change.cause_filter.is_some()
            || zone_change.origin_condition.is_some()
        {
            return None;
        }

        let subject = zone_change.this_subject_text("creature");
        let destination = transforms.destination_text();
        Some(format!(
            "Whenever {subject} enters or transforms into {destination}"
        ))
    }

    fn this_or_another_enters_display(&self) -> Option<String> {
        let [first, second] = self.triggers.as_slice() else {
            return None;
        };
        let (this_enters, another_enters) = if let (Some(first_zone), Some(second_zone)) = (
            first.downcast_ref::<ZoneChangeTrigger>(),
            second.downcast_ref::<ZoneChangeTrigger>(),
        ) {
            if first_zone.this_object && !second_zone.this_object {
                (first_zone, second_zone)
            } else if second_zone.this_object && !first_zone.this_object {
                (second_zone, first_zone)
            } else {
                return None;
            }
        } else {
            return None;
        };

        let both_enter_battlefield = |zone_change: &ZoneChangeTrigger| {
            zone_change.from == ZonePattern::Any
                && zone_change.to == ZonePattern::Specific(Zone::Battlefield)
                && zone_change.player == crate::triggers::PlayerRelation::Any
                && zone_change.cause_filter.is_none()
        };
        if !both_enter_battlefield(this_enters)
            || !both_enter_battlefield(another_enters)
            || !another_enters.object_filter.other
            || this_enters.origin_condition != another_enters.origin_condition
            || this_enters.count_mode != CountMode::Each
        {
            return None;
        }

        let this_subject = this_enters.this_subject_text("creature");
        let mut other_filter = another_enters.object_filter.clone();
        other_filter.other = false;
        if another_enters.count_mode == CountMode::OneOrMore {
            if another_enters.object_filter.union_connective()
                != crate::filter::ObjectFilterUnionConnective::AndOr
                || another_enters.origin_condition.is_some()
            {
                return None;
            }
            let mut explicit_other = another_enters.clone();
            explicit_other.object_filter = other_filter;
            let display = explicit_other.display();
            let other_subject = display
                .strip_prefix("Whenever one or more ")?
                .strip_suffix(" enter")?;
            return Some(format!(
                "Whenever {this_subject} and/or one or more other {other_subject} enter"
            ));
        }
        let other_description = other_filter.description();
        let other_subject = other_description
            .strip_prefix("a ")
            .or_else(|| other_description.strip_prefix("an "))
            .map(str::to_string)
            .unwrap_or(other_description);
        let origin_suffix = this_enters
            .origin_condition
            .as_ref()
            .map(|origin| {
                crate::triggers::zone_changes::moved_or_cast_origin_display_suffix(origin, false)
            })
            .unwrap_or_default();
        Some(format!(
            "Whenever {this_subject} or another {other_subject} enters{origin_suffix}"
        ))
    }

    /// Factor the shared enters verb when the two typed subjects cannot be
    /// the same permanent. Unlike the `another` form above, Oracle omits
    /// `another` for disjoint domains such as "this enchantment or a
    /// legendary creature you control". Requiring a single explicit card
    /// type on both sides keeps this compaction from hiding a genuinely
    /// overlapping trigger branch.
    fn this_or_disjoint_matching_enters_display(&self) -> Option<String> {
        let [first, second] = self.triggers.as_slice() else {
            return None;
        };
        let (this_enters, matching_enters) = if let (Some(first_zone), Some(second_zone)) = (
            first.downcast_ref::<ZoneChangeTrigger>(),
            second.downcast_ref::<ZoneChangeTrigger>(),
        ) {
            if first_zone.this_object && !second_zone.this_object {
                (first_zone, second_zone)
            } else if second_zone.this_object && !first_zone.this_object {
                (second_zone, first_zone)
            } else {
                return None;
            }
        } else {
            return None;
        };

        if !is_this_enters_battlefield_trigger(this_enters)
            || matching_enters.from != ZonePattern::Any
            || matching_enters.to != ZonePattern::Specific(Zone::Battlefield)
            || matching_enters.player != PlayerRelation::Any
            || matching_enters.cause_filter.is_some()
            || matching_enters.origin_condition.is_some()
            || matching_enters.during_turn.is_some()
            || matching_enters.timing.is_some()
            || matching_enters.count_mode != CountMode::Each
            || matching_enters.object_filter.other
        {
            return None;
        }

        let crate::target::SourceReferenceSurface::ThisPermanentType(this_surface) =
            this_enters.this_object_surface.as_ref()?
        else {
            return None;
        };
        let source_type = [
            CardType::Land,
            CardType::Creature,
            CardType::Artifact,
            CardType::Enchantment,
            CardType::Planeswalker,
            CardType::Battle,
        ]
        .into_iter()
        .find(|card_type| this_surface == &format!("this {}", card_type.name()))?;
        let [matching_type] = matching_enters.object_filter.card_types.as_slice() else {
            return None;
        };
        if *matching_type == source_type {
            return None;
        }

        let this_subject = this_enters.this_subject_text("permanent");
        let other_description = matching_enters.object_filter.description();
        Some(format!(
            "Whenever {this_subject} or {other_description} enters"
        ))
    }

    fn this_or_another_zone_change_display(&self) -> Option<String> {
        let [first, second] = self.triggers.as_slice() else {
            return None;
        };
        let first = first.downcast_ref::<ZoneChangeTrigger>()?;
        let second = second.downcast_ref::<ZoneChangeTrigger>()?;

        let is_source_branch =
            |trigger: &ZoneChangeTrigger| trigger.this_object || trigger.object_filter.source;
        let (source_change, another_change) = if is_source_branch(first)
            && !is_source_branch(second)
            && second.object_filter.other
        {
            (first, second)
        } else if is_source_branch(second) && !is_source_branch(first) && first.object_filter.other
        {
            (second, first)
        } else {
            return None;
        };

        if source_change.from != another_change.from
            || source_change.to != another_change.to
            || source_change.player != another_change.player
            || source_change.cause_filter != another_change.cause_filter
            || source_change.origin_condition != another_change.origin_condition
            || source_change.during_turn != another_change.during_turn
            || source_change.timing != another_change.timing
            || source_change.count_mode != CountMode::Each
            || another_change.count_mode != CountMode::Each
        {
            return None;
        }

        let source_subject = if source_change.this_object {
            source_change.this_subject_text("permanent")
        } else {
            source_change
                .object_filter
                .source_surface
                .as_ref()?
                .display_text()
        };

        let mut explicit_other = another_change.clone();
        explicit_other.object_filter.other = false;
        if source_change.this_object
            && source_change.from == ZonePattern::Specific(Zone::Battlefield)
            && source_change.to == ZonePattern::Specific(Zone::Graveyard)
        {
            if another_change.graveyard_surface
                == Some(ironsmith_core::GraveyardTriggerSurface::PutIntoGraveyard)
            {
                let explicit_display = explicit_other.display();
                let other_clause = explicit_display
                    .strip_prefix("Whenever ")
                    .or_else(|| explicit_display.strip_prefix("When "))?;
                return Some(format!(
                    "Whenever {source_subject} dies or another {}",
                    strip_leading_article(other_clause)
                ));
            }
            let other_subject = explicit_other.object_filter.description();
            return Some(format!(
                "Whenever {source_subject} or another {} dies",
                strip_leading_article(&other_subject)
            ));
        }
        let explicit_display = explicit_other.display();
        let other_clause = explicit_display
            .strip_prefix("Whenever ")
            .or_else(|| explicit_display.strip_prefix("When "))?;
        let other_clause = strip_leading_article(other_clause);

        Some(format!(
            "Whenever {source_subject} or another {other_clause}"
        ))
    }

    /// The graveyard-or-exile pair of the source, unioned with the same pair
    /// for another matching object (Psychomancer).
    fn this_or_another_graveyard_or_exile_display(&self) -> Option<String> {
        let [first, second] = self.triggers.as_slice() else {
            return None;
        };
        let pair_filter = |trigger: &Trigger| -> Option<ObjectFilter> {
            let pair = trigger.downcast_ref::<OrTrigger>()?;
            pair.battlefield_graveyard_or_exile_display()?;
            let [inner, _] = pair.triggers.as_slice() else {
                return None;
            };
            let inner = inner.downcast_ref::<ZoneChangeTrigger>()?;
            (!inner.this_object).then(|| inner.object_filter.clone())
        };
        let source = pair_filter(first)?;
        let mut other = pair_filter(second)?;
        if !source.source || !other.other || other.source {
            return None;
        }
        let source_text = source.source_surface.as_ref()?.display_text();
        other.other = false;
        let other_subject = strip_leading_article(&other.description()).to_string();
        Some(format!(
            "Whenever {source_text} or another {other_subject} is put into a graveyard from the battlefield or is put into exile from the battlefield"
        ))
    }

    fn battlefield_graveyard_or_exile_display(&self) -> Option<String> {
        let [first, second] = self.triggers.as_slice() else {
            return None;
        };
        let first = first.downcast_ref::<ZoneChangeTrigger>()?;
        let second = second.downcast_ref::<ZoneChangeTrigger>()?;

        let (graveyard, exile) = if first.from == ZonePattern::Specific(Zone::Battlefield)
            && first.to == ZonePattern::Specific(Zone::Graveyard)
            && second.from == ZonePattern::Specific(Zone::Battlefield)
            && second.to == ZonePattern::Specific(Zone::Exile)
        {
            (first, second)
        } else if second.from == ZonePattern::Specific(Zone::Battlefield)
            && second.to == ZonePattern::Specific(Zone::Graveyard)
            && first.from == ZonePattern::Specific(Zone::Battlefield)
            && first.to == ZonePattern::Specific(Zone::Exile)
        {
            (second, first)
        } else {
            return None;
        };

        if graveyard.this_object
            && exile.this_object
            && (graveyard.object_filter == ObjectFilter::creature()
                || (graveyard.object_filter == ObjectFilter::default()
                    && graveyard.graveyard_surface == Some(ironsmith_core::GraveyardTriggerSurface::Dies)))
            && exile.object_filter == ObjectFilter::default()
            && graveyard.player == exile.player
            && graveyard.cause_filter == exile.cause_filter
            && graveyard.during_turn == exile.during_turn
            && graveyard.timing == exile.timing
            && graveyard.origin_condition == exile.origin_condition
            && graveyard.count_mode == CountMode::Each
            && exile.count_mode == CountMode::Each
            && graveyard.this_object_surface == exile.this_object_surface
            && matches!(graveyard.graveyard_surface, None | Some(ironsmith_core::GraveyardTriggerSurface::Dies))
            && exile.graveyard_surface.is_none()
        {
            return Some(format!(
                "Whenever {} dies or is put into exile from the battlefield",
                graveyard.this_subject_text("creature")
            ));
        }

        if graveyard.object_filter != exile.object_filter
            || graveyard.player != exile.player
            || graveyard.cause_filter != exile.cause_filter
            || graveyard.during_turn != exile.during_turn
            || graveyard.timing != exile.timing
            || graveyard.count_mode != CountMode::Each
            || exile.count_mode != CountMode::Each
            || graveyard.this_object != exile.this_object
            || graveyard.this_object_surface != exile.this_object_surface
        {
            return None;
        }

        let subject = if graveyard.this_object {
            graveyard.this_subject_text("permanent")
        } else {
            source_or_matching_subject(&graveyard.object_filter)?
        };
        Some(format!(
            "Whenever {subject} is put into a graveyard from the battlefield or is put into exile from the battlefield"
        ))
    }

    fn collect_you_cast_or_activate_components(
        trigger: &Trigger,
        components: &mut Vec<CastOrActivateComponent>,
    ) -> bool {
        if let Some(or_trigger) = trigger.downcast_ref::<OrTrigger>() {
            return or_trigger
                .triggers
                .iter()
                .all(|inner| Self::collect_you_cast_or_activate_components(inner, components));
        }
        if let Some(spell) = trigger.downcast_ref::<SpellCastTrigger>() {
            if spell.caster == PlayerFilter::You
                && spell.during_turn.is_none()
                && spell.min_spells_this_turn.is_none()
                && spell.exact_spells_this_turn.is_none()
                && !spell.from_not_hand
                && spell
                    .filter
                    .as_ref()
                    .is_some_and(|filter| *filter == ObjectFilter::instant_or_sorcery())
            {
                components.push(CastOrActivateComponent::InstantOrSorcery);
                return true;
            }
            return false;
        }
        if let Some(ability) = trigger.downcast_ref::<AbilityActivatedTrigger>()
            && ability.activator == PlayerFilter::You
            && ability.filter == ObjectFilter::default()
            && !ability.non_mana_only
            && ability.loyalty_only
            && ability.activation_cost_has_tap.is_none()
        {
            components.push(CastOrActivateComponent::LoyaltyAbility);
            return true;
        }
        false
    }

    /// "Whenever you cast <spell> or activate <ability>": one player's cast
    /// and activation arms share the subject written once.
    /// "Whenever you cast <spell> or activate <ability>": the two arms'
    /// readings under their one subject.
    fn shared_player_cast_or_activate_reading(&self) -> Option<crate::triggers::TriggerClauseReading> {
        let [cast, activate] = self.triggers.as_slice() else {
            return None;
        };
        cast.downcast_ref::<SpellCastTrigger>()?;
        activate.downcast_ref::<AbilityActivatedTrigger>()?;
        let cast = cast.clause_reading()?;
        let activate = activate.clause_reading()?;
        let you_whenever = |reading: &crate::triggers::TriggerClauseReading| {
            reading.lead == crate::triggers::TriggerLead::Whenever
                && reading.subject_player == Some(PlayerFilter::You)
        };
        if !you_whenever(&cast) || !you_whenever(&activate) {
            return None;
        }
        Some(
            crate::triggers::TriggerClauseReading::whenever(crate::triggers::TriggerEventKind::CastsSpell, "you", "cast")
                .with_subject_player(PlayerFilter::You)
                .with_object(format!(
                    "{} or {}",
                    cast.predicate_text_after_verb(),
                    activate.predicate_text()
                )),
        )
    }

    /// The compact cast-or-activate sentences in typed parts: one "you"
    /// subject, the verb of the first arm, and the rest of the disjunction as
    /// its object.
    fn cast_or_activate_reading(&self) -> Option<crate::triggers::TriggerClauseReading> {
        self.you_cast_or_activate_reading()
            .or_else(|| self.spell_or_activated_ability_x_cost_reading())
            .or_else(|| self.shared_player_cast_or_activate_reading())
    }

    fn you_cast_object(object: &str) -> crate::triggers::TriggerClauseReading {
        crate::triggers::TriggerClauseReading::whenever(crate::triggers::TriggerEventKind::CastsSpell, "you", "cast")
            .with_subject_player(PlayerFilter::You)
            .with_object(object)
    }

    fn you_cast_or_activate_reading(&self) -> Option<crate::triggers::TriggerClauseReading> {
        let mut components = Vec::new();
        for trigger in &self.triggers {
            if !Self::collect_you_cast_or_activate_components(trigger, &mut components) {
                return None;
            }
        }
        components.sort_by_key(|component| match component {
            CastOrActivateComponent::InstantOrSorcery => 0,
            CastOrActivateComponent::LoyaltyAbility => 1,
        });
        components.dedup();

        if components.len() < 2
            || !components.contains(&CastOrActivateComponent::InstantOrSorcery)
            || !components.contains(&CastOrActivateComponent::LoyaltyAbility)
        {
            return None;
        }

        Some(Self::you_cast_object(
            "an instant spell, cast a sorcery spell, or activate a loyalty ability",
        ))
    }

    fn spell_other_than_first_or_copy_display(&self) -> Option<String> {
        let [first, second] = self.triggers.as_slice() else {
            return None;
        };
        let (cast, copied) = if let (Some(cast), Some(copied)) = (
            first.downcast_ref::<SpellCastTrigger>(),
            second.downcast_ref::<SpellCopiedTrigger>(),
        ) {
            (cast, copied)
        } else if let (Some(copied), Some(cast)) = (
            first.downcast_ref::<SpellCopiedTrigger>(),
            second.downcast_ref::<SpellCastTrigger>(),
        ) {
            (cast, copied)
        } else {
            return None;
        };
        let has_extra_cast_filter = cast.filter.as_ref().is_some_and(|filter| {
            let mut base = filter.clone();
            // SpellCastTrigger already establishes these facts and supplies
            // IteratedPlayer from the event's caster.
            if base.zone == Some(Zone::Stack) {
                base.zone = None;
            }
            if base.stack_kind == Some(crate::filter::StackObjectKind::Spell) {
                base.stack_kind = None;
            }
            base.has_mana_cost = false;
            if base.cast_by == Some(PlayerFilter::IteratedPlayer) {
                base.cast_by = None;
            }
            base != ObjectFilter::default()
        });
        if cast.caster != copied.copier
            || has_extra_cast_filter
            || copied.filter.is_some()
            || cast.mana_source_filter.is_some()
            || cast.timing.is_some()
            || cast.during_turn.is_some()
            || cast.min_spells_this_turn != Some(2)
            || cast.exact_spells_this_turn.is_some()
            || cast.count_all_spells_this_turn
            || cast.from_not_hand
            || cast.first_spell_of_game
        {
            return None;
        }

        let enchanted_actor = ironsmith_core::filter_model::enchanted_player_name();
        let (actor, cast_verb, copy_verb, first_spell) = match &cast.caster {
            PlayerFilter::You => ("you", "cast", "copy", "your first spell"),
            PlayerFilter::Any => ("a player", "casts", "copies", "the first spell they cast"),
            PlayerFilter::Opponent => (
                "an opponent",
                "casts",
                "copies",
                "the first spell they cast",
            ),
            PlayerFilter::Active => (
                "the active player",
                "casts",
                "copies",
                "the first spell they cast",
            ),
            PlayerFilter::ChosenPlayer => (
                "the chosen player",
                "casts",
                "copies",
                "the first spell they cast",
            ),
            PlayerFilter::TaggedPlayer(tag) if tag.as_str() == "enchanted" => (
                enchanted_actor.as_str(),
                "casts",
                "copies",
                "the first spell they cast",
            ),
            PlayerFilter::TaggedPlayer(_) | PlayerFilter::Specific(_) => (
                "that player",
                "casts",
                "copies",
                "the first spell they cast",
            ),
            _ => return None,
        };
        Some(format!(
            "Whenever {actor} {cast_verb} a spell other than {first_spell} each turn or {copy_verb} a spell"
        ))
    }

    /// "Whenever you cast or copy an instant or sorcery spell": the same
    /// player casting or copying a spell of one shared filter.
    fn cast_or_copy_same_spell_display(&self) -> Option<String> {
        let [first, second] = self.triggers.as_slice() else {
            return None;
        };
        let (Some(cast), Some(copied)) = (
            first.downcast_ref::<SpellCastTrigger>(),
            second.downcast_ref::<SpellCopiedTrigger>(),
        ) else {
            return None;
        };
        fn plain_spell_filter(filter: Option<&ObjectFilter>) -> ObjectFilter {
            let mut base = filter.cloned().unwrap_or_default();
            if base.zone == Some(Zone::Stack) {
                base.zone = None;
            }
            if base.stack_kind == Some(crate::filter::StackObjectKind::Spell) {
                base.stack_kind = None;
            }
            base.has_mana_cost = false;
            if base.cast_by == Some(PlayerFilter::IteratedPlayer) {
                base.cast_by = None;
            }
            base.union_surface = Default::default();
            base
        }
        if cast.caster != copied.copier
            || cast.caster != PlayerFilter::You
            || plain_spell_filter(cast.filter.as_ref())
                != plain_spell_filter(copied.filter.as_ref())
            || cast.mana_source_filter.is_some()
            || cast.timing.is_some()
            || cast.during_turn.is_some()
            || cast.min_spells_this_turn.is_some()
            || cast.exact_spells_this_turn.is_some()
            || cast.count_all_spells_this_turn
            || cast.from_not_hand
            || cast.first_spell_of_game
        {
            return None;
        }
        let cast_display = first.display();
        let rest = cast_display.strip_prefix("Whenever you cast ")?;
        Some(format!("Whenever you cast or copy {rest}"))
    }

    fn spell_or_activated_ability_x_cost_reading(&self) -> Option<crate::triggers::TriggerClauseReading> {
        let [first, second] = self.triggers.as_slice() else {
            return None;
        };
        let (spell, ability) = if let (Some(spell), Some(ability)) = (
            first.downcast_ref::<SpellCastTrigger>(),
            second.downcast_ref::<AbilityActivatedTrigger>(),
        ) {
            (spell, ability)
        } else if let (Some(ability), Some(spell)) = (
            first.downcast_ref::<AbilityActivatedTrigger>(),
            second.downcast_ref::<SpellCastTrigger>(),
        ) {
            (spell, ability)
        } else {
            return None;
        };

        let Some(spell_filter) = spell.filter.as_ref() else {
            return None;
        };
        let mut spell_filter_without_x = spell_filter.clone();
        spell_filter_without_x.has_x_in_cost = false;
        let mut ability_filter_without_x = ability.filter.clone();
        ability_filter_without_x.has_x_in_cost = false;

        if spell.caster == PlayerFilter::You
            && spell.during_turn.is_none()
            && spell.min_spells_this_turn.is_none()
            && spell.exact_spells_this_turn.is_none()
            && !spell.from_not_hand
            && spell_filter.has_x_in_cost
            && spell_filter_without_x == ObjectFilter::instant_or_sorcery()
            && ability.activator == PlayerFilter::You
            && ability.filter.has_x_in_cost
            && ability_filter_without_x == ObjectFilter::default()
            && !ability.non_mana_only
            && !ability.loyalty_only
        {
            return Some(Self::you_cast_object(
                "an instant or sorcery spell or activate an ability, if that spell's mana cost or that ability's activation cost contains {X}",
            ));
        }
        None
    }

    fn artifact_tapped_or_artifact_ability_without_tap_cost_display(&self) -> Option<String> {
        let [first, second] = self.triggers.as_slice() else {
            return None;
        };
        let (tapped, ability, tapped_first) = if let (Some(tapped), Some(ability)) = (
            first.downcast_ref::<PermanentBecomesTappedTrigger>(),
            second.downcast_ref::<AbilityActivatedTrigger>(),
        ) {
            (tapped, ability, true)
        } else if let (Some(ability), Some(tapped)) = (
            first.downcast_ref::<AbilityActivatedTrigger>(),
            second.downcast_ref::<PermanentBecomesTappedTrigger>(),
        ) {
            (tapped, ability, false)
        } else {
            return None;
        };

        if tapped.one_or_more
            || !object_filter_is_plain_card_type(&tapped.filter, CardType::Artifact)
            || ability.activator != PlayerFilter::Any
            || !object_filter_is_plain_card_type(&ability.filter, CardType::Artifact)
            || ability.non_mana_only
            || ability.loyalty_only
            || ability.activation_cost_has_tap != Some(false)
        {
            return None;
        }

        if tapped_first {
            Some(
                "Whenever an artifact becomes tapped or a player activates an artifact's ability without {T} in its activation cost"
                    .to_string(),
            )
        } else {
            Some(
                "Whenever a player activates an artifact's ability without {T} in its activation cost or an artifact becomes tapped"
                    .to_string(),
            )
        }
    }

    fn source_saddles_mount_or_crews_vehicle_display(&self) -> Option<String> {
        let [first, second] = self.triggers.as_slice() else {
            return None;
        };
        let first = first.downcast_ref::<crate::triggers::KeywordActionTrigger>()?;
        let second = second.downcast_ref::<crate::triggers::KeywordActionTrigger>()?;
        let (saddle, crew) = match (first.action, second.action) {
            (crate::events::KeywordActionKind::Saddle, crate::events::KeywordActionKind::Crew) => {
                (first, second)
            }
            (crate::events::KeywordActionKind::Crew, crate::events::KeywordActionKind::Saddle) => {
                (second, first)
            }
            _ => return None,
        };
        if saddle.player != crew.player
            || saddle.source_filter != crew.source_filter
            || saddle.during_your_main_phase != crew.during_your_main_phase
        {
            return None;
        }
        let (_, mount_filter) = saddle.tagged_object_filter.as_ref()?;
        let (_, vehicle_filter) = crew.tagged_object_filter.as_ref()?;
        if !object_filter_is_plain_subtype(mount_filter, Subtype::Mount)
            || !object_filter_is_plain_subtype(vehicle_filter, Subtype::Vehicle)
        {
            return None;
        }
        let source = saddle.source_filter.as_ref()?.description();
        let suffix = if saddle.during_your_main_phase {
            " during your main phase"
        } else {
            ""
        };
        Some(format!(
            "Whenever {source} saddles a Mount or crews a Vehicle{suffix}"
        ))
    }

    fn damage_to_player_or_object_display(&self) -> Option<String> {
        let [first, second] = self.triggers.as_slice() else {
            return None;
        };

        if let Some((object, player, player_first)) = (|| {
            if let (Some(object), Some(player)) = (
                first.downcast_ref::<DealsDamageToTrigger>(),
                second.downcast_ref::<DealsDamageTrigger>(),
            ) {
                return Some((object, player, false));
            }
            if let (Some(player), Some(object)) = (
                first.downcast_ref::<DealsDamageTrigger>(),
                second.downcast_ref::<DealsDamageToTrigger>(),
            ) {
                return Some((object, player, true));
            }
            None
        })() {
            if object.combat_only != player.combat_only
                || player.noncombat_only
                || object.source_filter != player.filter
            {
                return None;
            }
            let recipient_connector = match object.target_filter.union_connective() {
                crate::filter::ObjectFilterUnionConnective::Or => "or",
                crate::filter::ObjectFilterUnionConnective::AndOr => "and/or",
            };
            let damaged_player = player.damaged_player.as_ref()?;
            let object_display = object.display();
            let (prefix, object_recipient) = object_display.rsplit_once(" to ")?;
            let object_recipient = object_recipient
                .strip_prefix("one or more ")
                .unwrap_or(object_recipient);
            let player_recipient = damaged_player.description();
            let one_or_more = object.target_filter.union_is_one_or_more();
            let object_recipient = if one_or_more {
                pluralize_damage_recipient(object_recipient)
            } else {
                object_recipient.to_string()
            };
            let player_recipient = if one_or_more {
                pluralize_damage_recipient(&player_recipient)
            } else {
                player_recipient
            };
            let recipients = if player_first {
                format!("{player_recipient} {recipient_connector} {object_recipient}")
            } else {
                format!("{object_recipient} {recipient_connector} {player_recipient}")
            };
            let quantifier = if one_or_more { "one or more " } else { "" };
            return Some(format!("{prefix} to {quantifier}{recipients}"));
        }

        let (object, player, player_first) = if let (Some(object), Some(player)) = (
            first.downcast_ref::<ThisDealsDamageToTrigger>(),
            second.downcast_ref::<ThisDealsDamageTrigger>(),
        ) {
            (object, player, false)
        } else if let (Some(player), Some(object)) = (
            first.downcast_ref::<ThisDealsDamageTrigger>(),
            second.downcast_ref::<ThisDealsDamageToTrigger>(),
        ) {
            (object, player, true)
        } else {
            return None;
        };
        if object.combat_only != player.combat_only || player.amount.is_some() {
            return None;
        }
        let recipient_connector = match object.target_filter.union_connective() {
            crate::filter::ObjectFilterUnionConnective::Or => "or",
            crate::filter::ObjectFilterUnionConnective::AndOr => "and/or",
        };
        let damaged_player = player.damaged_player.as_ref()?;
        let object_display = object.display();
        let (prefix, object_recipient) = object_display.rsplit_once(" to ")?;
        let object_recipient = object_recipient
            .strip_prefix("one or more ")
            .unwrap_or(object_recipient);
        let player_recipient = damaged_player.description();
        let one_or_more = object.target_filter.union_is_one_or_more();
        let object_recipient = if one_or_more {
            pluralize_damage_recipient(object_recipient)
        } else {
            object_recipient.to_string()
        };
        let player_recipient = if one_or_more {
            pluralize_damage_recipient(&player_recipient)
        } else {
            player_recipient
        };
        let recipients = if player_first {
            format!("{player_recipient} {recipient_connector} {object_recipient}")
        } else {
            format!("{object_recipient} {recipient_connector} {player_recipient}")
        };
        let quantifier = if one_or_more { "one or more " } else { "" };
        Some(format!("{prefix} to {quantifier}{recipients}"))
    }
}

impl OrTrigger {
    /// CR 702.29d: "whenever you cycle or discard a card" triggers only once
    /// when a card is cycled. Cycling always discards the card as part of its
    /// cost, so a sibling discard branch for the same player subsumes it.
    /// The same applies to "another card" when both branches carry the
    /// identical source exclusion. Other filtered/timed branches retain
    /// their own matching because their equivalence is not established here.
    fn branch_is_subsumed(&self, index: usize) -> bool {
        use crate::triggers::{KeywordActionTrigger, YouDiscardCardTrigger};
        let Some(cycle) = self.triggers[index].downcast_ref::<KeywordActionTrigger>() else {
            return false;
        };
        if cycle.action != crate::events::KeywordActionKind::Cycle
            || cycle.source_must_match
            || cycle.source_filter.as_ref().is_some_and(|filter| {
                *filter != ObjectFilter::default().other()
            })
            || cycle.tagged_object_filter.is_some()
            || cycle.during_your_turn
            || cycle.during_your_main_phase
        {
            return false;
        }
        self.triggers.iter().enumerate().any(|(other, trigger)| {
            other != index
                && trigger
                    .downcast_ref::<YouDiscardCardTrigger>()
                    .is_some_and(|discard| {
                        discard.player == cycle.player
                            && discard.filter == cycle.source_filter
                            && discard.cause_controller.is_none()
                            && !discard.effect_like_only
                    })
        })
    }

    fn active_branches(&self) -> impl Iterator<Item = &Trigger> {
        self.triggers
            .iter()
            .enumerate()
            .filter(|(index, _)| !self.branch_is_subsumed(*index))
            .map(|(_, trigger)| trigger)
    }
}

impl OrTrigger {
    fn shared_life_change_display(&self) -> Option<String> {
        let [gain, loss] = self.triggers.as_slice() else { return None; };
        let loss = loss.downcast_ref::<crate::triggers::PlayerLosesLifeTrigger>()?;
        if loss.one_or_more || loss.exact_amount.is_some() { return None; }
        let (player, turn) = if let Some(gain) = gain.downcast_ref::<crate::triggers::YouGainLifeTrigger>() {
            if gain.cause_filter.is_some() { return None; }
            (crate::target::PlayerFilter::You, gain.during_turn.clone())
        } else {
            let gain = gain.downcast_ref::<crate::triggers::PlayerGainsLifeTrigger>()?;
            (gain.player.clone(), gain.during_turn.clone())
        };
        if player != loss.player || turn != loss.during_turn { return None; }
        Some(if player == crate::target::PlayerFilter::You {
            gain.display().replacen("gain life", "gain or lose life", 1)
        } else {
            gain.display().replacen("gains life", "gains or loses life", 1)
        })
    }
}

impl TriggerMatcher for OrTrigger {
    fn matches(&self, event: &TriggerEvent, ctx: &TriggerContext) -> bool {
        self.active_branches().any(|t| t.matches(event, ctx))
    }

    fn trigger_count(&self, event: &TriggerEvent) -> u32 {
        self.active_branches()
            .map(|trigger| trigger.trigger_count(event))
            .max()
            .unwrap_or(0)
    }

    fn trigger_count_with_context(&self, event: &TriggerEvent, ctx: &TriggerContext) -> u32 {
        self.active_branches()
            .filter(|trigger| trigger.matches(event, ctx))
            .map(|trigger| trigger.trigger_count_with_context(event, ctx))
            .max()
            .unwrap_or(0)
    }

    fn simultaneous_trigger_key(&self, event: &TriggerEvent) -> Option<crate::triggers::matcher_trait::SimultaneousTriggerKey> {
        crate::triggers::matcher_trait::alternative_grouping_key(self.active_branches(), event)
    }

    fn mana_trigger_player(&self, event: &TriggerEvent, ctx: &TriggerContext) -> Option<crate::ids::PlayerId> {
        self.active_branches()
            .filter(|branch| branch.matches(event, ctx))
            .find_map(|branch| branch.mana_trigger_player(event, ctx))
    }

    fn event_value_amount(&self, event: &TriggerEvent, ctx: &TriggerContext) -> Option<i32> {
        self.active_branches().filter(|branch| branch.matches(event, ctx))
            .find_map(|branch| branch.event_value_amount(event, ctx))
    }

    fn subscribed_kinds(&self) -> Option<Vec<crate::events::EventKind>> {
        let mut kinds = Vec::new();
        for trigger in &self.triggers {
            for kind in trigger.subscribed_kinds()? {
                if !kinds.contains(&kind) {
                    kinds.push(kind);
                }
            }
        }
        Some(kinds)
    }

    fn source_must_match_event_object(&self, event_kind: crate::events::EventKind) -> bool {
        let mut has_relevant_trigger = false;
        for trigger in &self.triggers {
            let Some(kinds) = trigger.subscribed_kinds() else {
                return false;
            };
            if !kinds.contains(&event_kind) {
                continue;
            }
            has_relevant_trigger = true;
            if !trigger.source_must_match_event_object(event_kind) {
                return false;
            }
        }
        has_relevant_trigger
    }

    fn display_names_this_turn(&self) -> bool {
        self.triggers.iter().any(Trigger::display_names_this_turn)
    }

    fn display_lead(&self) -> Option<crate::triggers::TriggerLead> {
        let first_arm = || self.triggers.first().and_then(Trigger::display_lead);
        match self.triggers.as_slice() {
            [] => None,
            [only] => only.display_lead(),
            _ => {
                // A compact sentence states its own lead word ("Whenever
                // this creature enters or attacks" over a "When ... enters"
                // arm); the others open with their first arm's.
                let lead = match self.display_before_cast_or_activate() {
                    Some((lead, _)) => lead,
                    None => match self.cast_or_activate_reading() {
                        Some(reading) => CompactLead::Stated(reading.lead),
                        None => self.display_after_cast_or_activate().0,
                    },
                };
                match lead {
                    CompactLead::Stated(lead) => Some(lead),
                    CompactLead::FirstArm => first_arm(),
                }
            }
        }
    }

    fn display(&self) -> String {
        if self.triggers.is_empty() {
            return "never".to_string();
        }
        if self.triggers.len() == 1 {
            return self.triggers[0].display();
        }
        if let Some((_, display)) = self.display_before_cast_or_activate() {
            return display;
        }
        if let Some(reading) = self.cast_or_activate_reading() {
            return reading.text();
        }
        self.display_after_cast_or_activate().1
    }

    fn clause_reading(&self) -> Option<crate::triggers::TriggerClauseReading> {
        match self.triggers.as_slice() {
            [] => None,
            [only] => only.clause_reading(),
            _ if self.display_before_cast_or_activate().is_some() => None,
            _ => self.cast_or_activate_reading(),
        }
    }

    fn uses_snapshot(&self) -> bool {
        // Use snapshot if any inner trigger uses snapshot
        self.triggers.iter().any(|t| t.uses_snapshot())
    }

    fn looks_back_for_source(&self, event: &TriggerEvent) -> bool {
        self.triggers
            .iter()
            .any(|trigger| trigger.looks_back_for_source(event))
    }
}

/// Where a union's display sentence takes its lead word from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CompactLead {
    /// The compact sentence words its own.
    Stated(crate::triggers::TriggerLead),
    /// The sentence opens with the first arm's display.
    FirstArm,
}

impl OrTrigger {
    /// One reading for arms that watch the same subject doing the same
    /// thing to different objects ("that creature deals combat damage to a
    /// player or planeswalker"). [`TriggerMatcher::display`] keeps each
    /// arm's own sentence; a renderer that restates the subject asks for
    /// this instead.
    pub fn shared_subject_reading(&self) -> Option<crate::triggers::TriggerClauseReading> {
        let arms = self
            .triggers
            .iter()
            .map(Trigger::clause_reading)
            .collect::<Option<Vec<_>>>()?;
        crate::triggers::TriggerClauseReading::joined_over_objects(&arms)
    }

    /// The compact sentences [`TriggerMatcher::display`] tries before the
    /// cast-or-activate ones, in order.
    fn display_before_cast_or_activate(&self) -> Option<(CompactLead, String)> {
        use crate::triggers::TriggerLead;
        if let Some(display) = self.shared_life_change_display() {
            return Some((CompactLead::FirstArm, display));
        }
        if let Some(display) = self.land_or_spell_not_from_hand_display() {
            return Some((CompactLead::Stated(TriggerLead::Whenever), display));
        }
        if let Some(display) = self.you_keyword_actions_display() {
            return Some((CompactLead::Stated(TriggerLead::Whenever), display));
        }
        if let Some(display) = self.self_attacks_or_blocks_display() {
            return Some((CompactLead::Stated(TriggerLead::Whenever), display));
        }
        if let Some(display) = self.self_enters_or_attacks_display() {
            return Some((CompactLead::Stated(TriggerLead::Whenever), display));
        }
        if let Some(display) = self.self_enters_or_dies_display() {
            return Some((CompactLead::Stated(TriggerLead::When), display));
        }
        if let Some(display) = self.your_commander_enters_or_attacks_display() {
            return Some((CompactLead::Stated(TriggerLead::Whenever), display));
        }
        if let Some(display) = self.self_enters_or_transforms_display() {
            return Some((CompactLead::Stated(TriggerLead::Whenever), display));
        }
        if let Some(display) = self.this_or_another_enters_display() {
            return Some((CompactLead::Stated(TriggerLead::Whenever), display));
        }
        if let Some(display) = self.this_or_disjoint_matching_enters_display() {
            return Some((CompactLead::Stated(TriggerLead::Whenever), display));
        }
        if let Some(display) = self.this_or_another_zone_change_display() {
            return Some((CompactLead::Stated(TriggerLead::Whenever), display));
        }
        if let Some(display) = self.battlefield_graveyard_or_exile_display() {
            return Some((CompactLead::Stated(TriggerLead::Whenever), display));
        }
        if let Some(display) = self.this_or_another_graveyard_or_exile_display() {
            return Some((CompactLead::Stated(TriggerLead::Whenever), display));
        }
        if let Some(display) = self.spell_other_than_first_or_copy_display() {
            return Some((CompactLead::Stated(TriggerLead::Whenever), display));
        }
        if let Some(display) = self.cast_or_copy_same_spell_display() {
            return Some((CompactLead::Stated(TriggerLead::Whenever), display));
        }
        None
    }

    /// The sentences [`TriggerMatcher::display`] falls back to after the
    /// cast-or-activate ones.
    fn display_after_cast_or_activate(&self) -> (CompactLead, String) {
        use crate::triggers::TriggerLead;
        if let Some(display) = self.artifact_tapped_or_artifact_ability_without_tap_cost_display() {
            return (CompactLead::Stated(TriggerLead::Whenever), display);
        }
        if let Some(display) = self.source_saddles_mount_or_crews_vehicle_display() {
            return (CompactLead::Stated(TriggerLead::Whenever), display);
        }
        if let Some(display) = self.damage_to_player_or_object_display() {
            // Both arms are damage watchers and open alike.
            return (CompactLead::FirstArm, display);
        }
        if let Some(display) = self.reciprocal_enchanted_opponent_attacks_display() {
            return (CompactLead::Stated(TriggerLead::Whenever), display);
        }
        if let Some(display) = self.serial_zone_change_disjunction_display() {
            return (CompactLead::FirstArm, display);
        }
        (CompactLead::FirstArm, self.joined_arm_displays())
    }

    /// The arms' own sentences joined in order: the first whole, the rest
    /// without their lead word.
    fn joined_arm_displays(&self) -> String {
        let displays: Vec<String> = self.triggers.iter().map(|t| t.display()).collect();
        let mut parts = vec![displays[0].clone()];
        for (idx, d) in displays[1..].iter().enumerate() {
            let first_intro = displays[0]
                .strip_prefix("When ")
                .map(|_| "When")
                .or_else(|| displays[0].strip_prefix("Whenever ").map(|_| "Whenever"));
            let next_intro = d
                .strip_prefix("When ")
                .map(|_| "When")
                .or_else(|| d.strip_prefix("Whenever ").map(|_| "Whenever"));
            if self.triggers[idx + 1].intro_surface().is_some()
                && first_intro.is_some()
                && next_intro.is_some()
            {
                let mut chars = d.chars();
                let lowered = chars
                    .next()
                    .map(|first| first.to_lowercase().collect::<String>() + chars.as_str())
                    .unwrap_or_default();
                parts.push(lowered);
            } else {
                let stripped = d
                    .strip_prefix("When ")
                    .or_else(|| d.strip_prefix("Whenever "))
                    .unwrap_or(d);
                parts.push(stripped.to_string());
            }
        }
        let joiner = if parts
            .iter()
            .skip(1)
            .any(|part| part.starts_with("when ") || part.starts_with("whenever "))
        {
            " and "
        } else {
            " or "
        };
        // "Whenever one or more creatures you control fight or become
        // blocked" (Neyith of the Dire Hunt): two batch arms over the same
        // subject print it once.
        if joiner == " or "
            && let [first, second] = parts.as_slice()
            && let Some((intro, first_body)) = first.split_once(' ')
            && first_body.starts_with("one or more ")
        {
            let shared_words = first_body
                .split(' ')
                .zip(second.split(' '))
                .take_while(|(left, right)| left == right)
                .count();
            let first_words = first_body.split(' ').collect::<Vec<_>>();
            let second_words = second.split(' ').collect::<Vec<_>>();
            let starts_with_verb = |words: &[&str]| {
                words.first().is_some_and(|word| {
                    matches!(
                        *word,
                        "fight"
                            | "become"
                            | "attack"
                            | "block"
                            | "die"
                            | "deal"
                            | "leave"
                            | "enter"
                            | "are"
                    )
                })
            };
            if shared_words > 3
                && shared_words < first_words.len()
                && shared_words < second_words.len()
                && starts_with_verb(&first_words[shared_words..])
                && starts_with_verb(&second_words[shared_words..])
            {
                return format!(
                    "{intro} {} {} or {}",
                    first_words[..shared_words].join(" "),
                    first_words[shared_words..].join(" "),
                    second_words[shared_words..].join(" ")
                );
            }
        }
        // "Whenever a player plays a land from exile or casts a spell from
        // exile" (Rocco, Street Chef): a repeated player subject prints once.
        if joiner == " or "
            && let [first, second] = parts.as_slice()
            && let Some(subject) = ["a player ", "an opponent "].into_iter().find(|subject| {
                second.starts_with(subject)
                    && first
                        .split_once(' ')
                        .is_some_and(|(_, body)| body.starts_with(subject))
            })
        {
            return format!("{first} or {}", &second[subject.len()..]);
        }
        if joiner == " or " && parts.len() >= 3 {
            parts.join(", or ")
        } else {
            parts.join(joiner)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::DamageEvent;
    use crate::events::DamageTarget;
    use crate::events::zones::ZoneChangeEvent;
    use crate::game_state::GameState;
    use crate::ids::{ObjectId, PlayerId};
    use crate::triggers::ThisDealsCombatDamageToPlayerTrigger;
    use crate::zone::Zone;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    #[test]
    fn identical_explicit_intros_preserve_repeated_and_surface() {
        let mut gods = ObjectFilter::default()
            .with_subtype(crate::types::Subtype::God)
            .controlled_by(PlayerFilter::You);
        gods.set_union_one_or_more(true);
        let trigger = OrTrigger::two(
            Trigger::attacks_one_or_more(gods)
                .with_intro_surface(crate::triggers::TriggerIntroSurface::Whenever),
            Trigger::dies(ObjectFilter::default().with_subtype(crate::types::Subtype::God))
                .with_intro_surface(crate::triggers::TriggerIntroSurface::Whenever),
        );

        assert_eq!(
            trigger.display(),
            "Whenever you attack with one or more Gods and whenever a God dies"
        );
    }

    fn etb_event(source_id: ObjectId) -> ZoneChangeEvent {
        ZoneChangeEvent::with_cause(
            source_id,
            Zone::Hand,
            Zone::Battlefield,
            crate::events::cause::EventCause::effect(),
            None,
        )
    }

    #[test]
    fn display_compacts_your_commander_enters_or_attacks() {
        let enters = Trigger::enters_battlefield(
            ObjectFilter::default()
                .commander()
                .owned_by(PlayerFilter::You),
            None,
        );
        let attacks = Trigger::attacks(
            ObjectFilter::creature()
                .commander()
                .owned_by(PlayerFilter::You),
        );

        let trigger = Trigger::or(vec![enters, attacks])
            .with_intro_surface(crate::triggers::TriggerIntroSurface::Whenever);

        assert_eq!(
            trigger.display(),
            "Whenever your commander enters or attacks"
        );
    }

    #[test]
    fn matching_and_changed_named_source_arms_stay_structurally_distinct() {
        let surface = crate::target::SourceReferenceSurface::FullName("Kang Prime".to_string());
        let enters = Trigger::new(
            ZoneChangeTrigger::this_enters_battlefield().this_surface(surface.clone()),
        );
        let attacks = Trigger::attacks(ObjectFilter::source_with_surface(surface.clone()));
        let trigger = Trigger::or(vec![enters, attacks])
            .with_intro_surface(crate::triggers::TriggerIntroSurface::Whenever);

        let union = trigger
            .downcast_ref::<OrTrigger>()
            .expect("expected an or trigger");
        assert_eq!(union.triggers.len(), 2);
        let enters = union.triggers[0]
            .downcast_ref::<ZoneChangeTrigger>()
            .expect("first arm should be a zone-change trigger");
        let attacks = union.triggers[1]
            .downcast_ref::<AttacksTrigger>()
            .expect("second arm should be an attacks trigger");
        assert_eq!(enters.this_object_surface, Some(surface.clone()));
        assert_eq!(attacks.filter.source_surface, Some(surface.clone()));

        let changed = Trigger::or(vec![
            Trigger::new(ZoneChangeTrigger::this_enters_battlefield().this_surface(surface)),
            Trigger::attacks(ObjectFilter::source_with_surface(
                crate::target::SourceReferenceSurface::FullName("Other Name".to_string()),
            )),
        ])
        .with_intro_surface(crate::triggers::TriggerIntroSurface::Whenever);
        let changed = changed
            .downcast_ref::<OrTrigger>()
            .expect("expected an or trigger");
        let changed_attacks = changed.triggers[1]
            .downcast_ref::<AttacksTrigger>()
            .expect("second arm should be an attacks trigger");
        assert_eq!(
            changed_attacks.filter.source_surface,
            Some(crate::target::SourceReferenceSurface::FullName(
                "Other Name".to_string()
            ))
        );
    }

    #[test]
    fn display_compacts_this_creature_attacks_or_blocks_with_outer_intro() {
        let trigger = Trigger::or(vec![Trigger::this_attacks(), Trigger::this_blocks()])
            .with_intro_surface(crate::triggers::TriggerIntroSurface::When);
        assert_eq!(trigger.display(), "When this creature attacks or blocks");

        let reversed = OrTrigger::two(Trigger::this_blocks(), Trigger::this_attacks());
        assert_eq!(
            reversed.display(),
            "Whenever this creature blocks or attacks"
        );
    }

    #[test]
    fn display_compacts_matching_filtered_attacks_or_blocks_arms() {
        let mut enchanted = ObjectFilter::creature().in_zone(Zone::Battlefield);
        enchanted
            .tagged_constraints
            .push(crate::filter::TaggedObjectConstraint {
                tag: crate::tag::TagKey::from("enchanted"),
                relation: crate::filter::TaggedOpbjectRelation::IsTaggedObject,
            });
        let trigger = Trigger::or(vec![
            Trigger::attacks(enchanted.clone()),
            Trigger::blocks(enchanted),
        ])
        .with_intro_surface(crate::triggers::TriggerIntroSurface::When);

        assert_eq!(
            trigger.display(),
            "When enchanted creature attacks or blocks"
        );
    }

    #[test]
    fn display_compacts_reciprocal_enchanted_opponent_attack_branches() {
        let enchanted = PlayerFilter::TaggedPlayer(crate::tag::TagKey::from("enchanted"));
        let mut your_attack = ObjectFilter::creature().you_control();
        your_attack.attacking_player_or_planeswalker_controlled_by = Some(enchanted.clone());
        let their_attack = ObjectFilter::creature().controlled_by(enchanted);
        let trigger = Trigger::either(
            Trigger::attacks_one_or_more(your_attack),
            Trigger::attacks_you_one_or_more(their_attack)
                .with_intro_surface(crate::triggers::TriggerIntroSurface::When),
        )
        .with_intro_surface(crate::triggers::TriggerIntroSurface::When);

        assert_eq!(
            trigger.display(),
            "When you attack enchanted opponent or a planeswalker they control or when they attack you or a planeswalker you control"
        );
    }

    #[test]
    fn display_compacts_shared_enchanted_player_cast_or_copy_branches() {
        let enchanted = PlayerFilter::TaggedPlayer(crate::tag::TagKey::from("enchanted"));
        let mut event_spell = ObjectFilter::spell();
        event_spell.cast_by = Some(PlayerFilter::IteratedPlayer);
        for filter in [None, Some(event_spell.clone())] {
            let trigger = Trigger::either(
                Trigger::spell_cast_qualified(
                    filter,
                    enchanted.clone(),
                    None,
                    None,
                    Some(2),
                    None,
                    false,
                ),
                Trigger::spell_copied(None, enchanted.clone()),
            );
            assert_eq!(
                trigger.display(),
                "Whenever enchanted player casts a spell other than the first spell they cast each turn or copies a spell"
            );
        }
        event_spell.card_types = vec![CardType::Creature];
        let restricted = Trigger::either(
            Trigger::spell_cast_qualified(
                Some(event_spell),
                enchanted.clone(),
                None,
                None,
                Some(2),
                None,
                false,
            ),
            Trigger::spell_copied(None, enchanted),
        );
        assert!(
            restricted.display().contains("creature"),
            "{}",
            restricted.display()
        );
    }

    #[test]
    fn display_does_not_compact_mixed_inner_introductions() {
        let trigger = OrTrigger::two(
            Trigger::this_attacks().with_intro_surface(crate::triggers::TriggerIntroSurface::When),
            Trigger::this_blocks()
                .with_intro_surface(crate::triggers::TriggerIntroSurface::Whenever),
        );
        let display = trigger.display();
        assert_ne!(display, "Whenever this creature attacks or blocks");
        assert!(display.contains("this creature attacks"), "{display}");
        assert!(display.contains("this creature blocks"), "{display}");
    }

    #[test]
    fn display_compacts_this_creature_enters_or_dies() {
        let enters =
            Trigger::new(ZoneChangeTrigger::enters_battlefield(ObjectFilter::creature()).this());
        let trigger = OrTrigger::two(enters, Trigger::this_dies());

        assert_eq!(trigger.display(), "When this creature enters or dies");
    }

    #[test]
    fn display_compacts_this_or_another_creature_dies() {
        let trigger = OrTrigger::two(
            Trigger::this_dies(),
            Trigger::new(ZoneChangeTrigger::dies(ObjectFilter::creature().other())),
        );

        assert_eq!(
            trigger.display(),
            "Whenever this creature or another creature dies"
        );
    }

    #[test]
    fn display_preserves_authored_put_into_graveyard_surface_on_another_branch() {
        let trigger = OrTrigger::two(
            Trigger::this_dies(),
            Trigger::new(
                ZoneChangeTrigger::dies(
                    ObjectFilter::artifact()
                        .controlled_by(PlayerFilter::You)
                        .other(),
                )
                .graveyard_surface(ironsmith_core::GraveyardTriggerSurface::PutIntoGraveyard),
            ),
        );

        assert_eq!(
            trigger.display(),
            "Whenever this creature dies or another artifact you control is put into a graveyard from the battlefield"
        );
    }

    #[test]
    fn display_compacts_and_or_damage_recipients_without_losing_players() {
        let source = ObjectFilter::default()
            .with_colors(crate::color::ColorSet::RED)
            .controlled_by(PlayerFilter::You);
        let mut target = ObjectFilter::default().in_zone(Zone::Battlefield);
        target.set_union_connective(crate::filter::ObjectFilterUnionConnective::AndOr);
        target.set_union_one_or_more(true);

        let object_branch = Trigger::deals_damage_to_with_source_surface(
            source.clone(),
            target,
            ironsmith_core::trigger_model::DamageSourceSurface::Source,
        );
        let mut player_matcher = DealsDamageTrigger::new(source);
        player_matcher.damaged_player = Some(PlayerFilter::Any);
        let trigger = OrTrigger::two(object_branch, Trigger::new(player_matcher));

        assert_eq!(
            trigger.display(),
            "Whenever a red source you control deals damage to one or more permanents and/or players"
        );
    }

    #[test]
    fn display_compacts_or_damage_recipients_with_one_controlled_spell_subject() {
        let mut source = ObjectFilter::spell()
            .with_type(CardType::Instant)
            .with_type(CardType::Sorcery)
            .controlled_by(PlayerFilter::You);
        source.has_mana_cost = true;
        let target = ObjectFilter::default()
            .with_type(CardType::Battle)
            .in_zone(Zone::Battlefield);
        let trigger = OrTrigger::two(
            Trigger::deals_damage_to_player_with_source_surface(
                source.clone(),
                PlayerFilter::Opponent,
                ironsmith_core::trigger_model::DamageSourceSurface::Filter,
            ),
            Trigger::deals_damage_to_with_source_surface(
                source,
                target,
                ironsmith_core::trigger_model::DamageSourceSurface::Filter,
            ),
        );

        assert_eq!(
            trigger.display(),
            "Whenever an instant or sorcery spell you control deals damage to an opponent or a battle"
        );
    }

    #[test]
    fn and_or_damage_recipient_union_matches_the_player_branch() {
        let game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source_id = ObjectId::from_raw(1);
        let mut object_filter = ObjectFilter::default().in_zone(Zone::Battlefield);
        object_filter.set_union_connective(crate::filter::ObjectFilterUnionConnective::AndOr);
        let trigger = OrTrigger::two(
            Trigger::this_deals_damage_to(object_filter),
            Trigger::this_deals_damage_to_player(PlayerFilter::Any, None),
        );
        let ctx = TriggerContext::for_source(source_id, alice, &game);
        let event = TriggerEvent::new_with_provenance(
            DamageEvent::with_cause(
                source_id,
                DamageTarget::Player(bob),
                1,
                false,
                crate::events::cause::EventCause::effect(),
            ),
            crate::provenance::ProvNodeId::default(),
        );

        assert!(trigger.matches(&event, &ctx));
    }

    #[test]
    fn display_compacts_this_or_another_graveyard_from_battlefield() {
        let source = ObjectFilter::source_with_surface(
            crate::target::SourceReferenceSurface::ThisPermanentType(
                "this enchantment".to_string(),
            ),
        );
        let trigger = OrTrigger::two(
            Trigger::new(
                ZoneChangeTrigger::new()
                    .from(Zone::Battlefield)
                    .to(Zone::Graveyard)
                    .filter(source),
            ),
            Trigger::new(
                ZoneChangeTrigger::new()
                    .from(Zone::Battlefield)
                    .to(Zone::Graveyard)
                    .filter(ObjectFilter::nonland_permanent().you_control().other()),
            ),
        );

        assert_eq!(
            trigger.display(),
            "Whenever this enchantment or another nonland permanent you control is put into a graveyard from the battlefield"
        );
    }

    #[test]
    fn display_compacts_source_or_another_artifact_graveyard_or_exile_from_battlefield() {
        let mut filter = ObjectFilter::source_with_surface(
            crate::target::SourceReferenceSurface::ThisPermanentType("this artifact".to_string()),
        )
        .nontoken()
        .controlled_by(PlayerFilter::You);
        filter.card_types = vec![CardType::Artifact];

        let graveyard = Trigger::new(
            ZoneChangeTrigger::new()
                .from(Zone::Battlefield)
                .to(Zone::Graveyard)
                .filter(filter.clone()),
        );
        let exile = Trigger::new(
            ZoneChangeTrigger::new()
                .from(Zone::Battlefield)
                .to(Zone::Exile)
                .filter(filter),
        );
        let trigger = OrTrigger::two(graveyard, exile);

        assert_eq!(
            trigger.display(),
            "Whenever this artifact or another nontoken artifact you control is put into a graveyard from the battlefield or is put into exile from the battlefield"
        );
    }

    #[test]
    fn display_factors_enters_for_disjoint_source_and_matching_types_without_another() {
        let source = Trigger::new(
            ZoneChangeTrigger::new()
                .from(ZonePattern::Any)
                .to(Zone::Battlefield)
                .this()
                .this_surface(crate::target::SourceReferenceSurface::ThisPermanentType(
                    "this enchantment".to_string(),
                )),
        );
        let legendary_creature = Trigger::new(
            ZoneChangeTrigger::new()
                .from(ZonePattern::Any)
                .to(Zone::Battlefield)
                .filter(
                    ObjectFilter::creature()
                        .with_supertype(crate::types::Supertype::Legendary)
                        .controlled_by(PlayerFilter::You),
                ),
        );

        assert_eq!(
            OrTrigger::two(source, legendary_creature).display(),
            "Whenever this enchantment or a legendary creature you control enters"
        );
    }

    #[test]
    fn display_compacts_named_source_and_or_batched_other_entries() {
        let source = Trigger::new(
            ZoneChangeTrigger::new()
                .from(ZonePattern::Any)
                .to(Zone::Battlefield)
                .this()
                .this_surface(crate::target::SourceReferenceSurface::ShortName(
                    "Anje".to_string(),
                )),
        );
        let mut other_filter = ObjectFilter::default()
            .with_subtype(Subtype::Vampire)
            .controlled_by(PlayerFilter::You)
            .other();
        other_filter.set_union_connective(crate::filter::ObjectFilterUnionConnective::AndOr);
        let others = Trigger::new(
            ZoneChangeTrigger::new()
                .from(ZonePattern::Any)
                .to(Zone::Battlefield)
                .filter(other_filter.clone())
                .count(CountMode::OneOrMore),
        );

        assert_eq!(
            OrTrigger::two(source.clone(), others).display(),
            "Whenever Anje and/or one or more other Vampires you control enter"
        );

        other_filter.set_union_connective(crate::filter::ObjectFilterUnionConnective::Or);
        let wrong_surface = Trigger::new(
            ZoneChangeTrigger::new()
                .from(ZonePattern::Any)
                .to(Zone::Battlefield)
                .filter(other_filter)
                .count(CountMode::OneOrMore),
        );
        assert_ne!(
            OrTrigger::two(source, wrong_surface).display(),
            "Whenever Anje and/or one or more other Vampires you control enter"
        );
    }

    #[test]
    fn display_does_not_factor_overlapping_source_and_matching_types_without_another() {
        let source = Trigger::new(
            ZoneChangeTrigger::new()
                .from(ZonePattern::Any)
                .to(Zone::Battlefield)
                .this()
                .this_surface(crate::target::SourceReferenceSurface::ThisPermanentType(
                    "this creature".to_string(),
                )),
        );
        let legendary_creature = Trigger::new(
            ZoneChangeTrigger::new()
                .from(ZonePattern::Any)
                .to(Zone::Battlefield)
                .filter(
                    ObjectFilter::creature()
                        .with_supertype(crate::types::Supertype::Legendary)
                        .controlled_by(PlayerFilter::You),
                ),
        );

        assert_ne!(
            OrTrigger::two(source, legendary_creature).display(),
            "Whenever this creature or a legendary creature you control enters"
        );
    }

    #[test]
    fn display_compacts_named_source_dies_or_exile_without_repeating_the_subject() {
        let trigger = Trigger::this_dies_or_is_exiled_with_surface(
            crate::target::SourceReferenceSurface::FullName("God-Eternal Rhonas".to_string()),
        );

        assert_eq!(
            trigger.display(),
            "Whenever God-Eternal Rhonas dies or is put into exile from the battlefield"
        );
    }

    #[test]
    fn authored_dies_surface_compacts_for_noncreature_source_in_either_order() {
        let surface = crate::target::SourceReferenceSurface::ThisPermanentType("this artifact".to_string());
        let dies = Trigger::new(ZoneChangeTrigger::this_dies().this_surface(surface.clone()));
        let exiled = Trigger::new(ZoneChangeTrigger::new().from(Zone::Battlefield)
            .to(Zone::Exile).this().this_surface(surface));
        for branches in [vec![dies.clone(), exiled.clone()], vec![exiled, dies]] {
            assert_eq!(OrTrigger::new(branches).display(),
                "Whenever this artifact dies or is put into exile from the battlefield");
        }
    }

    #[test]
    fn authored_put_into_graveyard_surface_is_not_rewritten_as_dies() {
        let surface = crate::target::SourceReferenceSurface::ThisPermanentType("this creature".to_string());
        let graveyard = Trigger::new(ZoneChangeTrigger::new().from(Zone::Battlefield)
            .to(Zone::Graveyard).filter(ObjectFilter::creature()).this()
            .this_surface(surface.clone())
            .graveyard_surface(ironsmith_core::GraveyardTriggerSurface::PutIntoGraveyard));
        let exile = Trigger::new(ZoneChangeTrigger::new().from(Zone::Battlefield)
            .to(Zone::Exile).this().this_surface(surface));
        assert!(!OrTrigger::two(graveyard, exile).display().contains(" dies "));
    }

    #[test]
    fn display_compacts_you_cast_instant_sorcery_or_activate_loyalty() {
        let trigger = OrTrigger::two(
            Trigger::new(SpellCastTrigger::new(
                Some(ObjectFilter::instant_or_sorcery()),
                PlayerFilter::You,
            )),
            Trigger::new(
                AbilityActivatedTrigger::new(PlayerFilter::You, ObjectFilter::default(), false)
                    .loyalty_only(true),
            ),
        );

        assert_eq!(
            trigger.display(),
            "Whenever you cast an instant spell, cast a sorcery spell, or activate a loyalty ability"
        );
    }

    #[test]
    fn display_compacts_source_saddles_mount_or_crews_vehicle_during_main_phase() {
        let source_filter = ObjectFilter::source_with_surface(
            crate::target::SourceReferenceSurface::ThisPermanentType("this creature".to_string()),
        );
        let saddles_mount =
            Trigger::keyword_action_matching_source_and_tagged_object_during_your_main_phase(
                crate::events::KeywordActionKind::Saddle,
                PlayerFilter::Any,
                source_filter.clone(),
                crate::tag::TagKey::from("__it__"),
                ObjectFilter::default().with_subtype(Subtype::Mount),
            );
        let crews_vehicle =
            Trigger::keyword_action_matching_source_and_tagged_object_during_your_main_phase(
                crate::events::KeywordActionKind::Crew,
                PlayerFilter::Any,
                source_filter,
                crate::tag::TagKey::from("__it__"),
                ObjectFilter::default().with_subtype(Subtype::Vehicle),
            );

        let trigger = Trigger::or(vec![saddles_mount, crews_vehicle])
            .with_intro_surface(crate::triggers::TriggerIntroSurface::Whenever);

        assert_eq!(
            trigger.display(),
            "Whenever this creature saddles a Mount or crews a Vehicle during your main phase"
        );
    }

    #[test]
    fn test_or_trigger_matches_first() {
        let game = setup_game();
        let alice = PlayerId::from_index(0);
        let source_id = ObjectId::from_raw(1);

        let trigger = OrTrigger::two(
            Trigger::this_enters_battlefield(),
            Trigger::new(ThisDealsCombatDamageToPlayerTrigger::new(
                crate::target::PlayerFilter::Any,
            )),
        );
        let ctx = TriggerContext::for_source(source_id, alice, &game);

        // ETB event should match
        let etb_event = TriggerEvent::new_with_provenance(
            etb_event(source_id),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(trigger.matches(&etb_event, &ctx));
    }

    #[test]
    fn test_or_trigger_matches_second() {
        let game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source_id = ObjectId::from_raw(1);

        let trigger = OrTrigger::two(
            Trigger::this_enters_battlefield(),
            Trigger::new(ThisDealsCombatDamageToPlayerTrigger::new(
                crate::target::PlayerFilter::Any,
            )),
        );
        let ctx = TriggerContext::for_source(source_id, alice, &game);

        // Combat damage event should match
        let damage_event = TriggerEvent::new_with_provenance(
            DamageEvent::with_cause(
                source_id,
                DamageTarget::Player(bob),
                3,
                true, // is_combat
                crate::events::cause::EventCause::combat_damage(source_id),
            ),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(trigger.matches(&damage_event, &ctx));
    }

    #[test]
    fn this_or_another_dies_other_branch_excludes_source() {
        let game = setup_game();
        let alice = PlayerId::from_index(0);
        let source_id = ObjectId::from_raw(1);
        let trigger = OrTrigger::two(
            Trigger::this_dies(),
            Trigger::new(ZoneChangeTrigger::dies(ObjectFilter::creature().other())),
        );
        let ctx = TriggerContext::for_source(source_id, alice, &game);

        let mut snapshot = crate::snapshot::ObjectSnapshot::for_testing(source_id, alice, "Source");
        snapshot.card_types = vec![CardType::Creature];
        snapshot.zone = Zone::Battlefield;
        let event = TriggerEvent::new_with_provenance(
            ZoneChangeEvent::with_cause(
                source_id,
                Zone::Battlefield,
                Zone::Graveyard,
                crate::events::cause::EventCause::from_sba(),
                Some(snapshot),
            ),
            crate::provenance::ProvNodeId::default(),
        );

        assert!(trigger.triggers[0].matches(&event, &ctx));
        assert!(
            !trigger.triggers[1].matches(&event, &ctx),
            "the another-creature branch must not also match the source death"
        );
        assert_eq!(trigger.trigger_count_with_context(&event, &ctx), 1);
    }

    #[test]
    fn test_or_trigger_no_match() {
        let game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source_id = ObjectId::from_raw(1);
        let other_id = ObjectId::from_raw(2);

        let trigger = OrTrigger::two(
            Trigger::this_enters_battlefield(),
            Trigger::new(ThisDealsCombatDamageToPlayerTrigger::new(
                crate::target::PlayerFilter::Any,
            )),
        );
        let ctx = TriggerContext::for_source(source_id, alice, &game);

        // Non-combat damage from source shouldn't match
        let damage_event = TriggerEvent::new_with_provenance(
            DamageEvent::with_cause(
                source_id,
                DamageTarget::Player(bob),
                3,
                false, // not combat
                crate::events::cause::EventCause::effect(),
            ),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(!trigger.matches(&damage_event, &ctx));

        // ETB of different object shouldn't match
        let etb_event = TriggerEvent::new_with_provenance(
            etb_event(other_id),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(!trigger.matches(&etb_event, &ctx));
    }

    #[test]
    fn test_or_trigger_display() {
        let trigger = OrTrigger::two(
            Trigger::this_enters_battlefield(),
            Trigger::new(ThisDealsCombatDamageToPlayerTrigger::new(
                crate::target::PlayerFilter::Any,
            )),
        );

        let display = trigger.display();
        assert!(display.contains("enters"));
        assert!(display.contains("or"));
        assert!(display.contains("deals combat damage"));
    }

    #[test]
    fn test_or_trigger_empty() {
        let trigger = OrTrigger::new(vec![]);
        assert_eq!(trigger.display(), "never");

        let game = setup_game();
        let alice = PlayerId::from_index(0);
        let source_id = ObjectId::from_raw(1);
        let ctx = TriggerContext::for_source(source_id, alice, &game);
        let event = TriggerEvent::new_with_provenance(
            etb_event(source_id),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(!trigger.matches(&event, &ctx));
    }

    #[test]
    fn test_or_trigger_single() {
        let trigger = OrTrigger::new(vec![Trigger::this_enters_battlefield()]);
        assert_eq!(
            trigger.display(),
            "When this permanent enters"
        );
    }
}
