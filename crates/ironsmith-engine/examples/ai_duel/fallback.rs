//! Deterministic answers for menus outside the learned heads. Use only native
//! candidates and constraints. Exhaustion is a pending choice, never a guess.
use ironsmith::{
    GameState, ObjectId,
    color::Color,
    decisions::context::*,
    game_state::Target,
    object::CounterType,
    targeting::{
        aggregate_object_set_value, aggregate_object_value, validate_flat_target_assignment,
    },
};
use std::collections::{BTreeMap, HashSet};

const BUDGET: usize = 16_384;

// Iterative combinations avoid recursion proportional to library size.
fn subsets<T: Copy, R>(
    pool: &[T],
    min: usize,
    max: usize,
    budget: &mut usize,
    mut visit: impl FnMut(&[T], &mut usize) -> Option<R>,
) -> Option<R> {
    for n in min..=max.min(pool.len()) {
        let mut indices: Vec<_> = (0..n).collect();
        let mut group = Vec::with_capacity(n);
        loop {
            *budget = budget.checked_sub(n.max(1))?;
            group.clear();
            group.extend(indices.iter().map(|&i| pool[i]));
            if let Some(answer) = visit(&group, budget) {
                return Some(answer);
            }
            let Some(i) = (0..n).rev().find(|&i| indices[i] < pool.len() - n + i) else {
                break;
            };
            indices[i] += 1;
            for j in i + 1..n {
                indices[j] = indices[j - 1] + 1;
            }
        }
    }
    None
}

pub fn targets(c: &TargetsContext) -> Option<Vec<Target>> {
    let req = &c.requirements;
    if req.len() > 64
        || req.iter().any(|r| {
            r.min_targets > r.legal_targets.len()
                || r.max_targets.is_some_and(|n| n < r.min_targets)
        })
    {
        return None;
    }
    fn assign(
        req: &[TargetRequirementContext],
        role: usize,
        out: &mut Vec<Target>,
        budget: &mut usize,
    ) -> Option<Vec<Target>> {
        let Some(r) = req.get(role) else {
            return Some(out.clone());
        };
        subsets(
            &r.legal_targets,
            r.min_targets,
            r.max_targets.unwrap_or(usize::MAX),
            budget,
            |group, budget| {
                let old = out.len();
                out.extend_from_slice(group);
                let answer = if validate_flat_target_assignment(&req[..=role], out) {
                    assign(req, role + 1, out, budget)
                } else {
                    None
                };
                out.truncate(old);
                answer
            },
        )
    }
    let mut budget = BUDGET;
    assign(req, 0, &mut vec![], &mut budget)
}

pub fn objects(g: &GameState, c: &SelectObjectsContext) -> Option<Vec<ObjectId>> {
    let mut seen = HashSet::new();
    let mut pool: Vec<_> = c
        .candidates
        .iter()
        .filter(|o| o.legal && seen.insert(o.id))
        .map(|o| o.id)
        .collect();
    let min = if c.allow_partial_completion { 0 } else { c.min };
    let max = c.max.unwrap_or(pool.len()).min(pool.len());
    if min > max {
        return None;
    }
    let bounds = if let Some(b) = &c.aggregate_constraint {
        let low = match &b.minimum {
            Some(v) => v.constant_integer()?,
            None => i64::MIN,
        };
        Some((b.metric, low, b.maximum.constant_integer()?))
    } else {
        None
    };
    let valid = |ids: &[ObjectId]| {
        (min..=max).contains(&ids.len())
            && c.selection_satisfies_alternatives(ids)
            && c.selection_satisfies_relation_filter(g, ids)
            && bounds.is_none_or(|(metric, lo, hi)| {
                (lo..=hi).contains(&i64::from(aggregate_object_set_value(
                    g,
                    ids.iter().copied(),
                    metric,
                )))
            })
    };
    if let Some(ids) = c.default_alternative_selection()
        && ids.iter().all(|id| seen.remove(id))
        && valid(&ids)
    {
        return Some(ids);
    }
    let first = &pool[..c.min.min(max)];
    if valid(first) {
        return Some(first.to_vec());
    }
    let mut budget = BUDGET;
    if let Some((metric, lo, _)) = bounds {
        pool.sort_by_key(|&id| {
            let v = i64::from(aggregate_object_value(g, id, metric));
            if lo == i64::MIN { v } else { -v }
        });
        for n in min..=max {
            budget = budget.checked_sub(n.max(1))?;
            if valid(&pool[..n]) {
                return Some(pool[..n].to_vec());
            }
        }
    }
    subsets(&pool, min, max, &mut budget, |ids, _| {
        valid(ids).then(|| ids.to_vec())
    })
}

