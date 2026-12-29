//! Target declarations are program-local. A slot is an index into both the
//! announcement requirements and the stack's assignments, NOT the flat target
//! list. An omitted or invalid target still has an assignment with an empty range.
use super::*;
use crate::effects::{ExchangeControlEffect, TargetReusePolicy};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Slot(usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Timing {
    Announcement,
    Reflexive,
}

/// Immutable declarations and effect bindings shared by a complete program.
/// The slot number is local to this program, including when the spell is copied.
pub struct TargetPlan {
    pub(crate) timing: Timing,
    // Unpopulated templates own the filters, bounds, chooser, tags and
    // distinct groups. Candidates are always evaluated against the live game.
    declarations: Vec<TargetRequirement>,
    bindings: Vec<Vec<Slot>>,
    distinct_from: Vec<Option<Slot>>,
    // The second filter may reference the first via power or mana value.
    // Keep the typed predicate, never a relaxed copy of the second filter.
    exchange: Option<ExchangeControlEffect>,
}

pub(crate) struct Instruction {
    plan: Arc<TargetPlan>,
    index: usize,
}

// A transformed, spliced or reordered program cannot inherit bindings from
// its old body. Check executable identity too (Effect.0 can be replaced).
pub fn for_effects(effects: &[Effect]) -> Option<&TargetPlan> {
    let plan = &effects.first()?.target_instruction()?.plan;
    (effects.len() == plan.bindings.len()
        && effects.iter().enumerate().all(|(index, e)| {
            e.target_instruction()
                .is_some_and(|i| index == i.index && Arc::ptr_eq(plan, &i.plan))
        }))
    .then_some(plan)
}

pub(crate) fn compile<'a>(
    effects: impl Iterator<Item = &'a mut Effect>,
    timing: Timing,
    choices: &[ChooseSpec],
) {
    let mut body: Vec<_> = effects.collect();
    let mut builder = Builder::default();
    let mut bindings: Vec<Vec<Slot>> = Vec::new();
    for effect in &body {
        let mut slots = Vec::new();
        if builder.visit(effect, &mut slots, false).is_none() {
            return;
        }
        if builder.relocate_second {
            for prior in bindings.iter_mut().flatten() {
                *prior = Slot(1);
            }
            builder.relocate_second = false;
        }
        bindings.push(slots);
    }
    if builder.declarations.is_empty() {
        return;
    }
    if timing == Timing::Reflexive && !builder.declarations.iter().map(|r| &r.spec).eq(choices) {
        return;
    }
    let plan = Arc::new(TargetPlan {
        timing,
        declarations: builder.declarations,
        bindings,
        distinct_from: builder.distinct_from,
        exchange: builder.exchange,
    });
    for (index, effect) in body.iter_mut().enumerate() {
        effect.bind_targets(Instruction {
            plan: plan.clone(),
            index,
        });
    }
}

#[derive(Default)]
struct Builder {
    relocate_second: bool,
    declarations: Vec<TargetRequirement>,
    pending: Vec<bool>,
    producers: std::collections::HashMap<crate::tag::TagKey, Slot>,
    distinct_from: Vec<Option<Slot>>,
    exchange: Option<ExchangeControlEffect>,
}

fn operation(mut e: &Effect) -> &Effect {
    while let Some(child) = e.transparent_child_effect() {
        if e.downcast_ref::<crate::effects::ExecuteWithSourceEffect>()
            .is_some()
        {
            break;
        }
        e = child;
    }
    e
}

// A count may introduce its own player target independently of the
// creature receiving the damage. Keep both roles in the same instruction.
pub(super) fn counted_player_target(value: &crate::effect::Value) -> Option<&PlayerFilter> {
    use crate::effect::Value;
    match value.unhinted() {
        Value::Count(filter) | Value::CountScaled(filter, _) => {
            match filter.controller.as_ref()? {
                PlayerFilter::Target(inner) => Some(inner.as_ref()),
                _ => None,
            }
        }
        Value::Add(a, b) => counted_player_target(a).or_else(|| counted_player_target(b)),
        Value::Scaled(inner, _) => counted_player_target(inner),
        _ => None,
    }
}

