//! "Whenever [player] sacrifices [filter]" trigger.

use crate::events::EventKind;
use crate::events::permanents::SacrificeEvent;
use crate::filter::ObjectFilterExt as _;
use crate::target::{ObjectFilter, PlayerFilter};
use crate::triggers::TriggerEvent;
use crate::triggers::matcher_trait::{TriggerContext, TriggerMatcher};

fn with_indefinite_article(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.starts_with("a ")
        || trimmed.starts_with("an ")
        || trimmed.starts_with("the ")
        || trimmed.starts_with("another ")
    {
        return trimmed.to_string();
    }
    let article = if matches!(
        trimmed.chars().next().map(|ch| ch.to_ascii_lowercase()),
        Some('a' | 'e' | 'i' | 'o' | 'u')
    ) {
        "an"
    } else {
        "a"
    };
    format!("{article} {trimmed}")
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlayerSacrificesTrigger {
    pub player: PlayerFilter,
    pub filter: ObjectFilter,
    pub one_or_more_surface: bool,
}

impl PlayerSacrificesTrigger {
    pub fn new(player: PlayerFilter, filter: ObjectFilter) -> Self {
        Self {
            player,
            filter,
            one_or_more_surface: false,
        }
    }

    pub fn with_one_or_more_surface(mut self, one_or_more: bool) -> Self {
        self.one_or_more_surface = one_or_more;
        self
    }
}

impl TriggerMatcher for PlayerSacrificesTrigger {
    fn matches(&self, event: &TriggerEvent, ctx: &TriggerContext) -> bool {
        if event.kind() != EventKind::Sacrifice {
            return false;
        }
        let Some(e) = event.downcast::<SacrificeEvent>() else {
            return false;
        };

        let sacrificing_player = e
            .sacrificing_player
            .or_else(|| e.snapshot.as_ref().map(|s| s.controller))
            .or_else(|| {
                ctx.game
                    .object(e.permanent)
                    .map(|o| ctx.game.controller_of(o))
            });

        let player_matches = match (&self.player, sacrificing_player) {
            (PlayerFilter::You, Some(player)) => player == ctx.controller,
            (PlayerFilter::Opponent, Some(player)) => ctx.game.are_opponents(ctx.controller, player),
            (PlayerFilter::Any, Some(_)) => true,
            (PlayerFilter::Specific(expected), Some(player)) => player == *expected,
            (PlayerFilter::You, None)
            | (PlayerFilter::Opponent, None)
            | (PlayerFilter::Any, None)
            | (PlayerFilter::Specific(_), None) => false,
            _ => true,
        };
        if !player_matches {
            return false;
        }

        if let Some(obj) = ctx.game.object(e.permanent) {
            self.filter.matches(obj, &ctx.filter_ctx, ctx.game)
        } else if let Some(snapshot) = e.snapshot.as_ref() {
            self.filter
                .matches_snapshot(snapshot, &ctx.filter_ctx, ctx.game)
        } else {
            false
        }
    }

    /// "Whenever you sacrifice one or more Foods" (Camellia, the Seedmiser)
    /// triggers once for all of one player's sacrifices in one simultaneous
    /// action, such as a "sacrifice two artifacts" cost (CR 603.2c).
    fn simultaneous_trigger_key(
        &self,
        event: &TriggerEvent,
    ) -> Option<crate::triggers::matcher_trait::SimultaneousTriggerKey> {
        if !self.one_or_more_surface || event.kind() != EventKind::Sacrifice {
            return None;
        }
        let e = event.downcast::<SacrificeEvent>()?;
        let player = e
            .sacrificing_player
            .or_else(|| e.snapshot.as_ref().map(|snapshot| snapshot.controller))?;
        Some(crate::triggers::matcher_trait::SimultaneousTriggerKey::SacrificeBatch(player))
    }

    /// A sacrificed permanent leaves the battlefield, so this is a
    /// leaves-the-battlefield ability that looks back in time (CR 603.6c,
    /// 603.10a): a watcher sacrificed together with other permanents still
    /// sees each of them being sacrificed.
    fn looks_back_for_source(&self, event: &TriggerEvent) -> bool {
        event.kind() == EventKind::Sacrifice
    }

    fn display(&self) -> String {
        let player_text = match &self.player {
            PlayerFilter::You => "you sacrifice",
            PlayerFilter::Opponent => "an opponent sacrifices",
            PlayerFilter::Any => "a player sacrifices",
            _ => "someone sacrifices",
        };
        let subject = if self.one_or_more_surface {
            format!(
                "one or more {}",
                crate::runtime_display::pluralize_noun_phrase_for_trigger(
                    self.filter.description().trim_start_matches("a ")
                )
            )
        } else {
            if self.filter.source {
                self.filter.description()
            } else {
                with_indefinite_article(&self.filter.description())
            }
        };
        format!("Whenever {player_text} {subject}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_display() {
        let trigger = PlayerSacrificesTrigger::new(PlayerFilter::Any, ObjectFilter::creature());
        assert!(trigger.display().contains("sacrifices"));
    }
}
