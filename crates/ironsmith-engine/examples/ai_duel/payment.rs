//! A rejected announcement returns the original object to priority. Remember
//! its exact route, including casting method, rather than guessing from a name.
use ironsmith::{PlayerId, decision::LegalAction};

// Physical identity survives a cast/bounce cycle. Restrict only repeated
// announcements with matching observable coarse state during this turn.
#[derive(Clone, PartialEq)]
struct Position {
    actor: PlayerId,
    physical: ironsmith::ObjectId,
    completions: usize,
    battlefield: usize,
    stack: usize,
    seats: [(i32, usize, usize, usize); 2],
}
impl Position {
    fn new(g: &ironsmith::GameState, p: PlayerId, a: &LegalAction) -> Option<Self> {
        let id = match a {
            LegalAction::CastSpell { spell_id, .. } => *spell_id,
            LegalAction::ActivateAbility { source, .. } => *source,
            LegalAction::PlayLand { land_id } | LegalAction::PlayLandBackFace { land_id } => {
                *land_id
            }
            _ => return None,
        };
        Some(Self {
            actor: p,
            physical: g.object(id)?.stable_id.object_id(),
            completions: g.completed_dungeons(p).len(),
            battlefield: g.battlefield.len(),
            stack: g.stack.len(),
            seats: [0, 1].map(|i| {
                let pl = &g.players[i];
                (pl.life, pl.hand.len(), pl.library.len(), pl.graveyard.len())
            }),
        })
    }
}

#[derive(Default, Clone)]
pub struct Payments {
    visits: Vec<Position>,
    optional: Vec<(PlayerId, usize, [(i32, usize, usize, usize); 2])>,
    pub cycle_breaks: usize,
    // Only the runner sees these identifiers. They never enter the model.
    pub last_confirmation: Option<(u32, PlayerId, u64, u64)>,
    pub declined_plans: Vec<(u32, PlayerId, u64, u64)>,
    current: Option<(PlayerId, LegalAction)>,
    // A cast which resolves or goes on the stack gets a new object id.
    // Thus a second offer of the same route can be matched after rollback.
    failed: Vec<(PlayerId, LegalAction, Option<Vec<usize>>)>,
    first_menu: Option<Vec<usize>>,
    retry: Option<Vec<usize>>,
    pub rejected: usize,
    pub retried: usize,
    pub recovered: usize,
    pub command_casts: usize,
}
impl Payments {
    pub fn reset(&mut self) {
        self.last_confirmation = None;
        self.visits.clear();
        self.optional.clear();
        self.failed.clear();
        self.current = None;
        self.first_menu = None;
        self.retry = None;
    }

    // Copies can have fresh identities at every resolution. Only consult
    // this guard after an unusually long sequence of priority windows.
    pub fn decline_loop(&mut self, g: &ironsmith::GameState, p: PlayerId) -> bool {
        let key = (
            p,
            g.battlefield.len(),
            [0, 1].map(|i| {
                let pl = &g.players[i];
                (pl.life, pl.hand.len(), pl.library.len(), pl.graveyard.len())
            }),
        );
        if self.optional.iter().filter(|v| **v == key).count() >= 8 {
            self.cycle_breaks += 1;
            return true;
        }
        self.optional.push(key);
        false
    }
    #[cfg(test)]
    pub fn repeated(&mut self, g: &ironsmith::GameState, p: PlayerId, a: &LegalAction) -> bool {
        self.repeated_with_progress(g, p, a, false)
    }
    pub fn repeated_with_progress(
        &mut self,
        g: &ironsmith::GameState,
        p: PlayerId,
        a: &LegalAction,
        venture: bool,
    ) -> bool {
        let Some(position) = Position::new(g, p, a) else {
            return false;
        };
        // A free spell can also add tokens on each bounce, defeating a check
        // based solely on board size. Bound plays per physical card per turn.
        let mut same = self
            .visits
            .iter()
            .rev()
            .filter(|v| v.physical == position.physical && v.actor == p);
        let visits = same.clone().count();
        // Extend the budget only for real dungeon completions and net life
        // loss within the last eight attempts. Keep both hard stops.
        let opponent = p.index() ^ 1;
        let progressing = visits >= 16
            && visits < 128
            && venture
            && crate::venture::free(g, p, a)
            && same.nth(7).is_some_and(|old| {
                old.completions < position.completions
                    && old.seats[opponent].0 > position.seats[opponent].0
            });
        if self.visits.iter().filter(|v| **v == position).count() >= 4
            || (visits >= 16 && !progressing)
        {
            self.cycle_breaks += 1;
            return true;
        }
        self.visits.push(position);
        false
    }
    pub fn exhausted(&self, p: PlayerId) -> Vec<LegalAction> {
        self.failed
            .iter()
            .filter(|(seat, _, answer)| *seat == p && answer.is_none())
            .map(|(_, a, _)| a.clone())
            .collect()
    }