impl Builder {
    fn declare(&mut self, mut declaration: TargetRequirement, pending: bool) -> Slot {
        let prior = prior_relative_target_requirement(&declaration.spec, &self.declarations)
            .map(Slot)
            .or_else(|| {
                let ChooseSpec::Object(filter) = declaration.spec.base() else {
                    return None;
                };
                if !filter.other {
                    return None;
                }
                filter.tagged_constraints.iter().find_map(|constraint| {
                    (constraint.relation == crate::filter::TaggedOpbjectRelation::IsNotTaggedObject)
                        .then(|| self.producers.get(&constraint.tag).copied())
                        .flatten()
                })
            });
        self.distinct_from.push(prior);
        declaration.distinct_player_group =
            prior.map(|id| link_distinct_group(id.0, &mut self.declarations));
        let id = Slot(self.declarations.len());
        self.declarations.push(declaration);
        self.pending.push(pending);
        id
    }

    fn reference(&self, spec: &ChooseSpec) -> Option<Slot> {
        self.declarations
            .iter()
            .position(|d| d.spec == *spec)
            .map(Slot)
    }

    // Dynamic branches and per-player declarations still require the dynamic
    // planner. Decline the entire body if a role cannot be represented.
    fn visit(&mut self, effect: &Effect, slots: &mut Vec<Slot>, repeated: bool) -> Option<()> {
        let op = operation(effect);
        if effect.modal_effect_spec().is_some()
            || target_announcement_condition(effect).is_some()
            || counter_transfer_target_specs(effect).is_some()
        {
            return None;
        }
        if op
            .downcast_ref::<crate::effects::ReflexiveTriggerEffect>()
            .is_some()
        {
            return Some(());
        }
        if let Some(branch) = op.downcast_ref::<crate::effects::ConditionalEffect>() {
            if condition_is_fixed_by_cast_announcements(&branch.condition)
                || effect_tree_contains_modes(op)
            {
                return None;
            }
            for child in branch.if_true.iter().chain(&branch.if_false) {
                self.visit(child, slots, repeated)?;
            }
            return Some(());
        }
        if let Some(branch) = op.downcast_ref::<crate::effects::IfEffect>() {
            if branch.per_player_result {
                return None;
            }
            // A self-replacement can lower into two copies of one tagged
            // instruction. It still declares only one target at announcement.
            if let ([yes], [no]) = (branch.then.as_slice(), branch.else_.as_slice())
                && let Some(rewrite) = yes.downcast_ref::<crate::effects::LocalRewriteEffect>()
                && let Some(replaced) = rewrite.effect.downcast_ref::<crate::effects::TaggedEffect>()
                && let Some(original) = no.downcast_ref::<crate::effects::TaggedEffect>()
                && replaced.tag == original.tag
                && let Some(spec) = extract_target_spec(no)
                && extract_target_spec(&rewrite.effect).is_some_and(|other| other.spec == spec.spec)
            {
                return self.visit(no, slots, repeated);
            }
            for child in branch.then.iter().chain(&branch.else_) {
                self.visit(child, slots, repeated)?;
            }
            return Some(());
        }
        if let Some(optional) = op.downcast_ref::<crate::effects::MayEffect>() {
            for child in &optional.effects {
                self.visit(child, slots, repeated)?;
            }
            return Some(());
        }
        if let Some(each) = op.downcast_ref::<crate::effects::ForPlayersEffect>() {
            // Lowering can introduce a local alias for the same bound source
            // in each iteration. A genuinely new per-player target stays dynamic.
            for child in &each.effects {
                if let Some(profile) = extract_target_spec(child)
                    && profile.reuse_policy == TargetReusePolicy::SyntheticPrelude
                    && each
                        .effects
                        .iter()
                        .filter_map(|e| {
                            operation(e).downcast_ref::<crate::effects::ExecuteWithSourceEffect>()
                        })
                        .any(|action| action.source == *profile.spec)
                {
                    let source = self.reference(profile.spec)?;
                    if !slots.contains(&source) {
                        slots.push(source);
                    }
                } else {
                    self.visit(child, slots, true)?;
                }
            }
            return Some(());
        }
        if let Some(action) = op.downcast_ref::<crate::effects::ExecuteWithSourceEffect>() {
            if action.source.is_target() {
                let id = self.reference(&action.source)?;
                if !slots.contains(&id) {
                    slots.push(id);
                }
            }
            return self.visit(&action.effect, slots, repeated);
        }
        // The preceding declaration protects the first target. The redirect
        // declares the destination below and needs both slots at resolution.
        if let Some(redirect) = op.downcast_ref::<crate::effects::RedirectNextDamageToTargetEffect>()
            && let Some(protected) = &redirect.protected_target
            && protected.is_target()
            && redirect.destination_target.as_ref().is_some_and(ChooseSpec::is_target)
        {
            let id = self.reference(protected)?;
            if !slots.contains(&id) {
                slots.push(id);
            }
        }
        // A targeted duration depends on its own announced object.
        // Keep that slot alongside the object being exiled, including
        // when a now-illegal watcher projects to an empty assignment.
        if let Some(exile) = op.downcast_ref::<crate::effects::ExileUntilEffect>()
            && let Some(watcher) = exile.leave_watcher.as_ref().filter(|spec| spec.is_target())
        {
            let watcher = self.reference(watcher)?;
            if !slots.contains(&watcher) {
                slots.push(watcher);
            }
        }
        // The creature is the primary target. Its required defender
        // can be a separate player target from an earlier declaration.
        if let Some(attack) = op.downcast_ref::<crate::effects::MustAttackPlayerThisTurnEffect>()
            && attack.player.is_target()
        {
            let defender = self.reference(&attack.player)?;
            if !slots.contains(&defender) {
                slots.push(defender);
            }
        }
        if let Some(attach) = op.downcast_ref::<crate::effects::AttachObjectsEffect>()
            && attach.objects.is_target()
        {
            slots.push(self.reference(&attach.objects)?);
        }
        if let Some(exchange) = op.downcast_ref::<ExchangeControlEffect>() {
            if repeated
                || self.exchange.is_some()
                || !exchange.permanent1.is_target()
                || !exchange.permanent2.is_target()
            {
                return None;
            }
            let same = exchange.permanent1 == exchange.permanent2;
            let bounds = exchange_target_bounds(&exchange.permanent1);
            if same && bounds != (2, Some(2))
                || !same
                    && (bounds != (1, Some(1))
                        || exchange_target_bounds(&exchange.permanent2) != (1, Some(1)))
            {
                return None;
            }
            // An explicit prelude for endpoint two is a use of that slot.
            // Reorder the declarations and relocate its references at link time.
            if self.declarations.len() == 1
                && self.pending[0]
                && self.declarations[0].spec == exchange.permanent2
                && !same
            {
                let previous = self.declarations.pop()?;
                self.pending.pop();
                self.distinct_from.pop();
                self.declare(
                    TargetRequirement::single(exchange.permanent1.clone(), vec![], "target".into()),
                    false,
                );
                self.declare(previous, false);
                self.relocate_second = true;
            } else if self.declarations.is_empty() {
                self.declare(
                    TargetRequirement::range(
                        exchange.permanent1.clone(),
                        vec![],
                        "target".into(),
                        bounds.0,
                        bounds.1,
                    ),
                    false,
                );
                if !same {
                    self.declare(
                        TargetRequirement::single(
                            exchange.permanent2.clone(),
                            vec![],
                            "target".into(),
                        ),
                        false,
                    );
                }
            } else {
                return None;
            }
            slots.extend((0..self.declarations.len()).map(Slot));
            self.exchange = Some(exchange.clone());
            return Some(());
        }
        if let Some(sequence) = op.downcast_ref::<crate::effects::SequenceEffect>() {
            if !matches!(
                sequence.surface,
                ironsmith_core::SequenceSurface::SentenceLeadingThen
                    | ironsmith_core::SequenceSurface::CommaThen
            ) {
                return None;
            }
            for child in &sequence.effects {
                self.visit(child, slots, repeated)?;
            }
            return Some(());
        }
        let Some(p) = extract_target_spec(effect).filter(|p| requires_target_selection(p.spec))
        else {
            let mut has_child = false;
            op.visit_child_effects(&mut |_| has_child = true);
            return (!has_child).then_some(());
        };
        if self.exchange.is_some()
            || p.count_value.is_some()
            || p.distribution_value.is_some()
            || p.spec.count().is_dynamic_x()
            || target_spec_uses_chosen_creature_type(p.spec)
            || prior_shared_player_requirement(p.spec, &self.declarations).is_some()
        {
            return None;
        }
        let tags = target_announcement_tags(effect);
        if repeated {
            // A repeated producer must refer to an existing named binding.
            let id = self.reference(p.spec)?;
            if tags.is_empty() || self.declarations[id.0].announcement_tags != tags {
                return None;
            }
            if !slots.contains(&id) {
                slots.push(id);
            }
            return Some(());
        }
        // Lowering can hoist a conditional's target prelude into its
        // enclosing sequence. Reuse the still-pending slot without
        // consuming it until the actual instruction visits the target.
        if p.reuse_policy == TargetReusePolicy::SyntheticPrelude
            && let Some(&slot) = slots.iter().find(|slot| {
                self.pending[slot.0] && self.declarations[slot.0].spec == *p.spec
            })
        {
            for tag in target_producer_tags(effect).0 {
                self.producers.insert(tag, slot);
            }
            return Some(());
        }
        if p.reuse_policy != TargetReusePolicy::SyntheticPrelude
            && let Some(index) = self.declarations.iter().enumerate().position(|(i, d)| {
                (self.pending[i] || p.reuse_policy == TargetReusePolicy::ReuseCompatiblePrevious)
                    && target_spec_reuses_declared_target(p.spec, &d.spec)
            })
        {
            self.pending[index] = false;
            let id = Slot(index);
            for tag in target_producer_tags(effect).0 {
                self.producers.insert(tag, id);
            }
            if !slots.contains(&id) {
                slots.push(id);
            }
            return Some(());
        }
        let mut declaration = TargetRequirement::range(
            p.spec.clone(),
            vec![],
            p.description.into(),
            p.min_targets,
            p.max_targets,
        );
        declaration.chooser = p.chooser.cloned();
        declaration.announcement_tags = tags;
        declaration.source_attachment = is_source_attachment_target(effect);
        declaration.supports_additional_targets = effect.0.supports_additional_target_role(p.spec);
        let id = self.declare(
            declaration,
            p.reuse_policy == TargetReusePolicy::SyntheticPrelude,
        );
        for tag in target_producer_tags(effect).0 {
            self.producers.insert(tag, id);
        }
        slots.push(id);
        if let Some(damage) = op.downcast_ref::<crate::effects::DealDamageEffect>()
            && matches!(p.spec.base(), ChooseSpec::Object(_))
            && let Some(player) = counted_player_target(&damage.amount)
        {
            let spec = ChooseSpec::target(ChooseSpec::Player(player.clone()));
            let player_slot = self.reference(&spec).unwrap_or_else(|| {
                self.declare(TargetRequirement::single(
                    spec, vec![], format!("target {}", player.description()),
                ), false)
            });
            if !slots.contains(&player_slot) {
                slots.push(player_slot);
            }
        }
        Some(())
    }
}

