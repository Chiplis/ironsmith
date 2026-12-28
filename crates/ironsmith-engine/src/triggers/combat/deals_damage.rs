//! "Whenever [filter] deals damage" trigger.

use crate::events::DamageEvent;
use crate::events::DamageTarget;
use crate::events::EventKind;
use crate::filter::ObjectFilterExt as _;
use crate::target::ObjectFilter;
use crate::target::{PlayerFilter, PlayerFilterExt};
use crate::triggers::TriggerEvent;
use crate::triggers::{TriggerClauseReading, TriggerEventKind, TriggerQualifierKind};
use crate::triggers::matcher_trait::{
    SimultaneousTriggerKey, TriggerContext, TriggerMatcher, current_turn_matches_player_filter,
};

#[derive(Debug, Clone, PartialEq)]
pub struct DealsDamageTrigger {
    pub filter: ObjectFilter,
    pub damaged_player: Option<PlayerFilter>,
    pub combat_only: bool,
    pub noncombat_only: bool,
    pub damaged_player_one_or_more: bool,
    pub during_turn: Option<PlayerFilter>,
    pub source_surface: ironsmith_core::trigger_model::DamageSourceSurface,
}

impl DealsDamageTrigger {
    pub fn new(filter: ObjectFilter) -> Self {
        Self {
            filter,
            damaged_player: None,
            combat_only: false,
            noncombat_only: false,
            damaged_player_one_or_more: false,
            during_turn: None,
            source_surface: ironsmith_core::trigger_model::DamageSourceSurface::Filter,
        }
    }

    pub fn with_source_surface(
        filter: ObjectFilter,
        source_surface: ironsmith_core::trigger_model::DamageSourceSurface,
    ) -> Self {
        Self {
            source_surface,
            ..Self::new(filter)
        }
    }

    pub fn to_player(
        filter: ObjectFilter,
        damaged_player: PlayerFilter,
        source_surface: ironsmith_core::trigger_model::DamageSourceSurface,
    ) -> Self {
        Self {
            damaged_player: Some(damaged_player),
            ..Self::with_source_surface(filter, source_surface)
        }
    }

    pub fn combat_only(filter: ObjectFilter) -> Self {
        Self {
            combat_only: true,
            ..Self::new(filter)
        }
    }

    pub fn noncombat_to_player(
        filter: ObjectFilter,
        damaged_player: PlayerFilter,
        source_surface: ironsmith_core::trigger_model::DamageSourceSurface,
    ) -> Self {
        Self {
            noncombat_only: true,
            ..Self::to_player(filter, damaged_player, source_surface)
        }
    }

    pub fn damaged_player_one_or_more(mut self) -> Self {
        self.damaged_player_one_or_more = true;
        self
    }

    pub fn during_turn(mut self, player: PlayerFilter) -> Self {
        self.during_turn = Some(player);
        self
    }
}

