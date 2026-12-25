//! Search complete same-turn wins before scoring individual decisions.
//! Candidate features only propose lines. Only a terminal result from the
//! rules engine can select one.
use super::*;
use ironsmith::{AbilityKind, game_state::Target, resolution::ResolutionProgram};
use ironsmith_core::effect_capabilities::EffectKind as K;

fn damage(program: &ResolutionProgram) -> bool {
    fn deals(e: &ironsmith::Effect, depth: usize) -> bool {
        let e = crate::cards::instruction(e);
        if matches!(
            e.0.effect_kind(),
            K::DealDamageEffect | K::LoseLifeEffect | K::DealDamageEachEffect
        ) {
            return true;
        }
        let mut found = false;
        if depth < 8 {
            e.visit_child_effects(&mut |child| found |= deals(child, depth + 1));
        }
        found
    }
    program
        .segments
        .iter()
        .flat_map(|s| &s.default_effects)
        .any(|e| deals(e, 0))
}

fn payoff(g: &GameState, id: ObjectId) -> bool {
    !g.is_face_down(id)
        && g.object(id).is_some_and(|o| {
            o.abilities
                .iter()
                .any(|a| matches!(&a.kind,AbilityKind::Triggered(t) if damage(&t.effects)))
        })
}

fn unblocked(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    g.turn.active_player == p
        && g.turn.step == Some(Step::DeclareBlockers)
        && g.combat.as_ref().is_some_and(|c| {
            ironsmith::combat_state::is_attacking(c, id)
                && !ironsmith::combat_state::is_blocked(c, id)
        })
}

fn pump(g: &GameState, p: PlayerId, program: &ResolutionProgram) -> bool {
    g.turn.step == Some(Step::DeclareBlockers)
        && g.turn.active_player == p
        && program
            .segments
            .iter()
            .flat_map(|s| &s.default_effects)
            .any(|e| {
                matches!(
                    crate::cards::instruction(e).0.effect_kind(),
                    K::ModifyPowerToughnessEffect
                        | K::ModifyPowerToughnessAllEffect
                        | K::ApplyContinuousEffect
                        | K::PutCountersEffect
                )
            })
}

fn reach(g: &GameState, p: PlayerId, item: Item) -> bool {
    match item {
        Item::Activate(id, i) if !g.is_face_down(id) => {
            let Some(AbilityKind::Activated(a)) = g
                .object(id)
                .and_then(|o| o.abilities.get(i))
                .map(|a| &a.kind)
            else {
                return false;
            };
            damage(&a.effects)
                || pump(g, p, &a.effects)
                || (a
                    .mana_cost
                    .costs()
                    .iter()
                    .any(|c| c.sacrifice_filter().is_some())
                    && g.battlefield.iter().any(|&x| {
                        g.object(x).is_some_and(|o| g.controller_of(o) == p) && payoff(g, x)
                    }))
        }
        Item::Cast(id) | Item::CastVia(id, _)
            if g.players[p.index()].hand.contains(&id)
                || g.players[p.index()].graveyard.contains(&id) =>
        {
            g.object(id)
                .and_then(|o| o.spell_effect.as_ref())
                .is_some_and(|e| damage(e) || pump(g, p, e))
        }
        _ => false,
    }
}

pub(super) struct Plan {
    first: Item,
    phase: ironsmith::game_state::Phase,
    path: Vec<Pick>,
}

impl Plan {
    pub(super) fn active(&self, g: &GameState) -> bool {
        self.phase == g.turn.phase && self.path.len() < 64
    }