impl TargetPlan {
    pub(super) fn distinct_from(&self, index: usize) -> Option<usize> {
        self.distinct_from.get(index)?.map(|id| id.0)
    }
    pub fn specs(&self) -> Vec<ChooseSpec> {
        self.declarations.iter().map(|r| r.spec.clone()).collect()
    }
    pub(crate) fn scope(
        &self,
        effect: &Effect,
        assignments: &[crate::game_state::TargetAssignment],
    ) -> Option<Vec<crate::game_state::TargetAssignment>> {
        let instruction = effect.target_instruction()?;
        if !std::ptr::eq(self, instruction.plan.as_ref())
            || self.declarations.len() != assignments.len()
        {
            return None;
        }
        Some(
            self.bindings[instruction.index]
                .iter()
                .map(|id| assignments[id.0].clone())
                .collect(),
        )
    }
    pub(crate) fn exchange(&self) -> Option<&ExchangeControlEffect> {
        self.exchange.as_ref()
    }
}

impl TargetPlan {
    pub(crate) fn requirements(
        &self,
        game: &GameState,
        caster: PlayerId,
        source: Option<ObjectId>,
        view: &crate::derived_view::DerivedGameView<'_>,
        references: Option<&crate::cost::prospective_references::CostReferenceBindings>,
    ) -> Vec<TargetRequirement> {
        let mut result = self.declarations.clone();
        for (index, r) in result.iter_mut().enumerate() {
            if index == 1 && self.exchange.is_some() {
                continue;
            }
            let spec = if self.distinct_from[index].is_some() {
                relax_relative_object_target_source_exclusion(&r.spec)
            } else {
                r.spec.clone()
            };
            // A delegated chooser's "they control" cannot be evaluated
            // before binding the chooser. For a single declaration collect
            // the legal choices from each eligible seat; announcement then
            // specializes it to the actual seat before accepting targets.
            let mut candidates = if let Some(chooser) = &r.chooser
                && r.max_targets == Some(1)
                && *chooser == PlayerFilter::Opponent
            {
                let mut targets = Vec::new();
                for player in delegated_target_chooser_candidates(game, caster, source, chooser, &[], view) {
                    let specialized = specialize_iterated_player_choose_spec(&spec, player);
                    for target in crate::targeting::compute_legal_targets_with_tagged_objects_with_view(
                        game, &specialized, caster, source, references, view,
                    ) {
                        if !targets.contains(&target) {
                            targets.push(target);
                        }
                    }
                }
                targets
            } else {
                crate::targeting::compute_legal_targets_with_tagged_objects_with_view(
                    game, &spec, caster, source, references, view,
                )
            };
            retain_targets_allowed_by_cast_target_restrictions(
                game,
                caster,
                source,
                &mut candidates,
            );
            if r.source_attachment
                && let Some(source) = source
            {
                candidates.retain(|target| {
                    let target = match target {
                        Target::Object(id) => crate::object::AttachmentTarget::Object(*id),
                        Target::Player(id) => crate::object::AttachmentTarget::Player(*id),
                    };
                    crate::effects::permanents::aura_enchant_restrictions_allow_target(
                        game, source, target,
                    )
                });
            }
            r.aggregate_constraint = crate::targeting::resolved_target_aggregate_constraint(
                game,
                &r.spec,
                caster,
                source,
                &candidates,
            );
            crate::targeting::retain_targets_admissible_under_aggregate(
                &mut candidates,
                r.aggregate_constraint.as_ref(),
            );
            r.legal_target_sets =
                crate::targeting::legal_target_sets_for_spec(game, &r.spec, &candidates);
            r.legal_targets = candidates;
        }
        if let Some(exchange) = &self.exchange {
            let entry = StackEntry::new(source.unwrap_or(ObjectId::from_raw(0)), caster);
            apply_exchange(game, &entry, exchange, &mut result, view);
        }
        result
    }

