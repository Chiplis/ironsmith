// SPDX-License-Identifier: GPL-3.0-or-later
//! DigUntilAi for matching a card type and revealing the preceding cards.
use super::*;
use ironsmith::{Effect, PlayerFilter, Supertype};
use ironsmith_core::{ConsultTopOfLibraryEffect, ConsultTopOfLibraryStopRule, LibraryConsultMode};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Dig {
    Basic,
    Nonland,
    Type(CardType),
    ActiveCreature,
}

impl Dig {
    pub(super) fn inspect(effect: &Effect) -> Option<Self> {
        let x = effect.downcast_ref::<ConsultTopOfLibraryEffect>()?;
        if x.mode != LibraryConsultMode::Reveal
            || x.stop_rule != ConsultTopOfLibraryStopRule::FirstMatch
            || x.max_exposed.is_some()
        {
            return None;
        }
        let f = &x.filter;
        if !f.any_of.is_empty() || !f.subtypes.is_empty() || !f.excluded_subtypes.is_empty() {
            return None;
        }
        match (
            &x.player,
            f.card_types.as_slice(),
            f.supertypes.as_slice(),
            f.excluded_card_types.as_slice(),
        ) {
            (PlayerFilter::You, [CardType::Land], [Supertype::Basic], []) => Some(Self::Basic),
            (PlayerFilter::You, [], [], [CardType::Land]) => Some(Self::Nonland),
            (PlayerFilter::You, [kind], [], []) => Some(Self::Type(*kind)),
            (PlayerFilter::Active, [CardType::Creature], [], []) => Some(Self::ActiveCreature),
            _ => None,
        }
    }

    fn count(self, g: &GameState, p: PlayerId, memory: &Memory) -> Option<usize> {
        let list = memory.registered_deck.as_deref()?;
        Some(
            deck::remaining(g, p, list)
                .filter(|d| match self {
                    Self::Basic => d.card.is_land() && d.card.has_supertype(Supertype::Basic),
                    Self::Nonland => !d.card.is_land(),
                    Self::Type(kind) => d.card.has_card_type(kind),
                    Self::ActiveCreature => d.card.is_creature(),
                })
                .count()
                .min(g.players[p.index()].library.len()),
        )
    }

    pub(super) fn cast(
        self,
        g: &GameState,
        p: PlayerId,
        activated: bool,
        memory: &mut Memory,
    ) -> Option<bool> {
        if self == Self::ActiveCreature {
            return None;
        }
        // DigUntilAi asks for the preferred defender before testing
        // conditions, including on spells without a target.
        multiplayer::preferred(g, p, false, memory);
        let me = &g.players[p.index()];
        if me.library.is_empty() {
            return Some(false);
        }
        if self == Self::Basic && activated {
            if me.library.len() < 20 {
                return Some(false);
            }
            if g.turn.active_player != p
                && g.turn.step != Some(Step::End)
                && me.hand.iter().any(|&id| {
                    g.object(id)
                        .is_some_and(|o| o.is_land() && library::supplies_mana(o))
                })
            {
                return Some(false);
            }
        }
        // With no registration we cannot infer an empty result from
        // the hidden identities. Allow a nonempty library in that case.
        Some(self.count(g, p, memory) != Some(0))
    }

    pub(super) fn confirm(self, g: &GameState, p: PlayerId, memory: &Memory) -> Option<bool> {
        if self != Self::ActiveCreature {
            return None;
        }
        let creatures = self.count(g, p, memory)?;
        Some(
            creatures > 2
                || (creatures > 0
                    && !g.battlefield.iter().any(|&id| {
                        g.current_controller(id) == Some(p)
                            && g.current_has_card_type(id, CardType::Creature)
                    })),
        )
    }
}