    pub fn begin(&mut self, p: PlayerId, a: &LegalAction) {
        self.current = None;
        self.first_menu = None;
        self.retry = None;
        if !matches!(a, LegalAction::CastSpell { .. }) {
            return;
        }
        self.current = Some((p, a.clone()));
        if let Some((_, _, answer)) = self
            .failed
            .iter_mut()
            .find(|(seat, old, _)| *seat == p && old == a)
        {
            self.retry = answer.take();
            self.retried += 1;
        }
    }

    pub fn alternative(
        &mut self,
        p: PlayerId,
        first: &[usize],
        other: &[usize],
    ) -> Option<Vec<usize>> {
        if !self.current.as_ref().is_some_and(|(seat, _)| *seat == p) || self.first_menu.is_some() {
            return None;
        }
        if let Some(previous) = self.retry.take() {
            let answer = if previous == first { other } else { first };
            self.first_menu = Some(answer.to_vec());
            return Some(answer.to_vec());
        }
        None
    }

    pub fn remember(&mut self, p: PlayerId, a: &[usize]) {
        if self.current.as_ref().is_some_and(|(seat, _)| *seat == p) && self.first_menu.is_none() {
            self.first_menu = Some(a.to_vec())
        }
    }

    pub fn announcing(&self, p: PlayerId) -> bool {
        self.current.as_ref().is_some_and(|(actor, _)| *actor == p)
    }

    pub fn check_rollback(&mut self, g: &ironsmith::GameState) {
        if let Some((
            p,
            LegalAction::CastSpell {
                spell_id,
                from_zone,
                ..
            },
        )) = &self.current
            && g.object(*spell_id).is_some_and(|o| o.zone == *from_zone)
        {
            self.reject(*p);
        }
    }
    pub fn reject(&mut self, p: PlayerId) {
        self.rejected += 1;
        let Some((actor, a)) = self.current.take() else {
            return;
        };
        if actor != p {
            return;
        }
        if let Some((_, _, menu)) = self
            .failed
            .iter_mut()
            .find(|(seat, old, _)| *seat == p && old == &a)
        {
            *menu = None;
        } else {
            self.failed.push((p, a, self.first_menu.take()))
        }
    }