    pub(crate) fn can_select(
        &self,
        game: &GameState,
        caster: PlayerId,
        source: Option<ObjectId>,
        view: &crate::derived_view::DerivedGameView<'_>,
    ) -> bool {
        let requirements = self.requirements(game, caster, source, view, None);
        if !requirements.iter().all(|r| {
            crate::targeting::has_enough_legal_targets_for_spec(
                game,
                &r.spec,
                &r.legal_targets,
                r.min_targets,
            ) && r
                .aggregate_constraint
                .as_ref()
                .is_none_or(|c| c.supports_minimum(r.min_targets))
        }) {
            return false;
        }
        // Pair tables have already been projected onto both domains. A group
        // of distinct declarations additionally needs a matching, since two
        // nonempty candidate lists may both contain only the same object.
        fn assign<'a>(
            mut remaining: impl Iterator<Item = &'a TargetRequirement> + Clone,
            used: &mut Vec<Target>,
        ) -> bool {
            let Some(r) = remaining.next() else {
                return true;
            };
            r.legal_targets.iter().any(|candidate| {
                if used.contains(candidate) {
                    return false;
                }
                used.push(*candidate);
                let found = assign(remaining.clone(), used);
                used.pop();
                found
            })
        }
        requirements
            .iter()
            .filter_map(|r| r.distinct_player_group)
            .collect::<HashSet<_>>()
            .into_iter()
            .all(|group| {
                let required = requirements
                    .iter()
                    .filter(|r| r.distinct_player_group == Some(group))
                    .flat_map(|r| std::iter::repeat_n(r, r.min_targets));
                assign(required, &mut Vec::new())
            })
    }
}

