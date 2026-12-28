//! "Whenever [filter] deals combat damage to [player]" trigger.

use crate::events::DamageEvent;
use crate::events::DamageTarget;
use crate::events::EventKind;
use crate::filter::ObjectFilterExt as _;
use crate::filter::PlayerFilterExt;
use crate::target::{ObjectFilter, PlayerFilter};
use crate::triggers::TriggerEvent;
use crate::triggers::matcher_trait::{SimultaneousTriggerKey, TriggerContext, TriggerMatcher};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq)]
pub struct DealsCombatDamageToPlayerTrigger {
    pub filter: ObjectFilter,
    pub player: PlayerFilter,
    pub one_or_more: bool,
    /// "One or more creatures deal combat damage to a player": one event for
    /// each damaged player (CR 603.2c, 510.2), whose "that player" is that
    /// player and whose "that much damage" is the total dealt to them.
    /// Without it, "to one or more players" is one event for the whole step.
    pub each_damaged_player: bool,
    pub per_source_controller: bool,
    pub recipient_passive: bool,
    pub during_your_turn: bool,
    /// "... to a player or battle" (Zurgo and Ojutai): damaged permanents
    /// matching this filter are recipients too, each its own group.
    pub object_recipient: Option<ObjectFilter>,
}

impl DealsCombatDamageToPlayerTrigger {
    pub fn new(filter: ObjectFilter, player: PlayerFilter) -> Self {
        Self {
            filter,
            player,
            one_or_more: false,
            each_damaged_player: false,
            per_source_controller: false,
            recipient_passive: false,
            during_your_turn: false,
            object_recipient: None,
        }
    }

    /// "Whenever one or more [filter] deal combat damage to one or more
    /// players / of your opponents": once per combat damage step.
    pub fn one_or_more(filter: ObjectFilter, player: PlayerFilter) -> Self {
        Self {
            filter,
            player,
            one_or_more: true,
            each_damaged_player: false,
            per_source_controller: false,
            recipient_passive: false,
            during_your_turn: false,
            object_recipient: None,
        }
    }

    /// "Whenever one or more [filter] deal combat damage to a player / an
    /// opponent": once for each player dealt damage.
    pub fn one_or_more_each_player(filter: ObjectFilter, player: PlayerFilter) -> Self {
        Self {
            filter,
            player,
            one_or_more: true,
            each_damaged_player: true,
            per_source_controller: false,
            recipient_passive: false,
            during_your_turn: false,
            object_recipient: None,
        }
    }

    pub fn per_source_controller(filter: ObjectFilter, player: PlayerFilter, each_damaged_player: bool) -> Self {
        Self { filter, player, one_or_more: true, each_damaged_player, per_source_controller: true,
            recipient_passive: false, during_your_turn: false, object_recipient: None }
    }

    pub fn recipient_passive(player: PlayerFilter, during_your_turn: bool) -> Self {
        Self {
            filter: ObjectFilter::default(),
            player,
            one_or_more: true,
            each_damaged_player: false,
            per_source_controller: false,
            recipient_passive: true,
            during_your_turn,
            object_recipient: None,
        }
    }

    fn first_matching_hit_to_player_in_batch(
        &self,
        player: crate::ids::PlayerId,
        ctx: &TriggerContext,
    ) -> bool {
        for (source, damaged_player) in ctx.game.combat_damage_player_batch_hits() {
            if *damaged_player != player {
                continue;
            }
            if self.recipient_passive && self.filter == ObjectFilter::default() {
                return false;
            }
            let Some(source_obj) = ctx.game.object(*source) else {
                continue;
            };
            if self.filter.matches(source_obj, &ctx.filter_ctx, ctx.game) {
                return false;
            }
        }
        true
    }
}