    pub fn funded(&mut self, p: PlayerId) {
        if let Some((actor, a)) = &self.current
            && *actor == p
        {
            if self
                .failed
                .iter()
                .any(|(seat, old, _)| *seat == p && old == a)
            {
                self.recovered += 1
            }
            if matches!(
                a,
                LegalAction::CastSpell {
                    from_zone: ironsmith::Zone::Command,
                    ..
                }
            ) {
                self.command_casts += 1
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ironsmith::{CastingMethod, GameState, Zone};

    #[test]
    fn rejected_cast_has_only_one_distinct_retry_per_turn() {
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let p = PlayerId::from_index(0);
        let id = g.create_object_from_definition(crate::deck(true).last().unwrap(), p, Zone::Hand);
        let cast = LegalAction::CastSpell {
            spell_id: id,
            from_zone: Zone::Hand,
            casting_method: CastingMethod::Normal,
        };
        let mut m = Payments::default();
        m.begin(p, &cast);
        m.remember(p, &[7]);
        m.check_rollback(&g);
        assert!(m.exhausted(p).is_empty());
        m.begin(p, &cast);
        assert_eq!(m.alternative(p, &[7], &[9]), Some(vec![9]));
        assert_eq!(m.alternative(p, &[7], &[9]), None);
        m.reject(p);
        assert_eq!(m.exhausted(p), [cast.clone()]);
        assert!(m.exhausted(PlayerId::from_index(1)).is_empty());
        assert_eq!((m.rejected, m.retried), (2, 1));
        m.reset();
        assert!(m.exhausted(p).is_empty());
        for _ in 0..4 {
            assert!(!m.repeated(&g, p, &cast));
        }
        assert!(m.repeated(&g, p, &cast));
        g.players[0].life -= 1;
        assert!(!m.repeated(&g, p, &cast));
        m.reset();
        assert!(!m.repeated(&g, p, &cast));
    }

    #[test]
    fn complete_command_decks_start_with_public_leaders() {
        let card = crate::deck(true).pop().unwrap();
        let decks = [vec![card.clone(); 100], vec![card; 100]];
        for (fmt, life, threshold) in [("commander", 40, 21), ("paupercommander", 30, 16)] {
            let (g, lists) = crate::deal_format(15, &decks, fmt);
            assert_eq!(g.commander_damage_loss_threshold(), threshold);
            assert_eq!(g.command_zone.len(), 2);
            for (i, p) in g.players.iter().enumerate() {
                assert_eq!(
                    (p.life, p.library.len(), p.hand.len(), p.commanders.len()),
                    (life, 92, 7, 1)
                );
                assert_eq!(lists.starting()[i].values().sum::<usize>(), 100);
            }
        }
    }
}

#[cfg(test)]
mod regression {
    use super::*;
    use ironsmith::{
        CastingMethod, GameState, Zone,
        decision::DecisionMaker,
        decisions::context::{TargetRequirementContext, TargetsContext},
    };
    #[test]
    fn repeated_returns_to_hand_keep_the_same_physical_identity() {
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let p = PlayerId::from_index(0);
        let mut id =
            g.create_object_from_definition(crate::deck(true).last().unwrap(), p, Zone::Hand);
        let mut m = Payments::default();
        for n in 0..5 {
            let action = LegalAction::CastSpell {
                spell_id: id,
                from_zone: Zone::Hand,
                casting_method: CastingMethod::Normal,
            };
            assert_eq!(m.repeated(&g, p, &action), n == 4);
            let permanent = g.move_object_by_game_rule(id, Zone::Battlefield).unwrap();
            let returned = g.move_object_by_game_rule(permanent, Zone::Hand).unwrap();
            assert_ne!(id, returned);
            id = returned;
        }
        assert_eq!(m.cycle_breaks, 1);
    }

    #[test]
    fn extra_land_plays_cannot_loop_a_bouncing_land() {
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let p = PlayerId::from_index(0);
        let mut land = g.create_object_from_definition(&crate::deck(true)[0], p, Zone::Hand);
        let mut m = Payments::default();
        for n in 0..5 {
            assert_eq!(
                m.repeated(&g, p, &LegalAction::PlayLand { land_id: land }),
                n == 4
            );
            let permanent = g.move_object_by_game_rule(land, Zone::Battlefield).unwrap();
            land = g.move_object_by_game_rule(permanent, Zone::Hand).unwrap();
        }
        m.reset();
        assert!(!m.repeated(&g, p, &LegalAction::PlayLand { land_id: land }));
    }

    #[test]
    fn changing_board_does_not_hide_a_recast_loop() {
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let p = PlayerId::from_index(0);
        let card = crate::deck(true).pop().unwrap();
        let id = g.create_object_from_definition(&card, p, Zone::Hand);
        let action = LegalAction::CastSpell {
            spell_id: id,
            from_zone: Zone::Hand,
            casting_method: CastingMethod::Normal,
        };
        let mut m = Payments::default();
        for i in 0..17 {
            assert_eq!(m.repeated(&g, p, &action), i == 16);
            g.create_object_from_definition(&card, p, Zone::Battlefield);
        }
        m.reset();
        assert!(!m.repeated(&g, p, &action));
    }

    #[test]
    fn optional_copy_fence_preserves_life_changing_loops() {
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let p = PlayerId::from_index(0);
        let mut m = Payments::default();
        for _ in 0..8 {
            assert!(!m.decline_loop(&g, p));
        }
        assert!(m.decline_loop(&g, p));
        assert!(!m.decline_loop(&g, PlayerId::from_index(1)));
        g.players[1].life -= 1;
        assert!(!m.decline_loop(&g, p));
        g.players[1].life += 1;
        m.reset();
        assert!(!m.decline_loop(&g, p));
    }

    #[test]
    fn disabled_assist_menu_is_rejected_only_inside_an_announcement() {
        use ironsmith::decisions::context::{SelectOptionsContext, SelectableOption};
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let p = PlayerId::from_index(0);
        let id = g.create_object_from_definition(crate::deck(true).last().unwrap(), p, Zone::Hand);
        let action = LegalAction::CastSpell {
            spell_id: id,
            from_zone: Zone::Hand,
            casting_method: CastingMethod::Normal,
        };
        let ctx = SelectOptionsContext::new(
            p,
            Some(id),
            "assist",
            vec![SelectableOption::with_legality(0, "assist", false)],
            1,
            1,
        );
        let mut ai = crate::Agent::new([crate::Seat::Teacher; 2], 1, false);
        ai.payments.begin(p, &action);
        assert!(ai.decide_options(&g, &ctx).is_empty());
        assert!(!ai.awaiting_choice());
        assert_eq!(ai.payments.exhausted(p), [action]);
        assert!(ai.decide_options(&g, &ctx).is_empty());
        assert!(ai.awaiting_choice());
    }

    #[test]
    fn impossible_announcement_yields_to_engine_rollback() {
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let p = PlayerId::from_index(0);
        let id = g.create_object_from_definition(crate::deck(true).last().unwrap(), p, Zone::Hand);
        let action = LegalAction::CastSpell {
            spell_id: id,
            from_zone: Zone::Hand,
            casting_method: CastingMethod::Normal,
        };
        let ctx = TargetsContext::new(
            p,
            id,
            "return",
            vec![TargetRequirementContext::single("mandatory", vec![])],
        );
        let mut ai = crate::Agent::new([crate::Seat::Teacher; 2], 1, false);
        ai.payments.begin(p, &action);
        assert!(ai.decide_targets(&g, &ctx).is_empty());
        assert!(!ai.awaiting_choice());
        assert_eq!(ai.payments.exhausted(p), [action]);
        assert!(ai.decide_targets(&g, &ctx).is_empty());
        assert!(ai.awaiting_choice());
    }
}