pub(crate) fn apply_exchange(
    game: &GameState,
    entry: &StackEntry,
    exchange: &ExchangeControlEffect,
    requirements: &mut [TargetRequirement],
    view: &crate::derived_view::DerivedGameView<'_>,
) {
    match requirements {
        [r] if exchange.shared_type.is_some() => {
            r.legal_target_sets = exchange_type_groups(exchange, &r.legal_targets, view);
            r.legal_targets
                .retain(|t| r.legal_target_sets.iter().any(|group| group.contains(t)));
        }
        [first, second] => {
            let mut allowed_pairs = Vec::new();
            let mut seen = HashSet::new();
            second.legal_targets.clear();
            first.legal_targets.retain(|left| {
                let mut partners = exchange_partners(game, entry, exchange, *left, view);
                retain_targets_allowed_by_cast_target_restrictions(
                    game,
                    entry.controller,
                    Some(entry.object_id),
                    &mut partners,
                );
                for right in &partners {
                    allowed_pairs.push((*left, *right));
                    if seen.insert(*right) {
                        second.legal_targets.push(*right);
                    }
                }
                !partners.is_empty()
            });
            second.shared_player_group = Some(crate::decisions::context::SharedTargetPlayerGroup {
                group: 0,
                target_players: vec![],
                pair_constraint: Some(crate::decisions::context::TargetPairConstraint {
                    prior_requirement: 0,
                    allowed_pairs,
                }),
            });
        }
        _ => {}
    }
}