impl TriggerMatcher for DealsCombatDamageToPlayerTrigger {
    fn canonical_model(&self) -> Option<ironsmith_core::trigger_model::Trigger> {
        use ironsmith_core::trigger_model::{Trigger as ModelTrigger, TriggerKind};
        if (self.recipient_passive
            && (!self.one_or_more || self.each_damaged_player || self.per_source_controller))
            || (!self.one_or_more && (self.each_damaged_player || self.per_source_controller))
        {
            return None;
        }
        let mut model = if self.recipient_passive && self.filter == ObjectFilter::default() {
            ModelTrigger::players_are_dealt_combat_damage_one_or_more(
                self.player.clone(), self.during_your_turn)
        } else if self.recipient_passive {
            // "Whenever your opponents are dealt combat damage, if any of
            // that damage was dealt by a Warrior" (Mindblade Render).
            let mut model = ModelTrigger::deals_combat_damage_to_player_one_or_more(
                self.filter.clone(), self.player.clone());
            if let TriggerKind::DealsCombatDamageToPlayer { recipient_passive, .. } = &mut model.kind {
                *recipient_passive = true;
            }
            model
        } else if self.per_source_controller {
            ModelTrigger::deals_combat_damage_per_source_controller(
                self.filter.clone(), self.player.clone(), self.each_damaged_player)
        } else if self.each_damaged_player {
            ModelTrigger::deals_combat_damage_to_each_player_one_or_more(
                self.filter.clone(), self.player.clone())
        } else if self.one_or_more {
            ModelTrigger::deals_combat_damage_to_player_one_or_more(
                self.filter.clone(), self.player.clone())
        } else {
            ModelTrigger::deals_combat_damage_to_player(
                self.filter.clone(), self.player.clone())
        };
        if let TriggerKind::DealsCombatDamageToPlayer {
            during_your_turn,
            object_recipient,
            ..
        } = &mut model.kind
        {
            *during_your_turn = self.during_your_turn;
            *object_recipient = self.object_recipient.clone();
        }
        Some(model)
    }

    fn matches(&self, event: &TriggerEvent, ctx: &TriggerContext) -> bool {
        if self.during_your_turn && !ctx.game.is_active_player(ctx.controller) {
            return false;
        }
        if event.kind() != EventKind::Damage {
            return false;
        }
        let Some(e) = event.downcast::<DamageEvent>() else {
            return false;
        };
        // Must be combat damage to a player; prevented damage isn't dealt
        // (CR 615.1).
        if !e.is_combat || e.amount == 0 {
            return false;
        }
        let damaged_player = match e.target {
            DamageTarget::Player(player) => player,
            // "... to a player or battle": a damaged permanent matching the
            // object recipient filter is its own grouped recipient.
            DamageTarget::Object(object) => {
                let Some(recipient) = self.object_recipient.as_ref() else {
                    return false;
                };
                let recipient_matches = ctx.game.object(object).is_some_and(|recipient_obj| {
                    recipient.matches(recipient_obj, &ctx.filter_ctx, ctx.game)
                });
                if !recipient_matches {
                    return false;
                }
                let Some(obj) = ctx.game.object(e.source) else {
                    return false;
                };
                return self.filter.matches(obj, &ctx.filter_ctx, ctx.game);
            }
        };
        if self.per_source_controller {
            let Some(source) = event.source_snapshot().filter(|snapshot| snapshot.object_id == e.source) else {
                ctx.game.record_token_resource_failure(&crate::effects::ExecutionError::IncompleteEvidence(
                    "controller-grouped combat damage requires its exact damage-time source receipt".into()));
                return false;
            };
            let mut player_ctx = ctx.filter_ctx.clone();
            player_ctx.filter_candidate_players = Some((source.controller, source.owner));
            // Every matching physical assignment participates; the simultaneous
            // key groups only this controller's assignments, not another's.
            return self.filter.matches_snapshot(source, &ctx.filter_ctx, ctx.game)
                && self.player.matches_player(damaged_player, &player_ctx);
        }
        if self.recipient_passive && self.filter == ObjectFilter::default() {
            return self.player.matches_player(damaged_player, &ctx.filter_ctx)
                && (!self.one_or_more
                    || self.each_damaged_player
                    || self.first_matching_hit_to_player_in_batch(damaged_player, ctx));
        }
        // A singular damage event keeps its original participant. Grouped
        // one-or-more triggers retain their existing batch owner/coalescing path.
        let snapshot = (!self.one_or_more).then(|| event.source_snapshot()).flatten()
            .filter(|snapshot| snapshot.object_id == e.source);
        let object = ctx.game.object(e.source);
        let source_matches = match snapshot {
            Some(snapshot) => self.filter.matches_snapshot(snapshot, &ctx.filter_ctx, ctx.game),
            None => object.is_some_and(|object| self.filter.matches(object, &ctx.filter_ctx, ctx.game)),
        };
        if !source_matches { return false; }
        // "... deals combat damage to its owner": the player filter is
        // relative to the damage source (the filter candidate).
        let player_matches = if matches!(
            self.player,
            PlayerFilter::OwnerOf(crate::filter::ObjectRef::FilterCandidate)
                | PlayerFilter::ControllerOf(crate::filter::ObjectRef::FilterCandidate)
        ) {
            let mut player_ctx = ctx.filter_ctx.clone();
            player_ctx.filter_candidate_players = snapshot.map(|snapshot| (snapshot.controller, snapshot.owner))
                .or_else(|| object.map(|object| (ctx.game.controller_of(object), object.owner)));
            self.player.matches_player(damaged_player, &player_ctx)
        } else {
            self.player.matches_player(damaged_player, &ctx.filter_ctx)
        };
        if !player_matches {
            return false;
        }
        // Per damaged player, every matching assignment belongs to that
        // player's event; the per-recipient grouping queues it once and sums
        // the damage.
        if !self.one_or_more || self.each_damaged_player {
            return true;
        }
        self.first_matching_hit_to_player_in_batch(damaged_player, ctx)
    }