// Keep a predecessor for each reachable point total. Only extend states from
// before the current option so a repetition limit cannot be reset mid-search.
pub fn options(c: &SelectOptionsContext) -> Option<Vec<usize>> {
    if c.min == 0 {
        return Some(vec![]);
    }
    if c.min > c.max {
        return None;
    }
    // Common bulk choices (e.g. ordering many unit-cost selections) are linear.
    let mut seen = HashSet::new();
    if c.options.iter().all(|o| !o.legal || o.point_cost <= 1) {
        if c.min > BUDGET {
            return None;
        }
        let mut answer = Vec::new();
        for o in c
            .options
            .iter()
            .filter(|o| o.legal && o.max_count != Some(0) && seen.insert(o.index))
        {
            let cap = if o.repeatable {
                o.max_count.unwrap_or(u32::MAX) as usize
            } else {
                1
            };
            answer.extend(std::iter::repeat_n(o.index, cap.min(c.min - answer.len())));
            if answer.len() == c.min {
                return Some(answer);
            }
        }
        return None;
    }
    let mut states = BTreeMap::from([(0usize, (0usize, 0usize, 0usize))]);
    let mut budget = BUDGET;
    for o in c
        .options
        .iter()
        .filter(|o| o.legal && o.max_count != Some(0) && seen.insert(o.index))
    {
        let cost = o.point_cost.max(1) as usize;
        let cap = if o.repeatable {
            o.max_count.unwrap_or(u32::MAX) as usize
        } else {
            1
        };
        let previous: Vec<_> = states.keys().rev().copied().collect();
        for base in previous {
            budget = budget.checked_sub(1)?;
            for n in 1..=cap.min((c.max - base) / cost) {
                budget = budget.checked_sub(1)?;
                let mut total = base + n * cost;
                states.entry(total).or_insert((base, o.index, n));
                if total >= c.min {
                    let mut answer = vec![];
                    while total > 0 {
                        let (parent, id, count) = states[&total];
                        answer.extend(std::iter::repeat_n(id, count));
                        total = parent;
                    }
                    answer.reverse();
                    return Some(answer);
                }
            }
        }
    }
    None
}

pub fn colors(c: &ColorsContext) -> Option<Vec<Color>> {
    let mut palette = vec![];
    for &color in c.available_colors.as_deref().unwrap_or(&Color::ALL) {
        if !palette.contains(&color) {
            palette.push(color)
        }
    }
    let n = c.count as usize;
    if n > BUDGET || (n > 0 && palette.is_empty()) {
        return None;
    }
    if c.same_color || !c.distinct_colors {
        palette.truncate(1)
    }
    Some(palette.into_iter().cycle().take(n).collect())
}

pub fn counters(c: &CountersContext) -> Option<Vec<(CounterType, u32)>> {
    let mut left = c.min_total;
    if left > c.max_total {
        return None;
    }
    let mut answer = vec![];
    for (kind, amount) in &c.available_counters {
        if left == 0 {
            break;
        }
        let n = left.min(u64::from(*amount));
        if n > 0 && !answer.iter().any(|(k, _)| k == kind) {
            answer.push((kind.clone(), n as u32));
            left -= n;
        }
    }
    (left == 0).then_some(answer)
}

pub fn distribute(c: &DistributeContext) -> Option<Vec<(Target, u32)>> {
    let count = u32::try_from(c.targets.len()).ok()?;
    let extra = c.total.checked_sub(c.min_per_target.checked_mul(count)?)?;
    if count == 0 && extra > 0 {
        return None;
    }
    let mut out = vec![];
    for (i, t) in c.targets.iter().enumerate() {
        let n = c.min_per_target + if i == 0 { extra } else { 0 };
        if n > 0 {
            out.push((t.target, n))
        }
    }
    Some(out)
}

// Combat legality depends on the whole declaration. Preview using the
// engine's read-only attack transaction and a private blocker state.
use ironsmith::{
    CombatState,
    decision::{AttackerDeclaration as Attack, BlockerDeclaration as Block},
};

