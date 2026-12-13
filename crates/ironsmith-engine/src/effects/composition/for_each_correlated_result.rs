//! Two-phase per-object production with correlated result consumption.

use std::collections::HashSet;

use crate::effect::{Effect, EffectOutcome};
use crate::effects::{CompletedEffectOutputs, EffectExecutor, ExecutionContext, ExecutionError};
use crate::filter::ObjectFilterExt as _;
use crate::game_state::GameState;
use crate::snapshot::ObjectSnapshot;
use crate::tag::TagKey;
use crate::target::{ChooseSpec, TaggedOpbjectRelation};

pub type ForEachObjectCorrelatedResultEffect =
    ironsmith_core::ForEachObjectCorrelatedResultEffect<Effect>;

fn restore_tag(ctx: &mut ExecutionContext, tag: TagKey, original: Option<Vec<ObjectSnapshot>>) {
    match original {
        Some(snapshots) => {
            ctx.tagged_objects.insert(tag, snapshots);
        }
        None => {
            ctx.tagged_objects.remove(&tag);
        }
    }
}

crate::effect_defaults!(ForEachObjectCorrelatedResultEffect => ForEachObjectCorrelatedResultEffect;
    CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl crate::effects::EffectStructure for ForEachObjectCorrelatedResultEffect {
    fn visit_child_effects(&self, visitor: &mut dyn FnMut(&Effect)) {
        for effect in &self.producer_effects {
            visitor(effect);
        }
        for effect in &self.consumer_effects {
            visitor(effect);
        }
    }
}

impl crate::effects::TargetingCapability for ForEachObjectCorrelatedResultEffect {
    fn decision_related_object_specs(&self) -> Vec<ChooseSpec> {
        vec![ChooseSpec::All(self.filter.clone())]
    }
}

impl EffectExecutor for ForEachObjectCorrelatedResultEffect {
    #[crate::effects::project_effect_outcome]
    fn execute_with_outputs(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<CompletedEffectOutputs, ExecutionError> {
        super::compound::execute_transaction(
            game,
            ctx,
            || CompletedEffectOutputs::aggregate_only(EffectOutcome::count(0)),
            |game, ctx| {
                let filter_ctx = ctx.filter_context(game);
                let has_only_is_tagged_constraints = !self.filter.tagged_constraints.is_empty()
                    && self.filter.tagged_constraints.iter().all(|constraint| {
                        constraint.relation == TaggedOpbjectRelation::IsTaggedObject
                    });
                let candidate_ids = if has_only_is_tagged_constraints {
                    let mut seen = HashSet::new();
                    let mut ids = Vec::new();
                    for constraint in &self.filter.tagged_constraints {
                        for snapshot in ctx.get_tagged_all(&constraint.tag).into_iter().flatten() {
                            if seen.insert(snapshot.object_id) {
                                ids.push(snapshot.object_id);
                            }
                        }
                    }
                    ids
                } else if let Some(zone) = self.filter.zone {
                    game.zone_ids(zone).collect::<Vec<_>>()
                } else {
                    game.battlefield.to_vec()
                };
                let matching = candidate_ids
                    .into_iter()
                    .filter_map(|id| game.object(id).map(|object| (id, object)))
                    .filter(|(_, object)| self.filter.matches(object, &filter_ctx, game))
                    .map(|(id, _)| id)
                    .collect::<Vec<_>>();

                let it_tag = TagKey::from("__it__");
                // The exported tag is captured after __it__ is removed, including
                // the historical alias behavior when these names coincide.
                let original_result = if self.result_tag == it_tag {
                    None
                } else {
                    ctx.get_tagged_all(&self.result_tag).cloned()
                };

                let mut all_results = Vec::<ObjectSnapshot>::new();
                let mut pairs = Vec::<(ObjectSnapshot, ObjectSnapshot)>::new();
                let mut outcomes = Vec::new();

                let execution = ctx.with_object_tags(
                    [
                        it_tag.clone(),
                        self.result_tag.clone(),
                        self.source_binding_tag.clone(),
                        self.result_binding_tag.clone(),
                    ],
                    |ctx| {
                        // Complete every producer iteration first. This preserves the
                        // sentence-level timing of "create ... . Each of those ...".
                        for source_id in matching {
                            let Some(source) = game.object(source_id) else {
                                continue;
                            };
                            let source_snapshot = ObjectSnapshot::from_object(source, game);
                            ctx.set_tagged_objects(it_tag.clone(), vec![source_snapshot.clone()]);
                            ctx.tagged_objects.remove(&self.result_tag);

                            ctx.with_temp_iterated_object(Some(source_id), |ctx| {
                                ctx.with_temp_iterated_player(
                                    Some(source_snapshot.controller),
                                    |ctx| {
                                        outcomes.extend(
                                            super::sequence::execute_ordered_children_with_outputs(
                                                game,
                                                ctx,
                                                &self.producer_effects,
                                            )?,
                                        );
                                        Ok::<(), ExecutionError>(())
                                    },
                                )
                            })?;

                            if ctx.decision_maker.awaiting_choice() {
                                return Ok(CompletedEffectOutputs::aggregate_only(
                                    EffectOutcome::count(0),
                                ));
                            }

                            let iteration_results = ctx
                                .get_tagged_all(&self.result_tag)
                                .cloned()
                                .unwrap_or_default();
                            if let Some(first_result) = iteration_results.first() {
                                // One source consumes at most one produced result. If a
                                // replacement creates extras, the distinct-pair contract
                                // still never reuses a source object.
                                pairs.push((source_snapshot, first_result.clone()));
                            }
                            for snapshot in iteration_results {
                                if !all_results
                                    .iter()
                                    .any(|existing| existing.object_id == snapshot.object_id)
                                {
                                    all_results.push(snapshot);
                                }
                            }
                        }

                        ctx.set_tagged_objects(self.result_tag.clone(), all_results.clone());

                        // Consumers run only after production is complete, with explicit
                        // one-object bindings for both sides of each retained pair.
                        for (source_snapshot, result_snapshot) in &pairs {
                            ctx.set_tagged_objects(
                                self.source_binding_tag.clone(),
                                vec![source_snapshot.clone()],
                            );
                            ctx.set_tagged_objects(
                                self.result_binding_tag.clone(),
                                vec![result_snapshot.clone()],
                            );
                            ctx.set_tagged_objects(it_tag.clone(), vec![result_snapshot.clone()]);
                            ctx.with_temp_iterated_object(
                                Some(result_snapshot.object_id),
                                |ctx| {
                                    ctx.with_temp_iterated_player(
                                        Some(result_snapshot.controller),
                                        |ctx| {
                                            outcomes.extend(
                                    super::sequence::execute_ordered_children_with_outputs(
                                        game,
                                        ctx,
                                        &self.consumer_effects,
                                    )?,
                                );
                                            Ok::<(), ExecutionError>(())
                                        },
                                    )
                                },
                            )?;
                            if ctx.decision_maker.awaiting_choice() {
                                return Ok(CompletedEffectOutputs::aggregate_only(
                                    EffectOutcome::count(0),
                                ));
                            }
                        }

                        Ok(CompletedEffectOutputs::from_children(
                            outcomes,
                            EffectOutcome::aggregate_summing_counts,
                        ))
                    },
                );

                if execution.is_err() {
                    restore_tag(ctx, self.result_tag.clone(), original_result);
                } else {
                    ctx.set_tagged_objects(self.result_tag.clone(), all_results);
                }

                execution
            },
        )
    }
}