    fn subscribed_kinds(&self) -> Option<Vec<EventKind>> {
        Some(vec![EventKind::Damage])
    }

    fn simultaneous_trigger_key(&self, event: &TriggerEvent) -> Option<SimultaneousTriggerKey> {
        let damage = event.downcast::<DamageEvent>()?;
        if !self.one_or_more {
            // The grammar represents "a player is dealt combat damage" with
            // an empty source filter. Each recipient is dealt one combined
            // amount in this step (CR 510.2). A specified damaging creature
            // instead triggers individually for each matching source.
            return (self.filter == ObjectFilter::default())
                .then_some(SimultaneousTriggerKey::DamageTarget(damage.target));
        }
        if self.per_source_controller {
            let controller = event.source_snapshot().filter(|snapshot| snapshot.object_id == damage.source)?.controller;
            return Some(SimultaneousTriggerKey::DamageSourceController(controller,
                self.each_damaged_player.then_some(damage.target)));
        }
        if self.each_damaged_player {
            return Some(SimultaneousTriggerKey::DamageTarget(damage.target));
        }
        Some(SimultaneousTriggerKey::DamageBatch)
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

    fn event_value_amount(&self, event: &TriggerEvent, ctx: &TriggerContext) -> Option<i32> {
        if !self.one_or_more || !self.matches(event, ctx) {
            return None;
        }
        let damage = event.downcast::<DamageEvent>()?;
        if self.object_recipient.is_some()
            && self.each_damaged_player
            && matches!(damage.target, DamageTarget::Object(_))
        {
            return Some(ironsmith_core::quantity::clamp_i32_from_u32(damage.amount));
        }
        let DamageTarget::Player(current_player) = damage.target else {
            return None;
        };
        if self.per_source_controller {
            return Some(ironsmith_core::quantity::clamp_i32_from_u32(damage.amount));
        }
        // "That much damage" / "the amount of damage those creatures dealt to
        // that player": this assignment's share of the per-player total.
        if self.each_damaged_player {
            return Some(ironsmith_core::quantity::clamp_i32_from_u32(damage.amount));
        }

        let mut damaged_players = HashSet::new();
        damaged_players.insert(current_player);
        for (source, player) in ctx.game.combat_damage_player_batch_hits() {
            if !self.player.matches_player(*player, &ctx.filter_ctx) {
                continue;
            }
            if self.recipient_passive {
                damaged_players.insert(*player);
                continue;
            }
            let Some(source_obj) = ctx.game.object(*source) else {
                continue;
            };
            if self.filter.matches(source_obj, &ctx.filter_ctx, ctx.game) {
                damaged_players.insert(*player);
            }
        }
        Some(i32::try_from(damaged_players.len()).unwrap_or(i32::MAX))
    }
}

fn with_indefinite_article(subject: String) -> String {
    let trimmed = subject.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("a ")
        || lower.starts_with("an ")
        || lower.starts_with("the ")
        || lower.starts_with("this ")
        || lower.starts_with("that ")
        || lower.starts_with("target ")
        || lower.starts_with("your ")
        || lower.starts_with("their ")
    {
        return trimmed.to_string();
    }
    let article = if trimmed
        .chars()
        .next()
        .is_some_and(|ch| matches!(ch.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u'))
    {
        "an"
    } else {
        "a"
    };
    format!("{article} {trimmed}")
}

impl DealsCombatDamageToPlayerTrigger {
    /// The active "<source> deal(s) combat damage to <player>" sentence in
    /// typed parts; `Err` carries a passive ("... is dealt combat damage")
    /// sentence.
    fn display_parts(&self) -> Result<crate::triggers::TriggerClauseReading, String> {
        if self.recipient_passive && self.filter != ObjectFilter::default() {
            let recipient = match &self.player {
                PlayerFilter::Opponent => "your opponents".to_string(),
                PlayerFilter::Any => "players".to_string(),
                other => other.description(),
            };
            let source = self.filter.description();
            let article = if source.starts_with(['a', 'e', 'i', 'o', 'u', 'A', 'E', 'I', 'O', 'U']) {
                "an"
            } else {
                "a"
            };
            return Err(format!(
                "Whenever {recipient} are dealt combat damage{}, if any of that damage was dealt by {article} {source}",
                if self.during_your_turn { " during your turn" } else { "" }
            ));
        }
        if self.recipient_passive {
            let recipient = match &self.player {
                PlayerFilter::Opponent => "of your opponents",
                PlayerFilter::Any => "players",
                _ => return Err(format!("Whenever one or more {} are dealt combat damage{}",
                    self.player.description(),
                    if self.during_your_turn { " during your turn" } else { "" })),
            };
            return Err(format!("Whenever one or more {recipient} are dealt combat damage{}",
                if self.during_your_turn { " during your turn" } else { "" }));
        }
        if !self.one_or_more && self.filter == ObjectFilter::default() {
            let player = self.player.description();
            if player == "you" {
                return Err("Whenever you're dealt combat damage".to_string());
            }
            return Err(format!("Whenever {player} is dealt combat damage"));
        }
        // Combat damage already implies a creature; oracle says "a Vehicle
        // you control deals combat damage", not "a Vehicle creature ...".
        let surface_filter = if self.filter.card_types == [crate::types::CardType::Creature]
            && !self.filter.subtypes.is_empty()
            && self.filter.all_card_types.is_empty()
        {
            let mut stripped = self.filter.clone();
            stripped.card_types.clear();
            stripped
        } else {
            self.filter.clone()
        };
        if self.one_or_more {
            // The plural form keeps the authored noun: "one or more Ninja or
            // Rogue creatures you control".
            let mut subject = crate::static_abilities::pluralized_subject_text(&self.filter);
            if self.filter.controller == Some(PlayerFilter::Opponent) {
                subject = if self.per_source_controller {
                    subject.replace("your opponents control", "an opponent controls")
                } else {
                    subject.replace("an opponent controls", "your opponents control")
                };
            }
            let subject = subject.strip_prefix("All ").unwrap_or(&subject);
            let mut player = match (&self.player, self.each_damaged_player) {
                (PlayerFilter::Opponent, false) => "one or more of your opponents".to_string(),
                (PlayerFilter::Any, false) => "one or more players".to_string(),
                (PlayerFilter::Opponent, true) => "an opponent".to_string(),
                _ => self.player.description(),
            };
            if let Some(object) = self.object_recipient.as_ref() {
                let object = object.description();
                let object = object.strip_prefix("a ").or_else(|| object.strip_prefix("an ")).unwrap_or(&object);
                player = format!("{player} or {object}");
            }
            return Ok(crate::triggers::TriggerClauseReading::whenever(
                crate::triggers::TriggerEventKind::DealsCombatDamage,
                format!("one or more {subject}"),
                "deal combat damage to",
            )
            .with_plural_subject()
            .with_object(player)
            .with_qualifier(
                crate::triggers::TriggerQualifierKind::DuringTurn,
                if self.during_your_turn { "during your turn" } else { "" },
            ));
        }
        // "a player": the one recipient whose article a following recipient
        // shares ("a player or planeswalker").
        let any_player = matches!(self.player, PlayerFilter::Any);
        let player = if matches!(self.player, PlayerFilter::Opponent) {
            "one of your opponents".to_string()
        } else if matches!(
            self.player,
            PlayerFilter::OwnerOf(crate::filter::ObjectRef::FilterCandidate)
        ) {
            "its owner".to_string()
        } else if matches!(
            self.player,
            PlayerFilter::ControllerOf(crate::filter::ObjectRef::FilterCandidate)
        ) {
            "its controller".to_string()
        } else {
            self.player.description()
        };
        // "equipped creature" / "enchanted creature" names the one object
        // the source is attached to (CR 301.5c, 303.4e): no article.
        let names_attached_object = surface_filter.tagged_constraints.iter().any(|constraint| {
            constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                && matches!(constraint.tag.as_str(), "equipped" | "enchanted")
        });
        let subject = if names_attached_object {
            surface_filter.description()
        } else {
            with_indefinite_article(surface_filter.description())
        };
        let player = if any_player {
            crate::triggers::TriggerNounPhrase::with_article("a", "player")
        } else {
            crate::triggers::TriggerNounPhrase::bare(player)
        };
        Ok(crate::triggers::TriggerClauseReading::whenever(crate::triggers::TriggerEventKind::DealsCombatDamage, subject, "deals combat damage to")
            .with_object_phrase(player)
            .with_qualifier(
                crate::triggers::TriggerQualifierKind::DuringTurn,
                if self.during_your_turn { "during your turn" } else { "" },
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::game_state::GameState;
    use crate::ids::{CardId, ObjectId, PlayerId};
    use crate::types::CardType;
    use crate::zone::Zone;

    fn setup_game() -> GameState {
        crate::tests::test_helpers::setup_two_player_game()
    }

    fn create_creature(game: &mut GameState, name: &str, controller: PlayerId) -> ObjectId {
        let card = CardBuilder::new(CardId::from_raw(game.new_object_id().0 as u32), name)
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        game.create_object_from_card(&card, controller, Zone::Battlefield)
    }

    fn combat_damage(source: ObjectId, player: PlayerId) -> DamageEvent {
        DamageEvent::with_cause(
            source,
            DamageTarget::Player(player),
            2,
            true,
            crate::events::cause::EventCause::combat_damage(source),
        )
    }

    #[test]
    fn passive_grouped_recipient_matches_other_controller_only_on_your_turn() {
        let mut game = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        let a = PlayerId(0);
        let b = PlayerId(1);
        let c = PlayerId(2);
        let watcher = create_creature(&mut game, "Watcher", a);
        let b_source = create_creature(&mut game, "B source", b);
        let c_source = create_creature(&mut game, "C source", c);
        let trigger = DealsCombatDamageToPlayerTrigger::recipient_passive(
            PlayerFilter::Opponent, true,
        );
        assert_eq!(trigger.display(),
            "Whenever one or more of your opponents are dealt combat damage during your turn");
        let event = |source, recipient, amount| {
            TriggerEvent::new_with_provenance(
                DamageEvent::with_cause(
                    source, DamageTarget::Player(recipient), amount, true,
                    crate::events::cause::EventCause::combat_damage(source),
                ),
                Default::default(),
            )
        };
        game.turn.active_player = a;
        let ctx = TriggerContext::for_source(watcher, a, &game);
        assert!(trigger.matches(&event(b_source, c, 2), &ctx),
            "the damaging creature need not be controlled by the watcher");
        assert!(!trigger.matches(&event(b_source, a, 2), &ctx),
            "damage dealt to the watcher is not damage to an opponent");
        assert!(!trigger.matches(&event(b_source, c, 0), &ctx),
            "prevented damage does not satisfy the trigger");
        game.turn.active_player = b;
        let ctx = TriggerContext::for_source(watcher, a, &game);
        assert!(!trigger.matches(&event(b_source, c, 2), &ctx),
            "the same opponent damage is excluded on another player's turn");
        assert!(!trigger.matches(&event(c_source, b, 2), &ctx));
    }

    #[test]
    fn passive_opponent_damage_queues_trigger_for_other_players_source_only_on_your_turn() {
        use crate::ability::Ability;
        use crate::cards::CardDefinitionBuilder;
        use crate::effect::Effect;
        let mut game = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        let a = PlayerId(0);
        let b = PlayerId(1);
        let c = PlayerId(2);
        let watcher = CardDefinitionBuilder::new(CardId::new(), "Combat watcher")
            .card_types(vec![CardType::Creature])
            .with_ability(Ability::triggered(
                crate::triggers::Trigger::players_are_dealt_combat_damage_one_or_more(
                    PlayerFilter::Opponent, true,
                ),
                vec![Effect::gain_life(1)],
            ))
            .build();
        let watcher_id = game.create_object_from_definition(&watcher, a, Zone::Battlefield);
        let b_source = create_creature(&mut game, "B source", b);
        let event = TriggerEvent::new_with_provenance(combat_damage(b_source, c), Default::default());
        game.turn.active_player = a;
        let entries = crate::triggers::check_triggers(&game, &event);
        assert_eq!(entries.iter().filter(|entry| entry.source == watcher_id).count(), 1);
        game.turn.active_player = b;
        assert!(crate::triggers::check_triggers(&game, &event).is_empty());
    }

    #[test]
    fn singular_passive_damage_groups_by_recipient_but_creatures_trigger_individually() {
        use crate::ability::Ability;
        use crate::cards::CardDefinitionBuilder;
        use crate::effect::Effect;
        use crate::triggers::{Trigger, TriggerQueue};

        let mut game = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        let [a, b, c] = [PlayerId(0), PlayerId(1), PlayerId(2)];
        let [passive, active] = [ObjectFilter::default(), ObjectFilter::creature()].map(|source| {
            let watcher = CardDefinitionBuilder::new(CardId::new(), "Damage watcher")
                .card_types(vec![CardType::Artifact])
                .with_ability(Ability::triggered(
                    Trigger::deals_combat_damage_to_player(source, PlayerFilter::Opponent),
                    vec![Effect::gain_life(1)],
                ))
                .build();
            game.create_object_from_definition(&watcher, a, Zone::Battlefield)
        });
        let sources = ["First", "Second", "Third"].map(|name| create_creature(&mut game, name, a));
        let mut queue = TriggerQueue::new();
        for step in 1..=2 {
            let batch = game.provenance_graph_mut().alloc_root_event(EventKind::Damage);
            let events = sources.into_iter().zip([b, b, c]).map(|(source, target)| {
                TriggerEvent::new_with_provenance(combat_damage(source, target), batch)
                    .with_simultaneous_batch(batch)
            }).collect();
            crate::game_loop::queue_triggers_from_reported_events(&mut game, &mut queue, events, false);
            let count = |id| queue.entries.iter().filter(|entry| entry.source == id).count();
            assert_eq!(count(passive), 2 * step);
            assert_eq!(count(active), 3 * step);
        }
    }

    #[test]
    fn passive_opponent_damage_from_several_sources_and_recipients_queues_once() {
        use crate::ability::Ability;
        use crate::cards::CardDefinitionBuilder;
        use crate::effect::Effect;
        let mut game = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        let a = PlayerId(0);
        let b = PlayerId(1);
        let c = PlayerId(2);
        let watcher = CardDefinitionBuilder::new(CardId::new(), "Combat watcher")
            .card_types(vec![CardType::Creature])
            .with_ability(Ability::triggered(
                crate::triggers::Trigger::players_are_dealt_combat_damage_one_or_more(
                    PlayerFilter::Opponent, true,
                ),
                vec![Effect::gain_life(1)],
            ))
            .build();
        let watcher_id = game.create_object_from_definition(&watcher, a, Zone::Battlefield);
        let b_source = create_creature(&mut game, "B source", b);
        let c_source = create_creature(&mut game, "C source", c);
        game.turn.active_player = a;
        let batch = game.provenance_graph_mut().alloc_root_event(EventKind::Damage);
        let events = [
            combat_damage(b_source, c),
            combat_damage(c_source, b),
        ].into_iter().map(|damage| {
            TriggerEvent::new_with_provenance(damage, batch)
                .with_simultaneous_batch(batch)
        }).collect();
        let mut queue = crate::triggers::TriggerQueue::new();
        crate::game_loop::queue_triggers_from_reported_events(
            &mut game, &mut queue, events, false,
        );
        assert_eq!(queue.entries.iter().filter(|entry| entry.source == watcher_id).count(), 1,
            "all opponent damage in one simultaneous combat batch triggers once");
    }

    #[test]
    fn active_source_turn_qualifier_survives_native_model_round_trip() {
        let mut native_matcher = DealsCombatDamageToPlayerTrigger::one_or_more(
            ObjectFilter::creature().you_control(), PlayerFilter::Opponent,
        );
        native_matcher.during_your_turn = true;
        let native = crate::triggers::Trigger::new(native_matcher);
        let model = native.compiled_model().expect("native trigger model").clone();
        assert!(matches!(model.kind,
            ironsmith_core::trigger_model::TriggerKind::DealsCombatDamageToPlayer {
                recipient_passive: false, during_your_turn: true, ..
            }
        ));
        let restored = crate::triggers::Trigger::from_model(model)
            .expect("turn-qualified active source trigger should restore");
        let restored = restored.downcast_ref::<DealsCombatDamageToPlayerTrigger>()
            .expect("combat damage matcher");
        assert!(restored.during_your_turn);
        assert!(!restored.recipient_passive);
        assert_eq!(restored.display(),
            "Whenever one or more creatures you control deal combat damage to one or more of your opponents during your turn");
    }

    #[test]
    fn native_model_rejects_incoherent_grouping_flags() {
        let mut matcher = DealsCombatDamageToPlayerTrigger::new(
            ObjectFilter::creature(), PlayerFilter::Opponent);
        matcher.each_damaged_player = true;
        assert!(crate::triggers::Trigger::new(matcher.clone()).compiled_model().is_none());
        matcher.one_or_more = true;
        assert!(crate::triggers::Trigger::new(matcher.clone()).compiled_model().is_some());
        matcher.recipient_passive = true;
        assert!(crate::triggers::Trigger::new(matcher).compiled_model().is_none());
    }

    #[test]
    fn test_display() {
        let trigger =
            DealsCombatDamageToPlayerTrigger::new(ObjectFilter::creature(), PlayerFilter::Any);
        assert!(trigger.display().contains("deals combat damage"));
    }

    #[test]
    fn singular_controller_group_uses_completed_source_snapshots_and_does_not_suppress_a_later_actor() {
        let mut game = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        let a = PlayerId(0); let b = PlayerId(1); let c = PlayerId(2);
        let one = create_creature(&mut game, "B one", b);
        let two = create_creature(&mut game, "B two", b);
        let three = create_creature(&mut game, "C one", c);
        let events = [one, two, three].into_iter().map(|id| {
            TriggerEvent::new_with_provenance(combat_damage(id, a), Default::default())
                .with_source_snapshot(crate::snapshot::ObjectSnapshot::from_object(game.object(id).unwrap(), &game))
        }).collect::<Vec<_>>();
        let trigger = DealsCombatDamageToPlayerTrigger::per_source_controller(
            ObjectFilter::creature().opponent_controls(), PlayerFilter::You, true);
        game.record_combat_damage_player_batch_hit(one, a);
        for id in [one, two, three] { game.set_current_controller(id, a).unwrap(); }
        let (resource_root, resource_meter) = game.begin_token_resource_scope();
        let ctx = TriggerContext::for_source(ObjectId::from_raw(1000), a, &game);
        for event in &events { assert!(trigger.matches(event, &ctx)); }
        assert_eq!(trigger.simultaneous_trigger_key(&events[0]), trigger.simultaneous_trigger_key(&events[1]));
        assert_ne!(trigger.simultaneous_trigger_key(&events[0]), trigger.simultaneous_trigger_key(&events[2]));
        let missing = TriggerEvent::new_with_provenance(combat_damage(one, a), Default::default());
        assert!(!trigger.matches(&missing, &ctx));
        assert!(matches!(game.token_resource_failure(), Some(crate::effects::ExecutionError::IncompleteEvidence(_))));
        game.end_token_resource_scope(resource_root, &resource_meter);
    }

    #[test]
    fn test_one_or_more_opponent_display_uses_plural_opponents_phrase() {
        let trigger = DealsCombatDamageToPlayerTrigger::one_or_more(
            ObjectFilter::creature(),
            PlayerFilter::Opponent,
        );
        assert_eq!(
            trigger.display(),
            "Whenever one or more creatures deal combat damage to one or more of your opponents"
        );
    }

    #[test]
    fn possessive_subject_does_not_gain_an_indefinite_article() {
        assert_eq!(
            with_indefinite_article("your commander".to_string()),
            "your commander"
        );
    }

    #[test]
    fn one_or_more_subtype_subject_keeps_the_typed_subtype_scope() {
        let trigger = DealsCombatDamageToPlayerTrigger::one_or_more(
            ObjectFilter::default()
                .with_subtype(crate::types::Subtype::Assassin)
                .you_control(),
            PlayerFilter::Any,
        );
        assert!(trigger.one_or_more);
        assert_eq!(trigger.filter.controller, Some(PlayerFilter::You));
        assert_eq!(
            trigger.filter.subtypes,
            vec![crate::types::Subtype::Assassin]
        );
        assert_eq!(trigger.player, PlayerFilter::Any);
    }

    #[test]
    fn unrestricted_source_display_uses_passive_recipient_surface() {
        let you = DealsCombatDamageToPlayerTrigger::new(ObjectFilter::default(), PlayerFilter::You);
        assert_eq!(you.display(), "Whenever you're dealt combat damage");

        let opponent =
            DealsCombatDamageToPlayerTrigger::new(ObjectFilter::default(), PlayerFilter::Opponent);
        assert_eq!(
            opponent.display(),
            "Whenever an opponent is dealt combat damage"
        );
    }

    #[test]
    fn test_one_or_more_matches_only_first_matching_hit_per_player_in_batch() {
        let mut game = setup_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source_id = ObjectId::from_raw(100);
        let attacker_one = create_creature(&mut game, "A", alice);
        let attacker_two = create_creature(&mut game, "B", alice);

        let trigger = DealsCombatDamageToPlayerTrigger::one_or_more(
            ObjectFilter::creature(),
            PlayerFilter::Any,
        );
        let ctx = TriggerContext::for_source(source_id, alice, &game);
        let first_event = TriggerEvent::new_with_provenance(
            combat_damage(attacker_one, bob),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(trigger.matches(&first_event, &ctx));

        game.record_combat_damage_player_batch_hit(attacker_one, bob);
        let ctx = TriggerContext::for_source(source_id, alice, &game);
        let second_event = TriggerEvent::new_with_provenance(
            combat_damage(attacker_two, bob),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(!trigger.matches(&second_event, &ctx));
    }

    #[test]
    fn test_one_or_more_groups_the_damage_batch_and_counts_distinct_damaged_players() {
        let mut game = GameState::new(
            vec![
                "Alice".to_string(),
                "Bob".to_string(),
                "Charlie".to_string(),
            ],
            20,
        );
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let charlie = PlayerId::from_index(2);
        let source_id = ObjectId::from_raw(100);
        let attacker_one = create_creature(&mut game, "A", alice);
        let attacker_two = create_creature(&mut game, "B", alice);
        let trigger = DealsCombatDamageToPlayerTrigger::one_or_more(
            ObjectFilter::creature(),
            PlayerFilter::Opponent,
        );

        game.record_combat_damage_player_batch_hit(attacker_one, bob);
        let ctx = TriggerContext::for_source(source_id, alice, &game);
        let event = TriggerEvent::new_with_provenance(
            combat_damage(attacker_two, charlie),
            crate::provenance::ProvNodeId::default(),
        );

        assert!(trigger.matches(&event, &ctx));
        assert_eq!(
            trigger.simultaneous_trigger_key(&event),
            Some(SimultaneousTriggerKey::DamageBatch)
        );
        assert_eq!(trigger.event_value_amount(&event, &ctx), Some(2));
    }

    #[test]
    fn test_matches_respects_damaged_player_filter() {
        let mut game = GameState::new(
            vec![
                "Alice".to_string(),
                "Bob".to_string(),
                "Charlie".to_string(),
            ],
            20,
        );
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let charlie = PlayerId::from_index(2);
        let source_id = ObjectId::from_raw(100);
        let attacker = create_creature(&mut game, "Attacker", bob);
        let trigger =
            DealsCombatDamageToPlayerTrigger::new(ObjectFilter::creature(), PlayerFilter::You);
        let ctx = TriggerContext::for_source(source_id, alice, &game);

        let hits_charlie = TriggerEvent::new_with_provenance(
            combat_damage(attacker, charlie),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(!trigger.matches(&hits_charlie, &ctx));

        let hits_alice = TriggerEvent::new_with_provenance(
            combat_damage(attacker, alice),
            crate::provenance::ProvNodeId::default(),
        );
        assert!(trigger.matches(&hits_alice, &ctx));
    }
}