pub(super) fn correct_damage_source_indefinite_article(description: String) -> String {
    let Some(rest) = description.strip_prefix("a ") else {
        return description;
    };
    if rest
        .chars()
        .next()
        .is_some_and(|first| matches!(first.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u'))
    {
        format!("an {rest}")
    } else {
        description
    }
}

impl TriggerMatcher for DealsDamageTrigger {
    fn matches(&self, event: &TriggerEvent, ctx: &TriggerContext) -> bool {
        if event.kind() != EventKind::Damage {
            return false;
        }
        let Some(e) = event.downcast::<DamageEvent>() else {
            return false;
        };
        if self.combat_only && !e.is_combat {
            return false;
        }
        if self.noncombat_only && e.is_combat {
            return false;
        }
        if self
            .during_turn
            .as_ref()
            .is_some_and(|player| !current_turn_matches_player_filter(player, ctx, None))
        {
            return false;
        }
        if let Some(player_filter) = &self.damaged_player {
            let DamageTarget::Player(player) = e.target else {
                return false;
            };
            if !player_filter.matches_player(player, &ctx.filter_ctx) {
                return false;
            }
        }
        if e.amount == 0
            || !super::damage_object_matches_filter(
                e.source,
                event.source_snapshot(),
                &self.filter,
                ctx,
            )
        {
            return false;
        }
        if self.filter.union_is_one_or_more()
            && e.is_combat
            && let DamageTarget::Player(damaged_player) = e.target
        {
            let already_matched = ctx.game.combat_damage_player_batch_hits().iter().any(
                |(prior_source, prior_player)| {
                    *prior_player == damaged_player
                        && ctx.game.object(*prior_source).is_some_and(|source| {
                            self.filter.matches(source, &ctx.filter_ctx, ctx.game)
                        })
                },
            );
            if already_matched {
                return false;
            }
        }
        true
    }

    fn subscribed_kinds(&self) -> Option<Vec<EventKind>> {
        Some(vec![EventKind::Damage])
    }

    fn event_value_amount(&self, event: &TriggerEvent, _ctx: &TriggerContext) -> Option<i32> {
        // Retain each occurrence's amount so simultaneous source groups can
        // sum "that much" instead of reading only their first receipt.
        event.downcast::<DamageEvent>().and_then(|damage| i32::try_from(damage.amount).ok())
    }

    fn simultaneous_trigger_key(&self, event: &TriggerEvent) -> Option<SimultaneousTriggerKey> {
        let damage = event.downcast::<DamageEvent>()?;
        // "A player is dealt damage" counts the recipient, regardless of
        // the number of simultaneous sources. An explicit "a source deals
        // damage" still gets one occurrence for each source.
        if self.damaged_player.is_some()
            && !self.combat_only
            && self.source_surface == ironsmith_core::trigger_model::DamageSourceSurface::Filter
            && self.filter == ObjectFilter::default()
        {
            return Some(if self.damaged_player_one_or_more {
                SimultaneousTriggerKey::DamageBatch
            } else {
                SimultaneousTriggerKey::DamageTarget(damage.target)
            });
        }
        match (
            self.filter.union_is_one_or_more(),
            self.damaged_player_one_or_more,
        ) {
            // An unconstrained recipient is not a separate trigger subject:
            // one source dealing damage simultaneously is one occurrence,
            // even when that damage has several recipients (CR 603.2c).
            (false, false) if self.damaged_player.is_none() => {
                Some(SimultaneousTriggerKey::DamageSource(damage.source))
            }
            (false, false) => None,
            (false, true) => Some(SimultaneousTriggerKey::DamageSource(damage.source)),
            (true, false) if self.damaged_player.is_some() => {
                Some(SimultaneousTriggerKey::DamageTarget(damage.target))
            }
            (true, false) | (true, true) => Some(SimultaneousTriggerKey::DamageBatch),
        }
    }

    fn display_lead(&self) -> Option<crate::triggers::TriggerLead> {
        Some(crate::triggers::TriggerLead::Whenever)
    }

    fn display(&self) -> String {
        self.reading().text()
    }

    fn clause_reading(&self) -> Option<TriggerClauseReading> {
        Some(self.reading())
    }
}

impl DealsDamageTrigger {
    /// The display sentence in typed parts: "<source> deal(s) <damage kind>
    /// [to <recipient>]", or the passive "<player> is dealt <damage kind>
    /// [by <source>]".
    fn reading(&self) -> TriggerClauseReading {
        let grouped_sources = self.filter.union_is_one_or_more();
        let mut surface_filter = self.filter.clone();
        surface_filter.set_union_one_or_more(false);
        let source_description =
            if self.source_surface == ironsmith_core::trigger_model::DamageSourceSurface::Source {
                generic_source_description(&surface_filter)
            } else if surface_filter == ObjectFilter::default() {
                "a source".to_string()
            } else if surface_filter.zone.is_none() {
                // A zone-unrestricted damage source includes spells; an
                // untyped one names its head noun "source", not "permanent"
                // ("a source of the chosen color", Circle of Affliction).
                let described = surface_filter.description_with_default_noun("source");
                if described != surface_filter.description()
                    && !["a ", "an ", "another ", "each ", "one "]
                        .iter()
                        .any(|article| described.starts_with(article))
                {
                    format!("a {described}")
                } else {
                    described
                }
            } else {
                surface_filter.description()
            };
        let source_description = correct_damage_source_indefinite_article(source_description);
        let source_description = if grouped_sources {
            format!(
                "one or more {}",
                pluralize_damage_source(&source_description)
            )
        } else {
            source_description
        };
        let verb = if grouped_sources { "deal" } else { "deals" };
        let (active_event, passive_kind) = if self.combat_only {
            (TriggerEventKind::DealsCombatDamage, "combat damage")
        } else if self.noncombat_only {
            (TriggerEventKind::DealsNoncombatDamage, "noncombat damage")
        } else {
            (TriggerEventKind::DealsDamage, "damage")
        };
        if self.source_surface == ironsmith_core::trigger_model::DamageSourceSurface::PassiveBy
            && let Some(player) = &self.damaged_player
        {
            return TriggerClauseReading::whenever(
                TriggerEventKind::IsDealtDamage,
                player.description(),
                format!("is dealt {passive_kind} by"),
            )
            .with_subject_player(player.clone())
            .with_object(source_description);
        }
        let during_turn = match self.during_turn.as_ref() {
            Some(PlayerFilter::You) => "during your turn",
            Some(PlayerFilter::Opponent) => "during an opponent's turn",
            Some(PlayerFilter::NotYou) => "during a turn other than yours",
            Some(PlayerFilter::Any | PlayerFilter::Active) => "during a player's turn",
            Some(_) | None => "",
        };
        let player_description = |player: &PlayerFilter| {
            if self.damaged_player_one_or_more {
                match player {
                    PlayerFilter::Opponent => "one or more of your opponents".to_string(),
                    PlayerFilter::NotYou => "one or more players other than you".to_string(),
                    PlayerFilter::Any => "one or more players".to_string(),
                    _ => player.description(),
                }
            } else {
                player.description()
            }
        };
        // "<source> deal(s) <damage kind> [to <recipient>]".
        let active = |recipient: Option<String>| {
            let mut reading = match recipient {
                Some(recipient) => TriggerClauseReading::whenever(
                    active_event,
                    source_description.clone(),
                    format!("{verb} {passive_kind} to"),
                )
                .with_object(recipient),
                None => TriggerClauseReading::whenever(
                    active_event,
                    source_description.clone(),
                    format!("{verb} {passive_kind}"),
                ),
            };
            reading.subject_plural = grouped_sources;
            reading
        };
        // "<player> is/are dealt <damage kind>": damage from any source.
        let passive = |player: &PlayerFilter, verb: &str| {
            let mut reading = TriggerClauseReading::whenever(
                TriggerEventKind::IsDealtDamage,
                player_description(player),
                format!("{verb} dealt {passive_kind}"),
            )
            .with_subject_player(player.clone());
            reading.subject_plural = self.damaged_player_one_or_more;
            reading
        };
        let reading = if self.combat_only {
            active(None)
        } else if self.noncombat_only {
            if let Some(player) = &self.damaged_player {
                if self.source_surface == ironsmith_core::trigger_model::DamageSourceSurface::Filter
                    && surface_filter == ObjectFilter::default()
                {
                    let verb = if self.damaged_player_one_or_more || *player == PlayerFilter::You {
                        "are"
                    } else {
                        "is"
                    };
                    passive(player, verb)
                } else {
                    active(Some(player_description(player)))
                }
            } else {
                active(None)
            }
        } else if let Some(player) = &self.damaged_player {
            if self.source_surface == ironsmith_core::trigger_model::DamageSourceSurface::Filter
                && self.filter == ObjectFilter::default()
            {
                // "Whenever you are dealt damage"; a quantified opponent
                // keeps the singular verb this sentence always had.
                let verb = if *player == PlayerFilter::You { "are" } else { "is" };
                passive(player, verb)
            } else {
                // "Whenever one or more Pirates you control deal damage to
                // your opponents": both sides grouped into one batch event.
                let recipient = if grouped_sources
                    && self.damaged_player_one_or_more
                    && *player == PlayerFilter::Opponent
                {
                    "your opponents".to_string()
                } else {
                    player_description(player)
                };
                active(Some(recipient))
            }
        } else {
            active(None)
        };
        reading.with_qualifier(TriggerQualifierKind::DuringTurn, during_turn)
    }
}

fn pluralize_damage_source(description: &str) -> String {
    let description = description
        .strip_prefix("a ")
        .or_else(|| description.strip_prefix("an "))
        .unwrap_or(description);
    let suffixes = [
        " you control",
        " you don't control",
        " an opponent controls",
        " your opponent controls",
        " controlled by an opponent",
        " controlled by you",
    ];
    let (subject, suffix) = suffixes
        .into_iter()
        .find_map(|suffix| {
            description
                .strip_suffix(suffix)
                .map(|subject| (subject, suffix))
        })
        .unwrap_or((description, ""));
    let mut words = subject
        .split_whitespace()
        .map(str::to_string)
        .collect::<Vec<_>>();
    let Some(noun) = words.last_mut() else {
        return description.to_string();
    };
    let lower = noun.to_ascii_lowercase();
    let plural = if lower.ends_with('y')
        && !lower
            .chars()
            .rev()
            .nth(1)
            .is_some_and(|ch| matches!(ch, 'a' | 'e' | 'i' | 'o' | 'u'))
    {
        format!("{}ies", &noun[..noun.len().saturating_sub(1)])
    } else if lower.ends_with('s')
        || lower.ends_with('x')
        || lower.ends_with('z')
        || lower.ends_with("ch")
        || lower.ends_with("sh")
        || lower.ends_with('o')
    {
        format!("{noun}es")
    } else {
        format!("{noun}s")
    };
    *noun = plural;
    let result = words.join(" ");
    format!("{result}{suffix}")
}

pub(super) fn generic_source_description(filter: &ObjectFilter) -> String {
    let uses_default_permanent_noun = filter.zone.is_none()
        && filter.card_types.is_empty()
        && filter.all_card_types.is_empty()
        && filter.subtypes.is_empty()
        && !filter.token
        && !filter.nontoken
        && filter.stack_kind.is_none();
    if uses_default_permanent_noun {
        let description = filter.description();
        if description.contains("permanent") {
            let source = description.replacen("permanent", "source", 1);
            if source == "source" {
                return "a source".to_string();
            }
            return source;
        }
    }
    let mut remaining = filter.clone();
    let controller = remaining.controller.take();
    if remaining != ObjectFilter::default() {
        return filter.description();
    }
    match controller {
        Some(PlayerFilter::You) => "a source you control".to_string(),
        Some(PlayerFilter::Opponent) => "a source an opponent controls".to_string(),
        Some(PlayerFilter::NotYou) => "a source you don't control".to_string(),
        None | Some(PlayerFilter::Any) => "a source".to_string(),
        _ => filter.description(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::CardBuilder;
    use crate::color::ColorSet;
    use crate::events::cause::EventCause;
    use crate::game_state::GameState;
    use crate::ids::{CardId, ObjectId, PlayerId};
    use crate::provenance::ProvNodeId;
    use crate::types::{CardType, Subtype};
    use crate::zone::Zone;

    #[test]
    fn test_display() {
        let trigger = DealsDamageTrigger::new(ObjectFilter::creature());
        assert!(trigger.display().contains("deals damage"));
    }

    #[test]
    fn generic_source_surface_and_opponent_recipient_are_preserved() {
        let mut filter = ObjectFilter::default();
        filter.controller = Some(PlayerFilter::You);
        let trigger = DealsDamageTrigger::noncombat_to_player(
            filter,
            PlayerFilter::Opponent,
            ironsmith_core::trigger_model::DamageSourceSurface::Source,
        );
        assert_eq!(
            trigger.display(),
            "Whenever a source you control deals noncombat damage to an opponent"
        );
    }

    #[test]
    fn grouped_noncombat_damage_to_opponents_is_limited_to_your_turn() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        game.turn.active_player = alice;
        let creature = CardBuilder::new(CardId::new(), "Damage Source")
            .card_types(vec![CardType::Creature])
            .build();
        let watcher = game.create_object_from_card(&creature, alice, Zone::Battlefield);
        let alice_source = game.create_object_from_card(&creature, alice, Zone::Battlefield);
        let bob_source = game.create_object_from_card(&creature, bob, Zone::Battlefield);
        let trigger = DealsDamageTrigger::noncombat_to_player(
            ObjectFilter::default().controlled_by(PlayerFilter::You),
            PlayerFilter::Opponent,
            ironsmith_core::trigger_model::DamageSourceSurface::Source,
        )
        .damaged_player_one_or_more()
        .during_turn(PlayerFilter::You);
        let event = |source, target, combat| {
            TriggerEvent::new_with_provenance(
                DamageEvent::with_cause(
                    source,
                    DamageTarget::Player(target),
                    1,
                    combat,
                    EventCause::effect(),
                ),
                ProvNodeId::default(),
            )
        };

        assert_eq!(
            trigger.display(),
            "Whenever a source you control deals noncombat damage to one or more of your opponents during your turn"
        );
        assert!(trigger.matches(
            &event(alice_source, bob, false),
            &TriggerContext::for_source(watcher, alice, &game),
        ));
        assert!(!trigger.matches(
            &event(alice_source, bob, true),
            &TriggerContext::for_source(watcher, alice, &game),
        ));
        assert!(!trigger.matches(
            &event(alice_source, alice, false),
            &TriggerContext::for_source(watcher, alice, &game),
        ));
        assert!(!trigger.matches(
            &event(bob_source, bob, false),
            &TriggerContext::for_source(watcher, alice, &game),
        ));

        game.turn.active_player = bob;
        assert!(!trigger.matches(
            &event(alice_source, bob, false),
            &TriggerContext::for_source(watcher, alice, &game),
        ));
    }

    #[test]
    fn grouped_hero_sources_preserve_plural_surface_and_recipient_batch_key() {
        let mut heroes = ObjectFilter::default()
            .with_subtype(Subtype::Hero)
            .controlled_by(PlayerFilter::You);
        heroes.set_union_one_or_more(true);
        let trigger = DealsDamageTrigger::to_player(
            heroes,
            PlayerFilter::Any,
            ironsmith_core::trigger_model::DamageSourceSurface::Filter,
        );
        assert_eq!(
            trigger.display(),
            "Whenever one or more Heroes you control deal damage to a player"
        );

        let damaged_player = PlayerId::from_index(1);
        let event = TriggerEvent::new_with_provenance(
            DamageEvent::with_cause(
                ObjectId::from_raw(9),
                DamageTarget::Player(damaged_player),
                2,
                false,
                EventCause::effect(),
            ),
            ProvNodeId::default(),
        );
        assert_eq!(
            trigger.simultaneous_trigger_key(&event),
            Some(SimultaneousTriggerKey::DamageTarget(DamageTarget::Player(
                damaged_player
            )))
        );
    }

    #[test]
    fn authored_generic_source_to_you_does_not_collapse_to_passive_voice() {
        let trigger = DealsDamageTrigger::to_player(
            ObjectFilter::default(),
            PlayerFilter::You,
            ironsmith_core::trigger_model::DamageSourceSurface::Source,
        );

        assert_eq!(trigger.display(), "Whenever a source deals damage to you");
    }

    #[test]
    fn opponent_controlled_source_matches_damage_from_the_stack() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let spell = CardBuilder::new(CardId::new(), "Damage Spell")
            .card_types(vec![CardType::Instant])
            .build();
        let spell_id = game.create_object_from_card(&spell, bob, Zone::Stack);
        let trigger = DealsDamageTrigger::to_player(
            ObjectFilter::default().controlled_by(PlayerFilter::Opponent),
            PlayerFilter::You,
            ironsmith_core::trigger_model::DamageSourceSurface::Source,
        );
        let ctx = TriggerContext::for_source(ObjectId::from_raw(100), alice, &game);
        let event = TriggerEvent::new_with_provenance(
            DamageEvent::with_cause(
                spell_id,
                DamageTarget::Player(alice),
                3,
                false,
                EventCause::effect(),
            ),
            ProvNodeId::default(),
        );

        assert_eq!(
            trigger.display(),
            "Whenever a source an opponent controls deals damage to you"
        );
        assert!(trigger.matches(&event, &ctx));
    }

    #[test]
    fn controlled_noncreature_source_matches_stack_spell_but_not_creature() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let spell = CardBuilder::new(CardId::new(), "Damage Spell")
            .card_types(vec![CardType::Instant])
            .build();
        let creature = CardBuilder::new(CardId::new(), "Damage Creature")
            .card_types(vec![CardType::Creature])
            .build();
        let spell_id = game.create_object_from_card(&spell, alice, Zone::Stack);
        let creature_id = game.create_object_from_card(&creature, alice, Zone::Battlefield);
        let mut filter = ObjectFilter::default().controlled_by(PlayerFilter::You);
        filter.excluded_card_types.push(CardType::Creature);
        let trigger = DealsDamageTrigger::with_source_surface(
            filter,
            ironsmith_core::trigger_model::DamageSourceSurface::Source,
        );
        let ctx = TriggerContext::for_source(ObjectId::from_raw(100), alice, &game);
        let event_from = |source| {
            TriggerEvent::new_with_provenance(
                DamageEvent::with_cause(
                    source,
                    DamageTarget::Player(bob),
                    3,
                    false,
                    EventCause::effect(),
                ),
                ProvNodeId::default(),
            )
        };

        assert_eq!(
            trigger.display(),
            "Whenever a noncreature source you control deals damage"
        );
        assert!(trigger.matches(&event_from(spell_id), &ctx));
        assert!(!trigger.matches(&event_from(creature_id), &ctx));
    }

    #[cfg(ironsmith_runtime_parser_tests)]
    #[test]
    fn parsed_controlled_instant_or_sorcery_damage_trigger_queues_for_both_spell_types() {
        use crate::cards::CardDefinitionBuilder;
        use crate::mana::{ManaCost, ManaSymbol};

        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let watcher = CardDefinitionBuilder::new(CardId::new(), "Spell Damage Watcher")
            .card_types(vec![CardType::Creature])
            .parse_text(
                "Whenever an instant or sorcery spell you control deals damage, you gain 1 life.",
            )
            .expect("controlled instant-or-sorcery damage trigger should parse");
        let parsed_trigger = watcher
            .abilities
            .iter()
            .find_map(|ability| match &ability.kind {
                crate::ability::AbilityKind::Triggered(triggered) => Some(triggered),
                _ => None,
            })
            .expect("watcher should retain its triggered ability");
        assert_eq!(
            parsed_trigger.trigger.display(),
            "Whenever an instant or sorcery spell you control deals damage"
        );
        game.create_object_from_definition(&watcher, alice, Zone::Battlefield);

        let damage_spell = |game: &mut GameState,
                            name: &str,
                            card_type: CardType,
                            controller: PlayerId,
                            zone: Zone| {
            let card = CardBuilder::new(CardId::new(), name)
                .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Red]]))
                .card_types(vec![card_type])
                .build();
            let object = game.create_object_from_card(&card, controller, zone);
            if zone == Zone::Stack {
                game.push_to_stack(crate::game_state::StackEntry::new(object, controller));
            }
            object
        };
        let your_instant = damage_spell(
            &mut game,
            "Your Instant",
            CardType::Instant,
            alice,
            Zone::Stack,
        );
        let your_sorcery = damage_spell(
            &mut game,
            "Your Sorcery",
            CardType::Sorcery,
            alice,
            Zone::Stack,
        );
        let opponents_instant = damage_spell(
            &mut game,
            "Opponent's Instant",
            CardType::Instant,
            bob,
            Zone::Stack,
        );
        let your_instant_card = damage_spell(
            &mut game,
            "Your Instant Card",
            CardType::Instant,
            alice,
            Zone::Graveyard,
        );
        game.refresh_continuous_state();

        let event_from = |source| {
            TriggerEvent::new_with_provenance(
                DamageEvent::with_cause(
                    source,
                    DamageTarget::Player(bob),
                    3,
                    false,
                    EventCause::effect(),
                ),
                ProvNodeId::default(),
            )
        };

        assert_eq!(
            crate::triggers::check_triggers(&game, &event_from(your_instant)).len(),
            1,
            "a controlled Instant spell should queue the trigger"
        );
        assert_eq!(
            crate::triggers::check_triggers(&game, &event_from(your_sorcery)).len(),
            1,
            "a controlled Sorcery spell should queue the trigger"
        );
        assert!(
            crate::triggers::check_triggers(&game, &event_from(opponents_instant)).is_empty(),
            "an opponent's Instant spell must not queue the trigger"
        );
        assert!(
            crate::triggers::check_triggers(&game, &event_from(your_instant_card)).is_empty(),
            "an Instant card outside the stack must not queue the trigger"
        );
    }

    #[test]
    fn passive_qualified_source_union_matches_each_authored_source_arm() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let red_instant = CardBuilder::new(CardId::new(), "Red Instant")
            .card_types(vec![CardType::Instant])
            .color_indicator(ColorSet::RED)
            .build();
        let red_planeswalker = CardBuilder::new(CardId::new(), "Red Planeswalker")
            .card_types(vec![CardType::Planeswalker])
            .color_indicator(ColorSet::RED)
            .build();
        let green_instant = CardBuilder::new(CardId::new(), "Green Instant")
            .card_types(vec![CardType::Instant])
            .color_indicator(ColorSet::GREEN)
            .build();
        let red_instant_id = game.create_object_from_card(&red_instant, alice, Zone::Stack);
        let red_planeswalker_id =
            game.create_object_from_card(&red_planeswalker, alice, Zone::Battlefield);
        let green_instant_id = game.create_object_from_card(&green_instant, alice, Zone::Stack);
        game.push_to_stack(crate::game_state::StackEntry::new(red_instant_id, alice));
        game.push_to_stack(crate::game_state::StackEntry::new(green_instant_id, alice));

        let mut instant_or_sorcery = ObjectFilter::default()
            .with_type(CardType::Instant)
            .with_type(CardType::Sorcery)
            .with_colors(ColorSet::RED)
            .controlled_by(PlayerFilter::You)
            .in_zone(Zone::Stack);
        instant_or_sorcery.set_union_connective(crate::filter::ObjectFilterUnionConnective::Or);
        let planeswalker = ObjectFilter::default()
            .with_type(CardType::Planeswalker)
            .with_colors(ColorSet::RED)
            .controlled_by(PlayerFilter::You)
            .in_zone(Zone::Battlefield);
        let mut source = ObjectFilter::default();
        source.any_of = vec![instant_or_sorcery, planeswalker];
        source.set_union_connective(crate::filter::ObjectFilterUnionConnective::Or);
        let trigger = DealsDamageTrigger::to_player(
            source,
            PlayerFilter::Opponent,
            ironsmith_core::trigger_model::DamageSourceSurface::PassiveBy,
        );
        let ctx = TriggerContext::for_source(ObjectId::from_raw(100), alice, &game);
        let event_from = |source| {
            TriggerEvent::new_with_provenance(
                DamageEvent::with_cause(
                    source,
                    DamageTarget::Player(bob),
                    3,
                    false,
                    EventCause::effect(),
                ),
                ProvNodeId::default(),
            )
        };

        assert!(trigger.matches(&event_from(red_instant_id), &ctx));
        assert!(trigger.matches(&event_from(red_planeswalker_id), &ctx));
        assert!(!trigger.matches(&event_from(green_instant_id), &ctx));
    }
}
