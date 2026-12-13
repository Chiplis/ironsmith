//! "Whenever [filter] becomes the target of a spell or ability [player] controls" trigger.

use crate::events::EventKind;
use crate::events::spells::BecomesTargetedEvent;
use crate::filter::ObjectFilterExt as _;
use crate::filter::PlayerFilterExt;
use crate::target::{ObjectFilter, PlayerFilter};
use crate::triggers::TriggerEvent;
use crate::triggers::matcher_trait::{TriggerContext, TriggerMatcher};

#[derive(Debug, Clone, PartialEq)]
pub struct BecomesTargetedBySourceControllerTrigger {
    pub target_filter: ObjectFilter,
    pub source_controller: PlayerFilter,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlayerOrObjectBecomesTargetedBySourceControllerTrigger {
    pub player_filter: PlayerFilter,
    pub object_filter: ObjectFilter,
    pub source_controller: PlayerFilter,
    /// Spell, ability, or either ("a spell or ability").
    pub source_kind: ironsmith_core::filter_model::StackObjectKind,
    /// "You and/or at least one permanent you control": the ability triggers
    /// once per spell or ability however many matching things it targets,
    /// rather than once per matching target.
    pub once_per_stack_object: bool,
}

impl PlayerOrObjectBecomesTargetedBySourceControllerTrigger {
    pub fn new(
        player_filter: PlayerFilter,
        object_filter: ObjectFilter,
        source_controller: PlayerFilter,
    ) -> Self {
        Self {
            player_filter,
            object_filter,
            source_controller,
            source_kind: ironsmith_core::filter_model::StackObjectKind::SpellOrAbility,
            once_per_stack_object: false,
        }
    }

    pub fn with_once_per_stack_object(mut self, once_per_stack_object: bool) -> Self {
        self.once_per_stack_object = once_per_stack_object;
        self
    }

    pub fn with_source_kind(
        mut self,
        source_kind: ironsmith_core::filter_model::StackObjectKind,
    ) -> Self {
        self.source_kind = source_kind;
        self
    }

    fn source_kind_matches(&self, event: &BecomesTargetedEvent) -> bool {
        use ironsmith_core::filter_model::StackObjectKind;
        match self.source_kind {
            StackObjectKind::SpellOrAbility => true,
            StackObjectKind::Spell => !event.by_ability,
            StackObjectKind::Ability => event.by_ability,
            StackObjectKind::ActivatedAbility | StackObjectKind::TriggeredAbility =>
                event.by_ability && event.stack_kind == Some(self.source_kind),
        }
    }

    fn source_kind_text(&self) -> &'static str {
        use ironsmith_core::filter_model::StackObjectKind;
        match self.source_kind {
            StackObjectKind::SpellOrAbility => "a spell or ability",
            StackObjectKind::Spell => "a spell",
            StackObjectKind::ActivatedAbility => "an activated ability",
            StackObjectKind::TriggeredAbility => "a triggered ability",
            _ => "an ability",
        }
    }
}

impl BecomesTargetedBySourceControllerTrigger {
    pub fn new(target_filter: ObjectFilter, source_controller: PlayerFilter) -> Self {
        Self {
            target_filter,
            source_controller,
        }
    }
}

impl TriggerMatcher for BecomesTargetedBySourceControllerTrigger {
    fn matches(&self, event: &TriggerEvent, ctx: &TriggerContext) -> bool {
        if event.kind() != EventKind::BecomesTargeted {
            return false;
        }
        let Some(e) = event.downcast::<BecomesTargetedEvent>() else {
            return false;
        };
        let Some(target_id) = e.target_object() else {
            return false;
        };
        let Some(target) = ctx.game.object(target_id) else {
            return false;
        };
        if !self
            .target_filter
            .matches(target, &ctx.filter_ctx, ctx.game)
        {
            return false;
        }
        self.source_controller
            .matches_player(e.source_controller, &ctx.filter_ctx)
    }

    fn subscribed_kinds(&self) -> Option<Vec<EventKind>> {
        Some(vec![EventKind::BecomesTargeted])
    }

    fn display_lead(&self) -> Option<crate::triggers::TriggerLead> {
        Some(crate::triggers::TriggerLead::Whenever)
    }

    fn display(&self) -> String {
        let controller = match self.source_controller {
            PlayerFilter::You => "you control",
            PlayerFilter::Opponent => "an opponent controls",
            _ => "a player controls",
        };
        format!(
            "Whenever {} becomes the target of a spell or ability {}",
            singular_subject(self.target_filter.description()),
            controller
        )
    }
}

impl TriggerMatcher for PlayerOrObjectBecomesTargetedBySourceControllerTrigger {
    fn matches(&self, event: &TriggerEvent, ctx: &TriggerContext) -> bool {
        if event.kind() != EventKind::BecomesTargeted {
            return false;
        }
        let Some(e) = event.downcast::<BecomesTargetedEvent>() else {
            return false;
        };
        if !self
            .source_controller
            .matches_player(e.source_controller, &ctx.filter_ctx)
            || !self.source_kind_matches(e)
        {
            return false;
        }
        if let Some(player) = e.target_player()
            && self.player_filter.matches_player(player, &ctx.filter_ctx)
        {
            return true;
        }
        let Some(target_id) = e.target_object() else {
            return false;
        };
        let Some(target) = ctx.game.object(target_id) else {
            return false;
        };
        self.object_filter
            .matches(target, &ctx.filter_ctx, ctx.game)
    }