pub fn attackers(
    g: &GameState,
    combat: &CombatState,
    c: &AttackersContext,
    plan: Vec<Attack>,
) -> Result<Vec<Attack>, String> {
    let legal = |p: &[Attack]| {
        ironsmith::game_loop::preview_required_attack_mana_cost(g, combat, p).is_ok()
    };
    if legal(&plan) {
        return Ok(plan);
    }
    for alternative in crate::plans::attacks(c, plan).into_iter().skip(1) {
        if legal(&alternative) {
            return Ok(alternative);
        }
    }
    let edges: Vec<_> = c
        .attacker_options
        .iter()
        .flat_map(|o| o.valid_targets.iter().map(move |t| (o.creature, t)))
        .collect();
    let mut budget = 512;
    subsets(&edges, 0, edges.len(), &mut budget, |group, _| {
        let p: Vec<_> = group
            .iter()
            .map(|&(creature, t)| Attack {
                creature,
                target: t.clone(),
            })
            .collect();
        legal(&p).then_some(p)
    })
    .ok_or_else(|| "AI decision pending (attackers)".into())
}

pub fn blockers(
    g: &GameState,
    combat: &CombatState,
    c: &BlockersContext,
    plan: Vec<Block>,
) -> Result<Vec<Block>, String> {
    let legal = |p: &[Block]| {
        let edges = p.iter().map(|b| (b.blocker, b.blocking)).collect();
        ironsmith::combat_state::declare_blockers(g, &mut combat.clone(), edges).is_ok()
    };
    if legal(&plan) {
        return Ok(plan);
    }
    let edges: Vec<_> = c
        .blocker_options
        .iter()
        .flat_map(|o| o.valid_blockers.iter().map(move |&(b, _)| (b, o.attacker)))
        .collect();
    let mut budget = 512;
    subsets(&edges, 0, edges.len(), &mut budget, |group, _| {
        let p: Vec<_> = group
            .iter()
            .map(|&(blocker, blocking)| Block { blocker, blocking })
            .collect();
        legal(&p).then_some(p)
    })
    .or_else(|| {
        // A requirement can force every eligible creature to block one
        // attacker. That assignment can occur far beyond the subset budget.
        // Always submit the whole candidate to the native legality check.
        c.blocker_options.iter().find_map(|o| {
            let mut seen = HashSet::new();
            let all: Vec<_> = o
                .valid_blockers
                .iter()
                .filter_map(|&(blocker, _)| {
                    seen.insert(blocker).then_some(Block {
                        blocker,
                        blocking: o.attacker,
                    })
                })
                .collect();
            (!all.is_empty() && legal(&all)).then_some(all)
        })
    })
    .ok_or_else(|| "AI decision pending (blockers)".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Agent, Seat};
    use ironsmith::{
        PlayerId, Zone,
        decision::{DecisionMaker, LegalAction},
        effect::ChoiceAggregateConstraint,
    };
    fn setup() -> (GameState, PlayerId, Agent<'static>) {
        (
            GameState::new(vec!["A".into(), "B".into()], 20),
            PlayerId::from_index(0),
            Agent::new([Seat::Teacher; 2], 42, true),
        )
    }

    #[test]
    fn weighted_repeatable_modes_skip_illegal_and_greedy_dead_ends() {
        let (g, a, mut agent) = setup();
        let mut menu = SelectOptionsContext::new(
            a,
            None,
            "modes",
            vec![
                SelectableOption::with_legality(55, "locked", false).with_point_cost(6),
                SelectableOption::new(4, "disabled")
                    .with_repeatability(true, Some(0))
                    .with_point_cost(6),
                SelectableOption::new(11, "dead end").with_point_cost(4),
                SelectableOption::new(17, "repeat")
                    .with_point_cost(3)
                    .with_repeatability(true, Some(2)),
            ],
            6,
            6,
        );
        assert_eq!(agent.decide_options(&g, &menu), [17, 17]);
        menu.min = 0;
        assert!(agent.decide_options(&g, &menu).is_empty());
        assert!(agent.ready().is_ok());
        menu.min = 9;
        menu.max = 9;
        assert!(agent.decide_options(&g, &menu).is_empty());
        assert!(agent.awaiting_choice());
    }

    #[test]
    fn exhaustive_small_option_menus_match_brute_force() {
        let (_, a, _) = setup();
        for x in 1..=5 {
            for y in 1..=5 {
                for limit in 1..=3 {
                    for min in 0..=19 {
                        for max in min..=min + 2 {
                            let menu = SelectOptionsContext::new(
                                a,
                                None,
                                "points",
                                vec![
                                    SelectableOption::new(2, "a").with_point_cost(x),
                                    SelectableOption::new(8, "b")
                                        .with_point_cost(y)
                                        .with_repeatability(true, Some(limit)),
                                ],
                                min,
                                max,
                            );
                            let expected = (0..=1).any(|i| {
                                (0..=limit)
                                    .any(|j| (min..=max).contains(&((x * i + y * j) as usize)))
                            });
                            let result = options(&menu);
                            assert_eq!(result.is_some(), expected);
                            if let Some(indices) = result {
                                let n = indices.iter().filter(|&&v| v == 2).count();
                                let m = indices.iter().filter(|&&v| v == 8).count();
                                assert!(n <= 1 && m <= limit as usize && n + m == indices.len());
                                assert!((min..=max).contains(&(n * x as usize + m * y as usize)));
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn targets_backtrack_across_distinct_roles_and_restrict_groups() {
        let (g, a, mut agent) = setup();
        let id = ObjectId::from_raw(123);
        let (p, q) = (Target::Player(a), Target::Player(PlayerId::from_index(1)));
        let mut first = TargetRequirementContext::single("one", vec![p, q]);
        first.distinct_player_group = Some(1);
        let mut second = first.clone();
        second.legal_targets = vec![p];
        let mut c = TargetsContext::new(a, id, "ability", vec![first, second]);
        agent.pending_instant[0] = Some(id);
        assert_eq!(agent.decide_targets(&g, &c), [q, p]);
        assert!(agent.pending_instant[0].is_none());
        let mut group = TargetRequirementContext::single("pair", vec![Target::Object(id), p, q]);
        group.min_targets = 2;
        group.max_targets = Some(2);
        group.legal_target_sets = vec![vec![p, q]];
        c.requirements = vec![group];
        assert_eq!(agent.decide_targets(&g, &c), [p, q]);
        c.requirements[0].min_targets = 0;
        assert_eq!(agent.decide_targets(&g, &c), []);
        assert!(agent.ready().is_ok() && agent.samples.is_empty());
        c.requirements[0].min_targets = usize::MAX;
        assert!(agent.decide_targets(&g, &c).is_empty());
        assert!(agent.awaiting_choice());
    }

    #[test]
    fn stale_instant_target_is_replaced_only_from_current_menu() {
        let (g, a, mut agent) = setup();
        let id = ObjectId::from_raw(123);
        agent.pending_instant[0] = Some(id);
        let c = TargetsContext::new(
            a,
            id,
            "new target",
            vec![TargetRequirementContext::single(
                "target",
                vec![Target::Player(a)],
            )],
        );
        assert_eq!(agent.decide_targets(&g, &c), [Target::Player(a)]);
        assert!(agent.ready().is_ok());
    }

    #[test]
    fn noncreature_choices_enforce_aggregate_alternatives_and_partial_search() {
        let (mut g, a, mut agent) = setup();
        let cards = crate::spell_deck(true);
        let [land, x, y] =
            [0, 21, 29].map(|i| g.create_object_from_definition(&cards[i], a, Zone::Battlefield));
        let mut c = SelectObjectsContext::new(
            a,
            None,
            "pay",
            [land, x, x, y]
                .map(|id| SelectableObject::new(id, "card"))
                .to_vec(),
            1,
            Some(2),
        );
        c.aggregate_constraint = Some(ChoiceAggregateConstraint::total_mana_value_at_least(3));
        let ids = agent.decide_objects(&g, &c);
        assert!(ids.contains(&x) && ids.contains(&y) && ids.len() == 2);
        c.aggregate_constraint = None;
        c.alternatives = vec![ObjectSelectionAlternative {
            description: "pair".into(),
            candidates: vec![land, y],
            min: 2,
            max: 2,
        }];
        assert_eq!(agent.decide_objects(&g, &c), [land, y]);
        assert!(!agent.events[0].contains_key("beam_payments"));
        c.alternatives.clear();
        c.allow_partial_completion = true;
        c.candidates.clear();
        assert!(agent.decide_objects(&g, &c).is_empty() && agent.ready().is_ok());
        c.allow_partial_completion = false;
        assert!(agent.decide_objects(&g, &c).is_empty() && agent.awaiting_choice());
    }

    #[test]
    fn restricted_colors_counters_and_distribution_respect_all_bounds() {
        use Color::*;
        use CounterType::{Charge, Loyalty};
        let (g, a, mut agent) = setup();
        let c = ColorsContext::restricted(a, None, 2, false, true, vec![Blue, Blue, Red]);
        assert_eq!(agent.decide_colors(&g, &c), [Blue, Red]);
        let same = ColorsContext::restricted(a, None, 3, true, false, vec![Red]);
        assert_eq!(agent.decide_colors(&g, &same), [Red; 3]);
        let c = CountersContext::new(
            a,
            None,
            Target::Player(a),
            "object",
            5,
            6,
            vec![(Charge, 2), (Loyalty, 4)],
        );
        assert_eq!(agent.decide_counters(&g, &c), [(Charge, 2), (Loyalty, 3)]);
        let pool = [0, 1].map(|i| DistributeTarget {
            target: Target::Player(PlayerId::from_index(i)),
            name: String::new(),
        });
        let mut d = DistributeContext::new(a, None, "divide", 5, pool.to_vec(), 2);
        assert_eq!(
            agent.decide_distribute(&g, &d),
            [(pool[0].target, 3), (pool[1].target, 2)]
        );
        assert!(agent.ready().is_ok());
        d.total = 3;
        assert!(agent.decide_distribute(&g, &d).is_empty() && agent.awaiting_choice());
    }

    #[test]
    fn name_filter_excludes_initial_choice_and_signals_exhaustion() {
        let (g, a, mut agent) = setup();
        let mut c = TextInputContext::new(a, None, "choose")
            .with_initial_value("Island")
            .require_known_value(true);
        c.allowed_names = Some(vec!["Island".into(), "Mountain".into()]);
        c.excluded_names = vec!["Island".into()];
        assert_eq!(agent.decide_text(&g, &c), "Mountain");
        c.excluded_names.push("Mountain".into());
        assert!(agent.decide_text(&g, &c).is_empty() && agent.awaiting_choice());
    }

    #[test]
    fn priority_never_retries_cancelled_or_unproven_actions() {
        use LegalAction::*;
        let (mut g, a, mut agent) = setup();
        let land_id = g.create_object_from_definition(&crate::spell_deck(true)[0], a, Zone::Hand);
        let land = PlayLand { land_id };
        let mut c = PriorityContext::new(&g, a, vec![land.clone(), PassPriority]).unwrap();
        c.payment_proven_actions = Some(vec![PassPriority]);
        assert_eq!(agent.decide_priority(&g, &c), PassPriority);
        c.payment_proven_actions = None;
        agent.on_action_cancelled(&g, "rollback");
        assert_eq!(agent.decide_priority(&g, &c), PassPriority);
        assert_eq!(agent.decide_priority(&g, &c), land);
        let menu = PriorityContext::new(&g, a, vec![ChoosePregameTeammate { player: a }]).unwrap();
        assert_eq!(agent.decide_priority(&g, &menu), menu.actions[0]);
        assert!(agent.ready().is_ok());
        let empty = PriorityContext::new(&g, a, vec![]).unwrap();
        agent.decide_priority(&g, &empty);
        assert!(agent.awaiting_choice());
    }

    #[test]
    fn invalid_joint_declarations_are_repaired_without_committing_them() {
        use ironsmith::combat_state::AttackTarget;
        let (mut g, a, _) = setup();
        let b = PlayerId::from_index(1);
        let id = g.create_object_from_definition(&crate::deck(true)[17], a, Zone::Battlefield);
        g.tap(id);
        let combat = CombatState::default();
        let attacks = AttackersContext::new(a, vec![]);
        let decl = Attack {
            creature: id,
            target: AttackTarget::Player(b),
        };
        assert!(
            attackers(&g, &combat, &attacks, vec![decl])
                .unwrap()
                .is_empty()
        );
        let blocks = BlockersContext::new(b, vec![]);
        assert!(
            blockers(
                &g,
                &combat,
                &blocks,
                vec![Block {
                    blocker: id,
                    blocking: id
                }]
            )
            .unwrap()
            .is_empty()
        );
        assert!(g.is_tapped(id) && combat.attackers.is_empty());
    }
    #[test]
    fn large_and_impossible_menus_have_bounded_answers() {
        let (_, a, _) = setup();
        let opts = (0..1000).map(|i| SelectableOption::new(i, "")).collect();
        let mut menu = SelectOptionsContext::new(a, None, "bulk", opts, 950, 950);
        assert_eq!(options(&menu).unwrap().len(), 950);
        menu.options = vec![
            SelectableOption::new(99, "repeat")
                .with_repeatability(true, None)
                .with_point_cost(2),
        ];
        menu.min = usize::MAX;
        menu.max = usize::MAX;
        assert!(options(&menu).is_none());
        let empty = ColorsContext::restricted(a, None, 1, false, false, vec![]);
        assert!(colors(&empty).is_none());
    }
    #[test]
    fn repeated_priority_is_bounded_and_normal_turns_reset_the_count() {
        let (g, a, mut agent) = setup();
        let menu = PriorityContext::new(&g, a, vec![LegalAction::PassPriority]).unwrap();
        for _ in 0..900 {
            agent.decide_priority(&g, &menu);
        }
        agent.next_turn();
        for _ in 0..900 {
            agent.decide_priority(&g, &menu);
        }
        assert!(agent.ready().is_ok());
        for _ in 0..200 {
            agent.decide_priority(&g, &menu);
        }
        assert!(agent.awaiting_choice());
    }

    #[test]
    fn defaults_preserve_order_bounds_and_optional_decisions() {
        let (g, a, mut agent) = setup();
        let ids = [ObjectId::from_raw(42), ObjectId::from_raw(9)];
        let items = ids.map(|id| (id, String::new())).to_vec();
        assert!(!agent.decide_boolean(&g, &BooleanContext::new(a, None, "may")));
        assert_eq!(
            agent.decide_number(&g, &NumberContext::new(a, None, 4, 8, "choose")),
            4
        );
        assert_eq!(
            agent.decide_order(&g, &OrderContext::new(a, None, "order", items.clone())),
            ids
        );
        assert!(
            agent
                .decide_partition(
                    &g,
                    &PartitionContext::new(a, None, "divide", items.clone(), "top", "bottom")
                )
                .is_empty()
        );
        let result = agent.decide_proliferate(
            &g,
            &ProliferateContext::new(a, None, items, vec![(a, "A".into())]),
        );
        assert!(result.permanents.is_empty() && result.players.is_empty());
        assert!(agent.ready().is_ok());
        agent.decide_number(&g, &NumberContext::new(a, None, 9, 8, "invalid"));
        assert!(agent.awaiting_choice());
    }

    #[test]
    fn all_eligible_blockers_can_be_required_beyond_the_subset_budget() {
        let (mut g, a, _) = setup();
        let b = PlayerId::from_index(1);
        let d=ironsmith_compiler_runtime::compile_to_runtime_definition("Compel","Mana cost: {G}\nType: Creature — Elf\nPower/Toughness: 0/1\nAll creatures able to block this creature do so.",false).unwrap();
        let id = g.create_object_from_definition(&d, a, Zone::Battlefield);
        let body = crate::curriculum::creature("Guard", (2, 2)).build();
        let ids: Vec<_> = (0..10)
            .map(|_| g.create_object_from_definition(&body, b, Zone::Battlefield))
            .collect();
        let mut combat = CombatState::default();
        combat.attackers.push(ironsmith::AttackerInfo {
            creature: id,
            target: ironsmith::AttackTarget::Player(b),
        });
        let ctx = BlockersContext::new(
            b,
            vec![BlockerOptionContext {
                attacker: id,
                attacker_name: String::new(),
                min_blockers: 1,
                valid_blockers: ids.iter().map(|&i| (i, String::new())).collect(),
            }],
        );
        let result = blockers(&g, &combat, &ctx, vec![]).unwrap();
        assert_eq!(result.len(), ids.len());
        assert!(
            ids.iter()
                .all(|b| result.iter().any(|x| x.blocker == *b && x.blocking == id))
        );
        assert!(combat.blockers.is_empty());
    }
}
