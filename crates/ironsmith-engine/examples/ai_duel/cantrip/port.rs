//! Optional bridge for the standalone search actor. Engine IDs remain here.
//! The encoder receives a seat and the offered alternatives, never a label.
use crate::{GameState, PlayerId, interaction::Lists};
use ironsmith::{ObjectId, decision::LegalAction, decisions::context::*, game_state::Target};
#[path = "menu.rs"]
mod menu;
pub use menu::{Item, Observation, Sequence};
pub type Hook = std::rc::Rc<
    dyn Fn(
        &GameState,
        &Lists,
        PlayerId,
        Option<ObjectId>,
        &[Item],
        usize,
        Option<Sequence<'_>>,
    ) -> usize,
>;
#[derive(Clone)]
pub struct Port {
    pub scratch: bool,
    pub tactical_costs: bool,
    pub observation: Option<std::rc::Rc<std::cell::Cell<Observation>>>,
    pub hook: Hook,
    pub full: bool,
    pub independent_combat: bool,
    pub expanded: [bool; 2],
    pub suspended: std::rc::Rc<dyn Fn() -> bool>,
    pub end: Option<(u32, [i32; 2])>,
    pub safe: Vec<LegalAction>,
}
impl Port {
    pub fn pick(
        &self,
        g: &GameState,
        l: &Lists,
        p: PlayerId,
        source: Option<ObjectId>,
        items: &[Item],
        base: usize,
    ) -> usize {
        if items.len() < 2 || base >= items.len() {
            return base;
        }
        let i = (self.hook)(g, l, p, source, items, base, None);
        if i < items.len() { i } else { base }
    }
    // Ask only for independent choices without replacement. A whole answer
    // must pass the same engine validation as the incumbent before it is used.
    fn many(
        &self,
        g: &GameState,
        l: &Lists,
        p: PlayerId,
        source: Option<ObjectId>,
        offered: Vec<Item>,
        base: Vec<Item>,
        min: usize,
        max: usize,
    ) -> Option<Vec<Item>> {
        let max = max.min(offered.len());
        if !self.full
            || !self.expanded[p.index()]
            || max > 32
            || min > max
            || !(min..=max).contains(&base.len())
            || offered
                .iter()
                .enumerate()
                .any(|(i, x)| offered[..i].contains(x))
            || base
                .iter()
                .enumerate()
                .any(|(i, x)| !offered.contains(x) || base[..i].contains(x))
        {
            return None;
        }
        let mut prior = vec![];
        while prior.len() < max {
            let mut options: Vec<_> = offered
                .iter()
                .copied()
                .filter(|x| !prior.contains(x))
                .collect();
            if prior.len() >= min {
                options.push(Item::Done)
            }
            let b = base
                .iter()
                .find_map(|x| options.iter().position(|i| i == x))
                .or_else(|| options.iter().position(|i| *i == Item::Done))
                .unwrap_or(0);
            let i = if options.len() <= 1 {
                b
            } else {
                (self.hook)(
                    g,
                    l,
                    p,
                    source,
                    &options,
                    b,
                    Some(Sequence {
                        offered: &offered,
                        prior: &prior,
                        min,
                        max,
                    }),
                )
            };
            let selected = *options.get(i)?;
            if selected == Item::Done {
                break;
            }
            prior.push(selected)
        }
        Some(prior)
    }
    pub fn priority(
        &self,
        g: &GameState,
        l: &Lists,
        c: &PriorityContext,
        base: &LegalAction,
    ) -> Option<LegalAction> {
        use LegalAction::*;
        let mut options = vec![];
        let mut items = vec![];
        for v in &self.safe {
            let item = match *v {
                SpecialAction(ironsmith::special_actions::SpecialAction::Suspend { card_id })
                    if self.scratch =>
                {
                    Item::CastVia(card_id, 248)
                }
                PassPriority => Item::Pass,
                PlayLand { land_id } => Item::Land(land_id),
                CastSpell {
                    spell_id,
                    from_zone: crate::Zone::Hand,
                    casting_method: ironsmith::CastingMethod::Normal,
                } => Item::Cast(spell_id),
                PlayLandBackFace { land_id } if self.full && self.expanded[c.player.index()] => {
                    Item::LandBack(land_id)
                }
                CastSpell {
                    spell_id,
                    ref casting_method,
                    from_zone,
                } if self.full
                    && self.expanded[c.player.index()]
                    && matches!(
                        from_zone,
                        crate::Zone::Hand
                            | crate::Zone::Graveyard
                            | crate::Zone::Exile
                            | crate::Zone::Command
                    ) =>
                {
                    use ironsmith::CastingMethod as C;
                    let way = match casting_method {
                        C::Normal => 0,
                        C::Alternative(i) if *i < 240 => 1 + *i as u8,
                        C::FaceDown => 241,
                        C::SplitOtherHalf => 242,
                        C::Fuse => 243,
                        C::GrantedFlashback => 244,
                        C::GrantedEscape { .. } => 245,
                        C::PlayFrom { .. } => 246,
                        C::AlternativePrice { .. } => 247,
                        _ => continue,
                    };
                    Item::CastVia(spell_id, way)
                }
                ActivateAbility {
                    source,
                    ability_index,
                } if self.expanded[c.player.index()]
                    && ability_index <= 254
                    && (self.scratch
                        || g.battlefield.contains(&source)
                        || (self.tactical_costs
                            && g.players[c.player.index()].hand.contains(&source))) =>
                {
                    Item::Activate(source, ability_index)
                }
                _ => continue,
            };
            if !items.contains(&item) {
                items.push(item);
                options.push(v)
            }
        }
        if self.scratch {
            assert_eq!(
                options.len(),
                self.safe.len(),
                "unsupported priority {:?}",
                self.safe
            );
        }
        let b = options.iter().position(|v| *v == base)?;
        let i = self.pick(g, l, c.player, None, &items, b);
        (i != b).then(|| options[i].clone())
    }
    pub fn targets(&self, g: &GameState, l: &Lists, c: &TargetsContext, old: &mut Vec<Target>) {
        if let [r] = c.requirements.as_slice()
            && (r.min_targets != 1 || r.max_targets != Some(1))
            && r.legal_target_sets.is_empty()
            && r.aggregate_constraint.is_none()
            && r.additional_target_budget == 0
            && let Some(items) = self.many(
                g,
                l,
                c.player,
                Some(c.source),
                r.legal_targets.iter().copied().map(Item::Target).collect(),
                old.iter().copied().map(Item::Target).collect(),
                r.min_targets,
                r.max_targets.unwrap_or(r.legal_targets.len()),
            )
        {
            let next: Vec<_> = items
                .into_iter()
                .filter_map(|i| {
                    if let Item::Target(t) = i {
                        Some(t)
                    } else {
                        None
                    }
                })
                .collect();
            if ironsmith::targeting::validate_flat_target_assignment(&c.requirements, &next) {
                *old = next;
            }
            return;
        }
        let ([r], [t]) = (c.requirements.as_slice(), old.as_mut_slice()) else {
            return;
        };
        if r.max_targets != Some(1) || r.min_targets != 1 {
            return;
        }
        let opts: Vec<_> = r
            .legal_targets
            .iter()
            .copied()
            .filter(|x| {
                ironsmith::targeting::validate_flat_target_assignment(&c.requirements, &[*x])
            })
            .map(Item::Target)
            .collect();
        if let Some(b) = opts.iter().position(|v| *v == Item::Target(*t)) {
            let i = self.pick(g, l, c.player, Some(c.source), &opts, b);
            if let Item::Target(v) = opts[i] {
                *t = v
            }
        }
    }
    pub fn cards(
        &self,
        g: &GameState,
        l: &Lists,
        c: &SelectObjectsContext,
        old: &mut Vec<ObjectId>,
    ) {
        if !c.private_search
            && c.private_gate.is_none()
            && c.alternatives.is_empty()
            && c.cost_payment.is_none()
            && c.aggregate_constraint.is_none()
            && c.relation_filter.is_none()
            && (c.max != Some(1) || c.min != 1)
            && let Some(items) = self.many(
                g,
                l,
                c.player,
                c.source,
                c.candidates
                    .iter()
                    .filter(|x| x.legal)
                    .map(|x| Item::Card(x.id))
                    .collect(),
                old.iter().copied().map(Item::Card).collect(),
                c.min,
                c.max.unwrap_or(c.candidates.len()),
            )
        {
            *old = items
                .into_iter()
                .filter_map(|i| {
                    if let Item::Card(id) = i {
                        Some(id)
                    } else {
                        None
                    }
                })
                .collect();
            return;
        }
        if c.private_search
            || (c.cost_payment.is_some()
                && (!self.tactical_costs
                    || c.private_gate.is_some()
                    || !c.alternatives.is_empty()
                    || !c
                        .candidates
                        .iter()
                        .filter(|x| x.legal)
                        .all(|x| g.battlefield.contains(&x.id))))
            || c.aggregate_constraint.is_some()
            || c.relation_filter.is_some()
            || c.max != Some(1)
            || c.min != 1
        {
            return;
        }
        let [id] = old.as_mut_slice() else { return };
        let opts: Vec<_> = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| Item::Card(x.id))
            .collect();
        if let Some(b) = opts.iter().position(|v| *v == Item::Card(*id)) {
            let i = self.pick(g, l, c.player, c.source, &opts, b);
            if let Item::Card(v) = opts[i] {
                *id = v
            }
        }
    }
    pub fn modes(&self, g: &GameState, l: &Lists, c: &SelectOptionsContext, old: &mut Vec<usize>) {
        if (c.max != 1 || c.min != 1)
            && !c.exile_face_down_choice
            && c.options
                .iter()
                .all(|x| x.index <= 254 && !x.repeatable && x.point_cost == 1)
            && let Some(items) = self.many(
                g,
                l,
                c.player,
                c.source,
                c.options
                    .iter()
                    .filter(|x| x.legal && x.max_count != Some(0))
                    .map(|x| Item::Mode(x.index))
                    .collect(),
                old.iter().copied().map(Item::Mode).collect(),
                c.min,
                c.max,
            )
        {
            *old = items
                .into_iter()
                .filter_map(|i| {
                    if let Item::Mode(id) = i {
                        Some(id)
                    } else {
                        None
                    }
                })
                .collect();
            return;
        }
        if c.max != 1 || c.min != 1 || c.options.iter().any(|o| o.index > 254) {
            return;
        }
        let [id] = old.as_mut_slice() else { return };
        let opts: Vec<_> = c
            .options
            .iter()
            .filter(|x| x.legal && x.max_count != Some(0))
            .map(|x| Item::Mode(x.index))
            .collect();
        if let Some(b) = opts.iter().position(|v| *v == Item::Mode(*id)) {
            let i = self.pick(g, l, c.player, c.source, &opts, b);
            if let Item::Mode(v) = opts[i] {
                *id = v
            }
        }
    }
    pub fn attacks(
        &self,
        g: &GameState,
        l: &Lists,
        c: &AttackersContext,
        old: Vec<ironsmith::decision::AttackerDeclaration>,
    ) -> Vec<ironsmith::decision::AttackerDeclaration> {
        if c.attacker_options.iter().any(|o| {
            o.valid_targets.len() != 1
                || !matches!(
                    o.valid_targets[0],
                    ironsmith::combat_state::AttackTarget::Player(_)
                )
        }) {
            return old;
        }
        if self.independent_combat && self.expanded[c.player.index()] {
            let offered: Vec<_> = c
                .attacker_options
                .iter()
                .map(|o| Item::Attack(o.creature, true))
                .collect();
            let mut prior = Vec::new();
            let mut next = vec![];
            for o in &c.attacker_options {
                let id = o.creature;
                let b = old.iter().any(|x| x.creature == id);
                if o.must_attack
                    || (self.hook)(
                        g,
                        l,
                        c.player,
                        None,
                        &[Item::Attack(id, false), Item::Attack(id, true)],
                        b as usize,
                        self.observation.as_ref().map(|_| Sequence {
                            offered: &offered,
                            prior: &prior,
                            min: 0,
                            max: offered.len(),
                        }),
                    ) == 1
                {
                    prior.push(Item::Attack(id, true));
                    next.push(ironsmith::decision::AttackerDeclaration {
                        creature: id,
                        target: o.valid_targets[0].clone(),
                    });
                }
            }
            // Only accept a new joint declaration after the native checker
            // handles cross-creature restrictions on a throwaway position.
            if next != old
                && ironsmith::game_loop::apply_attacker_declarations(
                    &mut g.clone(),
                    &mut ironsmith::combat_state::new_combat(),
                    &mut crate::TriggerQueue::new(),
                    &next,
                )
                .is_ok()
            {
                return next;
            }
            if self.scratch {
                assert_eq!(next, old, "invalid attack");
            }
            return old;
        }
        let mut plans = crate::plans::attacks(c, old);
        for o in &c.attacker_options {
            let id = o.creature;
            let has = |p: &Vec<ironsmith::decision::AttackerDeclaration>| {
                p.iter().any(|t| t.creature == id)
            };
            let b = has(&plans[0]);
            if plans.iter().all(|p| has(p) == b) {
                continue;
            }
            let i = self.pick(
                g,
                l,
                c.player,
                None,
                &[Item::Attack(id, false), Item::Attack(id, true)],
                b as usize,
            );
            plans.retain(|p| has(p) == (i == 1));
        }
        plans.remove(0)
    }
    pub fn blocks(
        &self,
        g: &GameState,
        l: &Lists,
        c: &BlockersContext,
        old: Vec<ironsmith::decision::BlockerDeclaration>,
    ) -> Vec<ironsmith::decision::BlockerDeclaration> {
        if self.independent_combat
            && self.expanded[c.player.index()]
            && let Some(combat) = &g.combat
            && !old
                .iter()
                .enumerate()
                .any(|(i, x)| old[..i].iter().any(|y| x.blocker == y.blocker))
        {
            // The kernel visits attackers first, then presents a separate
            // inclusion decision for each still available blocker.
            if self.observation.is_some() {
                let offered: Vec<_> = c
                    .blocker_options
                    .iter()
                    .flat_map(|o| {
                        o.valid_blockers
                            .iter()
                            .map(move |&(id, _)| Item::Block(id, Some(o.attacker)))
                    })
                    .collect();
                let mut prior = vec![];
                let mut next: Vec<ironsmith::decision::BlockerDeclaration> = vec![];
                for &choice in &offered {
                    let Item::Block(id, Some(attacker)) = choice else {
                        unreachable!()
                    };
                    if next.iter().any(|b| b.blocker == id) {
                        continue;
                    }
                    let min = if self.scratch {
                        c.blocker_options
                            .iter()
                            .find(|o| o.attacker == attacker)
                            .unwrap()
                            .min_blockers
                    } else {
                        0
                    };
                    let have = next.iter().filter(|b| b.blocking == attacker).count();
                    let left = offered.iter().skip_while(|&&x| x != choice).filter(|x| matches!(x,Item::Block(i,Some(a)) if *a==attacker && !next.iter().any(|b| b.blocker==*i))).count();
                    let strict = self.scratch;
                    if strict && have + left < min {
                        continue;
                    }
                    let base = old
                        .iter()
                        .any(|b| b.blocker == id && b.blocking == attacker);
                    let pick = if strict && have > 0 && have + left == min {
                        1
                    } else {
                        (self.hook)(
                            g,
                            l,
                            c.player,
                            None,
                            &[Item::Block(id, None), choice],
                            base as usize,
                            Some(Sequence {
                                offered: &offered,
                                prior: &prior,
                                min: 0,
                                max: offered.len(),
                            }),
                        )
                    };
                    if pick == 1 {
                        prior.push(choice);
                        next.push(ironsmith::decision::BlockerDeclaration {
                            blocker: id,
                            blocking: attacker,
                        });
                    }
                }
                return if next != old
                    && ironsmith::game_loop::apply_blocker_declarations(
                        &mut g.clone(),
                        &mut combat.clone(),
                        &mut crate::TriggerQueue::new(),
                        &next,
                        c.player,
                    )
                    .is_ok()
                {
                    next
                } else {
                    if self.scratch {
                        assert_eq!(next, old, "invalid block");
                    }
                    old
                };
            }
            let mut ids = vec![];
            for o in &c.blocker_options {
                for &(id, _) in &o.valid_blockers {
                    if !ids.contains(&id) {
                        ids.push(id)
                    }
                }
            }
            let mut next: Vec<ironsmith::decision::BlockerDeclaration> = vec![];
            for (i, &id) in ids.iter().enumerate() {
                let mut options = vec![Item::Block(id, None)];
                for o in &c.blocker_options {
                    if !o.valid_blockers.iter().any(|x| x.0 == id) {
                        continue;
                    }
                    let ready = next.iter().filter(|x| x.blocking == o.attacker).count();
                    let left = ids[i..]
                        .iter()
                        .filter(|x| o.valid_blockers.iter().any(|b| b.0 == **x))
                        .count();
                    if ready + left >= o.min_blockers {
                        options.push(Item::Block(id, Some(o.attacker)))
                    }
                }
                let base = old.iter().find(|x| x.blocker == id).map(|x| x.blocking);
                let b = options
                    .iter()
                    .position(|x| *x == Item::Block(id, base))
                    .unwrap_or(0);
                let chosen = self.pick(g, l, c.player, None, &options, b);
                if let Item::Block(_, Some(blocking)) = options[chosen] {
                    next.push(ironsmith::decision::BlockerDeclaration {
                        blocker: id,
                        blocking,
                    })
                }
            }
            if next != old
                && ironsmith::game_loop::apply_blocker_declarations(
                    &mut g.clone(),
                    &mut combat.clone(),
                    &mut crate::TriggerQueue::new(),
                    &next,
                    c.player,
                )
                .is_ok()
            {
                return next;
            }
            return old;
        }
        if c.blocker_options.iter().any(|o| o.min_blockers > 1) {
            return old;
        }
        let mut plans = crate::plans::blocks(c, old);
        let mut ids = vec![];
        for o in &c.blocker_options {
            for (id, _) in &o.valid_blockers {
                if !ids.contains(id) {
                    ids.push(*id)
                }
            }
        }
        for id in ids {
            let target = |p: &Vec<ironsmith::decision::BlockerDeclaration>| {
                p.iter().find(|t| t.blocker == id).map(|t| t.blocking)
            };
            let mut items = vec![];
            for plan in &plans {
                let v = target(plan);
                if !items.contains(&v) {
                    items.push(v)
                }
            }
            items.sort();
            let b = items.iter().position(|v| *v == target(&plans[0])).unwrap();
            let opts = items
                .iter()
                .map(|&v| Item::Block(id, v))
                .collect::<Vec<_>>();
            let i = self.pick(g, l, c.player, None, &opts, b);
            plans.retain(|p| target(p) == items[i]);
        }
        plans.remove(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn stop(
        _: &GameState,
        _: &Lists,
        _: PlayerId,
        _: Option<ObjectId>,
        choices: &[Item],
        _: usize,
        seq: Option<Sequence<'_>>,
    ) -> usize {
        let seq = seq.unwrap();
        assert!(choices.iter().all(|x| !seq.prior.contains(x)));
        assert_eq!(choices.contains(&Item::Done), seq.prior.len() >= seq.min);
        choices.len() - 1
    }
    #[test]
    fn compound_steps_do_not_repeat_or_stop_before_minimum() {
        let decks = [crate::deck(true), crate::deck(false)];
        let (g, l) = crate::deal_format(17, &decks, "legacy");
        let p = Port {
            scratch: false,
            tactical_costs: false,
            hook: std::rc::Rc::new(stop),
            full: true,
            independent_combat: false,
            observation: None,
            expanded: [true, false],
            suspended: std::rc::Rc::new(|| false),
            end: None,
            safe: vec![],
        };
        let modes = vec![Item::Mode(0), Item::Mode(1), Item::Mode(2)];
        let pick = |seat: usize, min, base| {
            p.many(
                &g,
                &l,
                g.players[seat].id,
                None,
                modes.clone(),
                base,
                min,
                3,
            )
        };
        assert_eq!(pick(0usize, 1, vec![modes[0]]), Some(vec![modes[2]]));
        assert_eq!(
            pick(0, 2, vec![modes[0], modes[1]]),
            Some(vec![modes[2], modes[1]])
        );
        assert_eq!(pick(0, 0, vec![modes[0]]), Some(vec![]));
        assert_eq!(pick(1, 0, vec![modes[0]]), None);
        assert_eq!(pick(0, 1, vec![modes[0], modes[0]]), None);
    }
}