    fn subscribed_kinds(&self) -> Option<Vec<EventKind>> {
        Some(vec![EventKind::BecomesTargeted])
    }

    fn simultaneous_trigger_key(
        &self,
        event: &TriggerEvent,
    ) -> Option<crate::triggers::matcher_trait::SimultaneousTriggerKey> {
        (self.once_per_stack_object && event.kind() == EventKind::BecomesTargeted)
            .then_some(crate::triggers::matcher_trait::SimultaneousTriggerKey::TargetingBatch)
    }

    fn display_lead(&self) -> Option<crate::triggers::TriggerLead> {
        Some(crate::triggers::TriggerLead::Whenever)
    }

    fn display(&self) -> String {
        let controller = match self.source_controller {
            PlayerFilter::You => "you control",
            PlayerFilter::Opponent => "an opponent controls",
            _ => "a player controls",
        };
        if self.once_per_stack_object
            && self.player_filter == PlayerFilter::Any
            && self.source_controller == PlayerFilter::Any
            && self.object_filter == ObjectFilter::default()
            && self.source_kind == ironsmith_core::filter_model::StackObjectKind::SpellOrAbility
        {
            return "Whenever a player chooses one or more targets".to_string();
        }
        // "Whenever one or more creatures you control become the target of
        // an activated ability" (Professor Hojo): no player can match, so
        // only the object group is named.
        if self.once_per_stack_object
            && matches!(
                &self.player_filter,
                PlayerFilter::Excluding { base, excluded }
                    if **base == PlayerFilter::Any && **excluded == PlayerFilter::Any
            )
        {
            let object = self.object_filter.description();
            let object = object
                .strip_prefix("a ")
                .or_else(|| object.strip_prefix("an "))
                .unwrap_or(&object)
                .to_string();
            let plural = crate::triggers::combat::pluralize_one_or_more_attack_subject(&object);
            let tail = if self.source_controller == PlayerFilter::Any {
                String::new()
            } else {
                format!(" {controller}")
            };
            return format!(
                "Whenever one or more {plural} become the target of {}{tail}",
                self.source_kind_text()
            );
        }
        if self.once_per_stack_object {
            let object = self.object_filter.description();
            let object = object
                .strip_prefix("a ")
                .or_else(|| object.strip_prefix("an "))
                .unwrap_or(&object);
            return format!(
                "Whenever {} and/or at least one {} becomes the target of {} {}",
                crate::triggers::describe_player_filter_subject(&self.player_filter),
                object,
                self.source_kind_text(),
                controller
            );
        }
        format!(
            "Whenever {} or {} becomes the target of {} {}",
            crate::triggers::describe_player_filter_subject(&self.player_filter),
            self.object_filter.description(),
            self.source_kind_text(),
            controller
        )
    }
}

/// A single triggering object reads with an indefinite article ("a
/// creature"), unless the description already carries a determiner.
fn singular_subject(description: String) -> String {
    let lower = description.to_ascii_lowercase();
    let determined = [
        "a ", "an ", "the ", "another ", "this ", "that ", "each ", "target ",
    ]
    .iter()
    .any(|prefix| lower.starts_with(prefix));
    if determined || description.is_empty() {
        return description;
    }
    let article = if lower.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "an"
    } else {
        "a"
    };
    format!("{article} {description}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::CardBuilder;
    use crate::game_state::GameState;
    use crate::ids::{CardId, PlayerId};
    use crate::types::CardType;
    use crate::zone::Zone;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    fn create_creature(
        game: &mut GameState,
        name: &str,
        controller: PlayerId,
    ) -> crate::ids::ObjectId {
        let card = CardBuilder::new(CardId::new(), name)
            .card_types(vec![CardType::Creature])
            .build();
        game.create_object_from_card(&card, controller, Zone::Battlefield)
    }

    #[test]
    fn matches_when_target_and_controller_match() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = create_creature(&mut game, "Source", alice);
        let spell_source = create_creature(&mut game, "SpellSource", bob);

        let trigger = BecomesTargetedBySourceControllerTrigger::new(
            ObjectFilter::source(),
            PlayerFilter::Opponent,
        );
        let ctx = TriggerContext::for_source(source, alice, &game);
        let event = TriggerEvent::new_with_provenance(
            BecomesTargetedEvent::new(source, spell_source, bob, false),
            crate::provenance::ProvNodeId::default(),
        );

        assert!(trigger.matches(&event, &ctx));
    }

    #[test]
    fn does_not_match_when_controller_does_not_match() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let source = create_creature(&mut game, "Source", alice);
        let spell_source = create_creature(&mut game, "SpellSource", alice);

        let trigger = BecomesTargetedBySourceControllerTrigger::new(
            ObjectFilter::source(),
            PlayerFilter::Opponent,
        );
        let ctx = TriggerContext::for_source(source, alice, &game);
        let event = TriggerEvent::new_with_provenance(
            BecomesTargetedEvent::new(source, spell_source, alice, false),
            crate::provenance::ProvNodeId::default(),
        );

        assert!(!trigger.matches(&event, &ctx));
    }
}