    pub(super) fn choose(
        &mut self,
        g: &GameState,
        p: PlayerId,
        source: Option<ObjectId>,
        items: &[Item],
        base: usize,
    ) -> usize {
        let pick = if matches!(self.first, Item::Attack(..)) {
            items
                .iter()
                .position(|x| matches!(x, Item::Attack(_, true) | Item::Pass))
        } else if let Some(pass) = items.iter().position(|x| *x == Item::Pass) {
            // Let life loss resolve before spending another permanent.
            if !g.stack.is_empty() {
                Some(pass)
            } else {
                items
                    .iter()
                    .position(|x| *x == self.first)
                    .or_else(|| items.iter().position(|&x| reach(g, p, x)))
                    .or(Some(pass))
            }
        } else if matches!(items[base], Item::Card(_))
            && items
                .iter()
                .all(|x| matches!(x,Item::Card(id) if g.battlefield.contains(id)))
        {
            // Consume expendable material first. A death trigger can see
            // its own death. Keep the repeatable outlet until the end.
            items
                .iter()
                .enumerate()
                .min_by_key(|(_, x)| {
                    let Item::Card(id) = **x else { unreachable!() };
                    (
                        matches!(self.first,Item::Activate(src,_) if src==id),
                        payoff(g, id),
                        g.calculated_power(id).unwrap_or(0),
                    )
                })
                .map(|(i, _)| i)
        } else {
            items
                .iter()
                .position(|x| matches!(x,Item::Target(Target::Player(w)) if *w!=p))
                .or_else(|| {
                    items.iter().position(
                        |x| matches!(x,Item::Target(Target::Object(id)) if unblocked(g,p,*id)),
                    )
                })
        }
        .unwrap_or(base);
        self.path.push((
            Menu {
                actor: p,
                source,
                stack_card: strategy::stack_card(g, source),
                items: items.to_vec(),
                base,
                view: fingerprint(g, p),
            },
            pick,
        ));
        pick
    }
}

impl Root {
    pub(super) fn finish(&self, g: &GameState, m: &Menu, stats: &mut Stats) -> Option<usize> {
        if let Some((expected, i)) = stats.finish.pop_front() {
            if expected == *m {
                return Some(i);
            }
            stats.finish.clear();
        }
        if !self.prefix.is_empty() || stats.attempts >= 48 {
            return None;
        }
        let life = g.players[self.actor.index() ^ 1].life;
        let mut options = Vec::new();
        match &self.window {
            Window::Attack(ctx) if matches!(m.items[m.base], Item::Attack(..)) => {
                if ace::attacks_for_lethal(g, self.actor, ctx, 0, |_| true) {
                    options.push(
                        m.items
                            .iter()
                            .position(|x| matches!(x, Item::Attack(_, true)))?,
                    );
                }
            }
            Window::Priority(_)
                if (g.stack.is_empty()
                    || g.stack.last().is_some_and(|s| s.controller != self.actor))
                    && (life <= 12
                        || g.turn.step == Some(Step::DeclareBlockers)
                        || g.battlefield.len() as i64 >= i64::from(life)) =>
            {
                for (i, &item) in m.items.iter().enumerate() {
                    if reach(g, self.actor, item) {
                        options.push(i);
                    }
                    if options.len() >= 2 {
                        break;
                    }
                }
            }
            _ => {}
        }
        if options.is_empty() {
            return None;
        }
        stats.attempts += 1;
        let defs = self
            .policy
            .defs
            .iter()
            .map(|(k, v)| (k.as_str(), v))
            .collect();
        let rates = self.opposing_rates();
        let evidence = coach::Evidence::at(&self.duel.game, &self.agent.lists, self.actor.index());
        let _settings = crate::planner::AnalysisSettings::enter();
        for i in options {
            let mut rng = Rng(m.view ^ 0xb6af_5dfd_ce31_5744);
            let mut accepted = None;
            for _ in 0..2 {
                let salt = rng.next();
                let mut sample = coach::sample_visible(
                    &self.duel.game,
                    &self.agent.lists,
                    &defs,
                    self.actor.index(),
                    Rng(salt),
                    1.,
                    rates.as_ref(),
                    true,
                    Some(&evidence),
                )
                .ok()?;
                sample.set_random_seed(salt ^ 0x7fc8_41aa_457a_b113);
                let plan = Rc::new(RefCell::new(Plan {
                    first: m.items[i],
                    phase: g.turn.phase,
                    path: vec![],
                }));
                stats.trials += 1;
                let result = self.playout(&sample, &[(m.clone(), i)], 0, true, Some(plan.clone()));
                if !result.is_some_and(|r| r.won_this_turn) {
                    break;
                }
                let path = std::mem::take(&mut plan.borrow_mut().path);
                if let Some(previous) = accepted.take() {
                    if path == previous {
                        stats.wins_found += 1;
                        stats.finish.extend(path);
                        return Some(i);
                    }
                } else {
                    accepted = Some(path);
                }
            }
        }
        None
    }
}
