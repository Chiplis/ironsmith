use super::*;
use crate::object::Object;
use crate::target::ObjectFilter;

pub(crate) struct EvaluationContext<'a, 'game> {
    pub game: &'a GameState,
    pub source: ObjectId,
    pub controller: PlayerId,
    mode: Mode<'a, 'game>,
    pub(super) undefined_commander_identity: std::cell::Cell<bool>,
}

enum Mode<'a, 'game> {
    Execution(&'a ExecutionContext<'game>),
    Continuous(LayerValueContext<'a, 'game>),
}

#[derive(Clone, Copy)]
pub(crate) enum NumericProperty {
    Power,
    Toughness,
    ManaValue,
    ManaSpent,
    ColorCount,
    KickerCount,
    BasePower,
}
#[derive(Clone, Copy)]
pub(super) enum Reduction {
    Sum,
    Min,
    Max,
}

impl<'a, 'game> EvaluationContext<'a, 'game> {
    pub(crate) fn execution_context(game: &'a GameState, ctx: &'a ExecutionContext<'game>) -> Self {
        Self {
            game,
            source: ctx.source,
            controller: ctx.controller,
            mode: Mode::Execution(ctx),
            undefined_commander_identity: Default::default(),
        }
    }
    pub(crate) fn continuous(layer: LayerValueContext<'a, 'game>) -> Self {
        Self {
            game: layer.calculation.game,
            source: layer.source,
            controller: layer.controller,
            mode: Mode::Continuous(layer),
            undefined_commander_identity: Default::default(),
        }
    }
    pub(super) fn execution(&self) -> Option<&'a ExecutionContext<'game>> {
        match self.mode {
            Mode::Execution(ctx) => Some(ctx),
            _ => None,
        }
    }
    pub(super) fn numeric_origin(&self) -> Option<&'a crate::continuous::AbilityOrigin> {
        match self.mode {
            Mode::Continuous(layer) => layer.numeric_origin,
            _ => None,
        }
    }
    pub(super) fn layer(&self) -> LayerValueContext<'a, 'game> {
        match self.mode {
            Mode::Continuous(layer) => layer,
            _ => unreachable!("execution context has no layer view"),
        }
    }
    pub(super) fn require_execution(
        &self,
        value: &Value,
        reason: &str,
    ) -> &'a ExecutionContext<'game> {
        self.execution()
            .unwrap_or_else(|| self.layer().unsupported(value, reason))
    }
    pub(super) fn filter_context(&self, game: &GameState) -> FilterContext {
        match self.mode {
            Mode::Execution(ctx) => ctx.filter_context(game),
            Mode::Continuous(layer) => layer.filter_context(),
        }
    }
    pub(super) fn x(&self) -> Result<i64, ExecutionError> {
        match self.mode {
            Mode::Execution(ctx) => ctx
                .x_value
                .map(i64::from)
                .ok_or_else(|| ExecutionError::UnresolvableValue("X value not set".into())),
            Mode::Continuous(_) => Ok(0),
        }
    }
    pub(super) fn division_by_zero<T>(&self, inner: &Value) -> Result<T, ExecutionError> {
        match self.mode {
            Mode::Execution(_) => Err(ExecutionError::UnresolvableValue(
                "division by zero in dynamic value".into(),
            )),
            Mode::Continuous(layer) => layer.unsupported(inner, "division by zero"),
        }
    }
    pub(super) fn optional_costs_paid(&self, value: &Value) -> &OptionalCostsPaid {
        match self.mode {
            Mode::Execution(ctx) => get_optional_costs_paid(self.game, ctx),
            Mode::Continuous(layer) => {
                &self
                    .game
                    .object(self.source)
                    .unwrap_or_else(|| layer.unsupported(value, "source object is unavailable"))
                    .optional_costs_paid
            }
        }
    }
    pub(super) fn single_player(
        &self,
        value: &Value,
        filter: &PlayerFilter,
    ) -> Result<&crate::player::Player, ExecutionError> {
        let id = match self.mode {
            Mode::Execution(ctx) => resolve_player_filter(self.game, filter, ctx)?,
            Mode::Continuous(layer) => match layer.aggregate_players(filter).as_slice() {
                [player] => *player,
                _ => {
                    return Err(ExecutionError::UnresolvableValue(format!(
                        "{value:?} requires one available player in continuous-effect context",
                    )));
                }
            },
        };
        self.game
            .player(id)
            .ok_or(ExecutionError::PlayerNotFound(id))
    }
    pub(super) fn player_ids(
        &self,
        value: &Value,
        filter: &PlayerFilter,
    ) -> Result<Vec<PlayerId>, ExecutionError> {
        match self.mode {
            Mode::Execution(ctx) => resolve_player_filter_to_list(
                self.game,
                filter,
                &ctx.filter_context(self.game),
                ctx,
            ),
            Mode::Continuous(layer) => Ok(layer.players(value, filter)),
        }
    }
    pub(super) fn aggregate_player_ids(
        &self,
        value: &Value,
        filter: &PlayerFilter,
    ) -> Result<Vec<PlayerId>, ExecutionError> {
        match self.mode {
            Mode::Execution(ctx) => match filter {
                // Aggregates use actual multiplayer relations, not the older
                // list adapter's "everyone other than you" opponent shortcut.
                PlayerFilter::Opponent | PlayerFilter::Teammate => {
                    let filter_ctx = ctx.filter_context(self.game);
                    Ok(self
                        .game
                        .players
                        .iter()
                        .filter(|player| {
                            player.is_in_game()
                                && crate::filter::player_filter_matches_game(
                                    filter,
                                    player.id,
                                    self.game,
                                    &filter_ctx,
                                )
                        })
                        .map(|player| player.id)
                        .collect())
                }
                PlayerFilter::Excluding { base, excluded } => {
                    let mut players = self.aggregate_player_ids(value, base)?;
                    let excluded = self.aggregate_player_ids(value, excluded)?;
                    players.retain(|player| !excluded.contains(player));
                    Ok(players)
                }
                _ => self.player_ids(value, filter),
            },
            Mode::Continuous(layer) => Ok(layer.aggregate_players(filter)),
        }
    }
    pub(super) fn counter_player_ids(
        &self,
        value: &Value,
        filter: &PlayerFilter,
    ) -> Result<Vec<PlayerId>, ExecutionError> {
        match self.mode {
            Mode::Execution(_) => self.player_ids(value, filter),
            Mode::Continuous(layer) => Ok(layer.filtered_players(filter)),
        }
    }

    /// Source-controller and explicit-player histories need an available
    /// player even when their retained draw history is genuinely empty.
    /// Other history filters keep their existing participant-binding owner.
    pub(super) fn validate_history_player_reference(
        &self,
        value: &Value,
        filter: &PlayerFilter,
    ) -> Result<(), ExecutionError> {
        if !matches!(filter, PlayerFilter::You | PlayerFilter::Specific(_)) {
            return Ok(());
        }
        let players = self.aggregate_player_ids(value, filter)?;
        if players.is_empty() {
            return Err(ExecutionError::UnresolvableValue(
                "draw history requires an available referenced player".into(),
            ));
        }
        for player in players {
            let evidence = self
                .game
                .player(player)
                .ok_or(ExecutionError::PlayerNotFound(player))?;
            if !evidence.is_in_game() {
                return Err(ExecutionError::UnresolvableValue(
                    "draw history referenced player is no longer available".into(),
                ));
            }
        }
        Ok(())
    }

    pub(super) fn count_objects(&self, filter: &ObjectFilter, allow_prevented_amount: bool) -> i32 {
        let Some(ctx) = self.execution() else {
            return self.layer().count(filter);
        };
        if allow_prevented_amount
            && filter.prior_effect_action_surface()
                == Some(crate::effect::PriorEffectAction::Prevented)
            && let Some(prevented) = ctx.event_value_amount
        {
            return prevented.max(0);
        }
        let filter_ctx = ctx.filter_context(self.game);
        // "Any of those creatures" can produce a union of power and
        // toughness filters. Restrict the count to the original group even
        // when each branch carries its own tag. Use the exact incarnation's
        // current characteristics or its last known ones (CR 608.2h).
        fn requires_attacking_group(filter: &ObjectFilter) -> bool {
            filter.tagged_constraints.iter().any(|constraint| {
                constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                    && constraint.tag.as_str() == ironsmith_core::ATTACKING_GROUP_TAG
            }) || (!filter.any_of.is_empty() && filter.any_of.iter().all(requires_attacking_group))
        }
        if requires_attacking_group(filter)
            && let Some(group) = ctx.get_tagged_all(ironsmith_core::ATTACKING_GROUP_TAG)
        {
            return group.iter().filter(|member| {
                if let Some(object) = self.game.object(member.object_id) {
                    return filter.matches(object, &filter_ctx, self.game);
                }
                let last = self.game.source_departure_snapshot(member.object_id).unwrap_or(member);
                filter.matches_snapshot(last, &filter_ctx, self.game)
            }).count() as i32;
        }
        // An intervening attack condition uses current combat information
        // for surviving attackers and departure information for those gone.
        if filter.attacking
            && filter.attacking_player_or_planeswalker_controlled_by == Some(PlayerFilter::You)
            && let Some(declaration) = ctx.triggering_event.as_ref()
                .and_then(|event| event.downcast::<crate::events::CreatureAttackedEvent>())
                .and_then(|event| event.declared_attackers.as_ref())
        {
            let mut historical = filter.clone();
            historical.attacking_player_or_planeswalker_controlled_by = None;
            return declaration.iter().filter(|attack| {
                if let Some(object) = self.game.object(attack.creature) {
                    return filter.matches(object, &filter_ctx, self.game);
                }
                let Some(snapshot) = self.game.source_departure_snapshot(attack.creature) else {
                    return false;
                };
                let defending = match attack.target {
                    crate::combat_state::AttackTarget::Player(player) => Some(player),
                    crate::combat_state::AttackTarget::Planeswalker(id) =>
                        self.game.current_controller(id).or_else(||
                            self.game.source_departure_snapshot(id).map(|walker| walker.controller)),
                    _ => None,
                };
                defending == Some(ctx.controller) && snapshot.attacking
                    && historical.matches_snapshot(snapshot, &filter_ctx, self.game)
            }).count() as i32;
        }
        // "Cards exiled with this" counts the full live set of linked
        // cards, not just the last action's "exiled this way" receipts.
        // filter_context already narrows that set for a linked ability pair.
        if filter.zone == Some(crate::zone::Zone::Exile)
            && filter.source_surface.is_some()
            && filter.tagged_constraints.iter().any(|constraint| {
                constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                    && constraint.tag.as_str() == crate::tag::SOURCE_EXILED_TAG
            })
            && let Some(cards) = filter_ctx.tagged_objects.get(crate::tag::SOURCE_EXILED_TAG)
        {
            return cards.iter()
                .filter_map(|card| self.game.object(card.object_id))
                .filter(|object| filter.matches(object, &filter_ctx, self.game))
                .count() as i32;
        }
        // A count tied specifically to a departed source uses the source's
        // final attachment set, including Auras that have since left play.
        // Unions retain this meaning only when every arm has that relation.
        fn requires_source_attachment(filter: &ObjectFilter) -> bool {
            filter
                .attached_to_object
                .as_ref()
                .is_some_and(|host| host.source)
                || (!filter.any_of.is_empty()
                    && filter.any_of.iter().all(requires_source_attachment))
        }
        if requires_source_attachment(filter)
            && let Some(snapshot) = ctx.source_snapshot.as_ref()
            && self.game.object(ctx.source).is_none_or(|object| {
                object.id != snapshot.object_id || object.zone != snapshot.zone
            })
        {
            return snapshot
                .attachment_snapshots
                .iter()
                .filter(|attachment| filter.matches_snapshot(attachment, &filter_ctx, self.game))
                .count() as i32;
        }
        if let Some(snapshots) = value_tagged_snapshots_for_filter(self.game, filter, ctx) {
            let count = snapshots
                .iter()
                .filter(|snapshot| {
                    value_tagged_snapshot_matches_filter(self.game, filter, &filter_ctx, snapshot)
                })
                .count() as i32;
            if count == 0
                && let Some(count) = source_exiled_link_count(self.game, filter, ctx, &filter_ctx)
            {
                return count;
            }
            return count;
        }
        // CR 113.1c/113.7a/115.9b: each ability on the stack is its own
        // object, independent of its source. Count stack entries, so two
        // abilities of one source count separately and an ability whose
        // source left the battlefield still counts.
        if filter.zone == Some(crate::zone::Zone::Stack)
            && filter_ctx.stack_entry.is_none()
            && filter.any_of.is_empty()
            && let Some(kind) = filter.stack_kind
            && matches!(
                kind,
                ironsmith_core::StackObjectKind::Ability
                    | ironsmith_core::StackObjectKind::ActivatedAbility
                    | ironsmith_core::StackObjectKind::TriggeredAbility
            )
        {
            let mut count = 0i32;
            for entry in &self.game.stack {
                let kind_matches = entry.is_ability
                    && match kind {
                        ironsmith_core::StackObjectKind::ActivatedAbility => {
                            entry.triggering_event.is_none()
                        }
                        ironsmith_core::StackObjectKind::TriggeredAbility => {
                            entry.triggering_event.is_some()
                        }
                        _ => true,
                    };
                if !kind_matches {
                    continue;
                }
                let mut entry_ctx = filter_ctx.clone();
                entry_ctx.stack_entry = Some(entry.target_id());
                let matched = if let Some(object) = self.game.object(entry.object_id) {
                    filter.matches(object, &entry_ctx, self.game)
                } else if let Some(snapshot) = entry.source_snapshot.as_ref() {
                    filter.matches_snapshot(snapshot, &entry_ctx, self.game)
                } else {
                    false
                };
                if matched {
                    count = count.saturating_add(1);
                }
            }
            return count;
        }
        let candidates = value_candidate_ids_for_filter(self.game, filter, ctx);
        let matching = candidates
            .iter()
            .filter_map(|id| self.game.object(*id))
            .filter(|object| filter.matches(object, &filter_ctx, self.game));
        // Set-level constraints ("with different powers") limit the counted
        // collection, not each object.
        i32::try_from(
            crate::static_abilities::set_constrained_count(filter, matching, self.game)
                .saturating_add(count_as_card_named_for_spell_effect_bonus(
                    self.game,
                    filter,
                    ctx,
                    &filter_ctx,
                )),
        )
        .unwrap_or(i32::MAX)
    }

    pub(super) fn greatest_per_controller(
        &self,
        filter: &ObjectFilter,
        shared_creature_types: bool,
    ) -> i32 {
        let filter_ctx = self.filter_context(self.game);
        let count = |filter: &ObjectFilter| match self.mode {
            Mode::Execution(ctx) if shared_creature_types => {
                greatest_shared_creature_type_count_for_filter(self.game, filter, ctx, &filter_ctx)
            }
            Mode::Execution(ctx) => value_candidate_ids_for_filter(self.game, filter, ctx)
                .iter()
                .filter_map(|id| self.game.object(*id))
                .filter(|object| filter.matches(object, &filter_ctx, self.game))
                .count() as i32,
            Mode::Continuous(layer) if shared_creature_types => layer.shared_creature_count(filter),
            Mode::Continuous(layer) => layer.aggregate_count(filter),
        };
        // Cards outside the battlefield have no controller: "the greatest
        // number of cards in an opponent's graveyard" partitions by owner,
        // as `least_per_player` does.
        let by_controller = filter.controller.is_some();
        let Some(partition) = filter.controller.as_ref().or(filter.owner.as_ref()) else {
            return count(filter);
        };
        self.game
            .players
            .iter()
            .filter(|player| {
                player.is_in_game() && partition.matches_player(player.id, &filter_ctx)
            })
            .map(|player| {
                let mut filter = filter.clone();
                if by_controller {
                    filter.controller = Some(PlayerFilter::Specific(player.id));
                } else {
                    filter.owner = Some(PlayerFilter::Specific(player.id));
                }
                count(&filter)
            })
            .fold(0, i32::max)
    }

    /// "the number of <objects> controlled by the player who controls the
    /// fewest" (Balance): the smallest per-player count among in-game players
    /// matching the filter's controller partition, or its owner partition
    /// when it has no controller (cards in hand).
    pub(super) fn least_per_player(&self, filter: &ObjectFilter) -> i32 {
        let filter_ctx = self.filter_context(self.game);
        let count = |filter: &ObjectFilter| match self.mode {
            Mode::Execution(ctx) => value_candidate_ids_for_filter(self.game, filter, ctx)
                .iter()
                .filter_map(|id| self.game.object(*id))
                .filter(|object| filter.matches(object, &filter_ctx, self.game))
                .count() as i32,
            Mode::Continuous(layer) => layer.aggregate_count(filter),
        };
        let by_controller = filter.controller.is_some();
        let Some(partition) = filter.controller.as_ref().or(filter.owner.as_ref()) else {
            return count(filter);
        };
        self.game
            .players
            .iter()
            .filter(|player| {
                player.is_in_game() && partition.matches_player(player.id, &filter_ctx)
            })
            .map(|player| {
                let mut filter = filter.clone();
                if by_controller {
                    filter.controller = Some(PlayerFilter::Specific(player.id));
                } else {
                    filter.owner = Some(PlayerFilter::Specific(player.id));
                }
                count(&filter)
            })
            .min()
            .unwrap_or(0)
    }

    /// Aggregation owns arithmetic. The visitors only choose the authoritative
    /// object state: retained execution snapshots or in-progress layer values.
    pub(super) fn aggregate(
        &self,
        filter: &ObjectFilter,
        property: NumericProperty,
        reduction: Reduction,
    ) -> i64 {
        let mut result: Option<i64> = None;
        let mut visit = |number: Option<i32>| {
            let number = match reduction {
                Reduction::Sum => number.unwrap_or(0),
                Reduction::Min if matches!(property, NumericProperty::ManaValue) => {
                    number.unwrap_or(0)
                }
                _ => match number {
                    Some(number) => number,
                    None => return,
                },
            };
            let number = i64::from(number);
            result = Some(match (result, reduction) {
                (Some(total), Reduction::Sum) => total.saturating_add(number),
                (Some(min), Reduction::Min) => min.min(number),
                (Some(max), Reduction::Max) => max.max(number),
                (None, _) => number,
            });
        };
        match self.mode {
            Mode::Execution(ctx) => {
                let filter_ctx = ctx.filter_context(self.game);
                if let Some(snapshots) = value_tagged_snapshots_for_filter(self.game, filter, ctx) {
                    for snapshot in snapshots.iter().filter(|snapshot| {
                        filter.matches_snapshot(snapshot, &filter_ctx, self.game)
                    }) {
                        visit(match property {
                            NumericProperty::Power => snapshot.power,
                            NumericProperty::BasePower => snapshot.base_power,
                            NumericProperty::Toughness => snapshot.toughness,
                            NumericProperty::ManaValue => {
                                NumericProperty::ManaValue.snapshot(snapshot)
                            }
                            NumericProperty::ManaSpent => {
                                Some(snapshot.mana_spent_to_cast.total() as i32)
                            }
                            NumericProperty::KickerCount => {
                                checked_kicker_count(&snapshot.optional_costs_paid)
                            }
                            NumericProperty::ColorCount => Some(snapshot.colors.count() as i32),
                        });
                    }
                } else {
                    let candidates = crate::object_query::commander_characteristic_candidates(self.game, filter)
                        .unwrap_or_else(|| value_candidate_ids_for_filter(self.game, filter, ctx));
                    for id in candidates {
                        let Some(object) = self.game.object(id) else {
                            continue;
                        };
                        if !filter.matches(object, &filter_ctx, self.game) {
                            continue;
                        }
                        visit(match property {
                            NumericProperty::BasePower => {
                                NumericProperty::BasePower.live(self.game, object)
                            }
                            NumericProperty::Power => {
                                self.game.calculated_power(id).or_else(|| object.power())
                            }
                            NumericProperty::Toughness => self
                                .game
                                .calculated_toughness(id)
                                .or_else(|| object.toughness()),
                            NumericProperty::ManaValue => Some(
                                crate::filter::object_current_mana_value_for_relation(object, self.game)
                            ),
                            NumericProperty::ManaSpent => {
                                Some(object.mana_spent_to_cast.total() as i32)
                            }
                            NumericProperty::KickerCount => {
                                checked_kicker_count(&object.optional_costs_paid)
                            }
                            NumericProperty::ColorCount => {
                                NumericProperty::ColorCount.live(self.game, object)
                            }
                        });
                    }
                }
            }
            Mode::Continuous(layer) => layer.visit_layered(filter, |object, chars| {
                visit(match property {
                    NumericProperty::Power => chars.power,
                    NumericProperty::BasePower => chars.base_power,
                    NumericProperty::Toughness => chars.toughness,
                    // Absent mana costs count as zero; melded permanents and
                    // transformed back faces use their front faces' mana value
                    // (CR 712.8e, 712.8g).
                    NumericProperty::ManaValue => {
                        Some(crate::filter::calculated_mana_value_for_filter(object, chars))
                    }
                    NumericProperty::ManaSpent => Some(object.mana_spent_to_cast.total() as i32),
                    NumericProperty::KickerCount => {
                        checked_kicker_count(&object.optional_costs_paid)
                    }
                    NumericProperty::ColorCount => Some(chars.colors.count() as i32),
                })
            }),
        }
        result.unwrap_or(0)
    }

    pub(super) fn visit_current_subtypes(
        &self,
        filter: &ObjectFilter,
        mut visit: impl FnMut(&[Subtype]),
    ) {
        self.visit_property_objects(filter, |object| visit(object.subtypes()));
    }

    /// Current-name reductions must observe layer-one copy and name changes.
    /// Tagged historical collections continue to use their captured names.
    fn matching_name_sets(&self, filter: &ObjectFilter) -> Result<Vec<(ObjectId, crate::filter::name_groups::NameSet)>, ExecutionError> {
        use crate::filter::ObjectNames;
        let mut names = Vec::new();
        match self.mode {
            Mode::Execution(ctx) => {
                let filter_ctx = ctx.filter_context(self.game);
                if let Some(snapshots) = value_tagged_snapshots_for_filter(self.game, filter, ctx) {
                    for snapshot in snapshots.iter().filter(|snapshot| {
                        value_tagged_snapshot_matches_filter(
                            self.game,
                            filter,
                            &filter_ctx,
                            snapshot,
                        )
                    }) {
                        names.push((snapshot.object_id, ObjectNames::snapshot(snapshot).into()));
                    }
                } else {
                    let ids = value_candidate_ids_for_filter(self.game, filter, ctx)
                        .into_iter()
                        .filter(|id| !self.game.is_phased_out(*id))
                        .collect::<Vec<_>>();
                    let frame = self
                        .game
                        .try_current_characteristics_batch(&ids)
                        .map_err(ExecutionError::ContinuousDiscovery)?;
                    for id in ids {
                        let object = self.game.object(id).ok_or_else(|| {
                            ExecutionError::IncompleteEvidence(format!(
                                "distinct names has no current object for candidate {id:?}"
                            ))
                        })?;
                        if !filter.matches(object, &filter_ctx, self.game) {
                            continue;
                        }
                        let chars = frame.get(&id).ok_or_else(|| {
                            ExecutionError::IncompleteEvidence(format!(
                                "distinct names has no current characteristics for object {id:?}"
                            ))
                        })?;
                        names.push((id, ObjectNames::layered(object, chars, self.game).into()));
                    }
                }
            }
            Mode::Continuous(layer) => layer.visit_layered(filter, |object, chars| {
                names.push((object.id, ObjectNames::layered(object, chars, self.game).into()));
            }),
        }
        Ok(names)
    }

    pub(super) fn distinct_names(&self, filter: &ObjectFilter) -> Result<i64, ExecutionError> {
        let sets = self.matching_name_sets(filter)?.into_iter().map(|(_, names)| names);
        Ok(crate::filter::name_groups::distinct_count(sets, filter.distinct_names, self.game))
    }

    pub(super) fn greatest_shared_name_count(&self, filter: &ObjectFilter) -> Result<i64, ExecutionError> {
        let objects = self.matching_name_sets(filter)?;
        Ok(crate::filter::name_groups::shared_groups(&objects, self.game)
            .iter().map(|(_, group)| group.len()).max().unwrap_or(0) as i64)
    }

    pub(super) fn visit_property_objects(
        &self,
        filter: &ObjectFilter,
        mut visit: impl FnMut(PropertyObject<'_>),
    ) {
        match self.mode {
            Mode::Execution(ctx) => {
                let filter_ctx = ctx.filter_context(self.game);
                if let Some(snapshots) = value_tagged_snapshots_for_filter(self.game, filter, ctx) {
                    for snapshot in snapshots.iter().filter(|snapshot| {
                        filter.matches_snapshot(snapshot, &filter_ctx, self.game)
                    }) {
                        visit(PropertyObject::Snapshot(snapshot));
                    }
                } else {
                    for id in value_candidate_ids_for_filter(self.game, filter, ctx) {
                        if let Some(object) = self.game.object(id)
                            && filter.matches(object, &filter_ctx, self.game)
                        {
                            match self.game.try_current_characteristics(id) {
                                Ok(Some(chars)) => visit(PropertyObject::Current(object, &chars)),
                                Ok(None) => {}
                                Err(error) => self.game.record_token_resource_failure(
                                    &ExecutionError::ContinuousDiscovery(error),
                                ),
                            }
                        }
                    }
                }
            }
            Mode::Continuous(layer) => layer.visit_layered(filter, |object, chars| {
                visit(PropertyObject::Current(object, chars))
            }),
        }
    }
}

pub(super) enum PropertyObject<'a> {
    Current(&'a Object, &'a crate::continuous::CalculatedCharacteristics),
    Snapshot(&'a ObjectSnapshot),
}

impl PropertyObject<'_> {
    pub(super) fn is_card(&self) -> bool {
        match self {
            Self::Current(object, _) => object.kind == crate::object::ObjectKind::Card,
            Self::Snapshot(snapshot) => snapshot.kind == crate::object::ObjectKind::Card,
        }
    }

    pub(super) fn subtypes(&self) -> &[Subtype] {
        match self {
            Self::Current(_, chars) => &chars.subtypes,
            Self::Snapshot(snapshot) => &snapshot.subtypes,
        }
    }
    pub(super) fn card_types(&self) -> &[CardType] {
        match self {
            Self::Current(_, chars) => &chars.card_types,
            Self::Snapshot(snapshot) => &snapshot.card_types,
        }
    }
    pub(super) fn colors(&self) -> crate::color::ColorSet {
        match self {
            Self::Current(_, chars) => chars.colors,
            Self::Snapshot(snapshot) => snapshot.colors,
        }
    }
    pub(super) fn counters(&self) -> &std::collections::BTreeMap<crate::object::CounterType, u32> {
        match self {
            Self::Current(object, _) => &object.counters,
            Self::Snapshot(snapshot) => &snapshot.counters,
        }
    }
    pub(super) fn filter_mana_value(&self) -> i32 {
        match self {
            Self::Current(object, chars) => crate::filter::calculated_mana_value_for_filter(object, chars),
            Self::Snapshot(snapshot) => crate::filter::snapshot_mana_value_for_filter(snapshot),
        }
    }
    pub(super) fn mana_cost(&self) -> Option<&crate::mana::ManaCost> {
        match self {
            Self::Current(_, chars) => chars.mana_cost.as_deref(),
            Self::Snapshot(snapshot) => snapshot.mana_cost.as_ref(),
        }
    }
    pub(super) fn power(&self) -> Option<i32> {
        match self {
            Self::Current(_, chars) => chars.power,
            Self::Snapshot(snapshot) => snapshot.power,
        }
    }
    pub(super) fn has_ability(
        &self,
        game: &GameState,
        id: ironsmith_core::StaticAbilityId,
    ) -> bool {
        match self {
            Self::Current(object, chars) => chars.static_abilities.iter()
                .any(|ability| ability.id() == id && ability.is_active(game, object.id)),
            Self::Snapshot(snapshot) => snapshot.has_static_ability_id(id),
        }
    }
}

fn checked_kicker_count(paid: &crate::cost::OptionalCostsPaid) -> Option<i32> {
    paid.costs
        .iter()
        .filter(|(cost, _)| {
            matches!(
                cost.kind,
                crate::cost::OptionalCostKind::Kicker | crate::cost::OptionalCostKind::Multikicker
            )
        })
        .try_fold(0i32, |total, (_, count)| {
            // Game quantities saturate at the signed characteristic range.
            Some(total.saturating_add(ironsmith_core::quantity::clamp_i32_from_u32(*count)))
        })
}

impl NumericProperty {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Power => "power",
            Self::BasePower => "base power",
            Self::Toughness => "toughness",
            Self::ManaValue => "mana value",
            Self::ManaSpent => "mana spent to cast",
            Self::KickerCount => "kicker payments",
            Self::ColorCount => "colors",
        }
    }
    pub(crate) fn snapshot(self, snapshot: &ObjectSnapshot) -> Option<i32> {
        match self {
            Self::Power => snapshot.power,
            Self::BasePower => snapshot.base_power,
            Self::Toughness => snapshot.toughness,
            Self::ManaValue => Some(crate::filter::snapshot_mana_value_for_filter(snapshot)),
            Self::ManaSpent => Some(snapshot.mana_spent_to_cast.total() as i32),
            Self::KickerCount => checked_kicker_count(&snapshot.optional_costs_paid),
            Self::ColorCount => Some(snapshot.colors.count() as i32),
        }
    }
    pub(crate) fn is_power_or_toughness(self) -> bool {
        matches!(self, Self::Power | Self::BasePower | Self::Toughness)
    }
    fn source_snapshot(self, snapshot: &ObjectSnapshot) -> Option<i32> {
        // CR 208.3 / 107.2: a known noncreature permanent has no P/T;
        // a required numeric read uses zero, not its printed creature stats.
        // Keep absent LKI or a missing characteristic on a known creature
        // distinguishable from this known-unavailable characteristic.
        if self.is_power_or_toughness()
            && snapshot.zone == Zone::Battlefield
            && !snapshot.card_types.contains(&CardType::Creature)
        {
            Some(0)
        } else {
            self.snapshot(snapshot)
        }
    }
    fn source_live(self, game: &GameState, object: &Object) -> Option<i32> {
        if self.is_power_or_toughness()
            && object.zone == Zone::Battlefield
            && game
                .current_card_types(object.id)
                .is_some_and(|types| !types.contains(&CardType::Creature))
        {
            Some(0)
        } else {
            self.live(game, object)
        }
    }
    pub(crate) fn raw(self, object: &Object) -> Option<i32> {
        match self {
            Self::Power => object.power(),
            Self::BasePower => object.base_power.as_ref().map(|value| value.base_value()),
            Self::Toughness => object.toughness(),
            Self::ManaValue => Some(crate::filter::object_mana_value_for_filter(object)),
            Self::ManaSpent => Some(object.mana_spent_to_cast.total() as i32),
            Self::KickerCount => checked_kicker_count(&object.optional_costs_paid),
            Self::ColorCount => Some(object.colors().count() as i32),
        }
    }
    pub(crate) fn live(self, game: &GameState, object: &Object) -> Option<i32> {
        match self {
            Self::Power => game.calculated_power(object.id).or_else(|| object.power()),
            Self::BasePower => game
                .calculated_characteristics(object.id)
                .and_then(|chars| chars.base_power)
                .or_else(|| self.raw(object)),
            Self::Toughness => game
                .calculated_toughness(object.id)
                .or_else(|| object.toughness()),
            // CR 202.3c / 707.2: a copy effect changes the mana cost and
            // linked-face mana value; read the current characteristics.
            Self::ManaValue => game
                .calculated_characteristics_arc(object.id)
                .map(|chars| {
                    chars.linked_face_mana_value.map_or_else(
                        || {
                            chars.mana_cost.as_ref().map_or(0, |cost| {
                                if object.zone == Zone::Stack {
                                    cost.mana_value_with_x(object.x_value.unwrap_or(0))
                                } else {
                                    cost.mana_value()
                                }
                            }) as i32
                        },
                        |value| value as i32,
                    )
                })
                .or_else(|| self.raw(object)),
            // CR 105.2/608.2h: the object's current colors (copy and
            // color-changing effects), not its printed ones.
            Self::ColorCount => game
                .current_colors(object.id)
                .map(|colors| colors.count() as i32)
                .or_else(|| self.raw(object)),
            Self::ManaSpent | Self::KickerCount => self.raw(object),
        }
    }
    pub(crate) fn characteristics(
        self,
        chars: &crate::continuous::CalculatedCharacteristics,
    ) -> Option<i32> {
        match self {
            Self::Power => chars.power,
            Self::BasePower => chars.base_power,
            Self::Toughness => chars.toughness,
            Self::ColorCount => Some(chars.colors.count() as i32),
            Self::ManaValue | Self::ManaSpent | Self::KickerCount => None,
        }
    }
}

impl EvaluationContext<'_, '_> {
    pub(super) fn source_number(&self, property: NumericProperty) -> Result<i32, ExecutionError> {
        let Some(ctx) = self.execution() else {
            return Ok(self.layer().source_number(property));
        };
        let missing = |tense| {
            ExecutionError::UnresolvableValue(format!("Source {tense} no {}", property.label()))
        };
        if let Some(snapshot) = crate::condition_eval::projected_condition_source_numeric_facts(ctx) {
            return property.source_snapshot(snapshot).ok_or_else(|| missing("had"));
        }
        if self.game.is_phased_out(self.source) {
            let snapshot =
                source_characteristic_lki_for_execution(self.game, ctx).ok_or_else(|| {
                    ExecutionError::UnresolvableValue(
                        "phased damage/ability source has no exact last-known characteristics"
                            .into(),
                    )
                })?;
            return property
                .source_snapshot(snapshot)
                .ok_or_else(|| missing("had"));
        }
        if let Some(snapshot) = source_characteristic_lki_for_execution(self.game, ctx) {
            property
                .source_snapshot(snapshot)
                .ok_or_else(|| missing("had"))
        } else if let Some(object) = self.game.object(self.source) {
            property
                .source_live(self.game, object)
                .ok_or_else(|| missing("has"))
        } else {
            Err(ExecutionError::ObjectNotFound(self.source))
        }
    }
    pub(super) fn object_number_wide(
        &self,
        spec: &ChooseSpec,
        property: NumericProperty,
    ) -> Result<i64, ExecutionError> {
        if let ChooseSpec::Tagged(tag) = spec.base()
            && matches!(
                ironsmith_core::tag::SacrificeCostTag::parse(tag),
                Some(ironsmith_core::tag::SacrificeCostTag::OriginalResult(_))
            )
        {
            let missing = || {
                let error = ExecutionError::IncompleteEvidence(
                    "sacrificed-object quantity requires the completed original cost result".into(),
                );
                self.game.record_token_resource_failure(&error);
                error
            };
            let snapshots = self
                .execution()
                .and_then(|ctx| ctx.tagged_objects.get(tag))
                .ok_or_else(missing)?;
            return snapshots.iter().try_fold(0i64, |total, snapshot| {
                if snapshot.zone != crate::zone::Zone::Battlefield {
                    return Err(missing());
                }
                Ok(total.saturating_add(i64::from(property.snapshot(snapshot).unwrap_or(0))))
            });
        }
        // CR 608.2h: the resolving spell reads the power/toughness of
        // its graveyard exile payment as it was paid. A later permanent's
        // linked ability still reads the live exiled cards (CR 607.3).
        if matches!(property, NumericProperty::Power | NumericProperty::Toughness)
            && let ChooseSpec::Tagged(tag) = spec.base()
            && tag.as_str() == crate::tag::SOURCE_EXILED_TAG
            && let Some(ctx) = self.execution()
            && self.game.object(ctx.source).is_some_and(|obj| obj.zone == crate::zone::Zone::Stack)
            && let Some(cards) = ctx.get_tagged_all(ironsmith_core::tag::pre_move_history_tag(tag))
            && !cards.is_empty()
        {
            return Ok(cards.iter().map(|card| i64::from(property.snapshot(card).unwrap_or(0))).sum());
        }
        if matches!(property, NumericProperty::Power | NumericProperty::BasePower
            | NumericProperty::Toughness | NumericProperty::ManaValue | NumericProperty::ColorCount)
            && let Some(total) = self.linked_exile_characteristic_sum(spec, |chars| {
                match property {
                    NumericProperty::Power => i64::from(chars.power.unwrap_or(0)),
                    NumericProperty::BasePower => i64::from(chars.base_power.unwrap_or(0)),
                    NumericProperty::Toughness => i64::from(chars.toughness.unwrap_or(0)),
                    NumericProperty::ColorCount => i64::from(chars.colors.count()),
                    NumericProperty::ManaValue => i64::from(chars.linked_face_mana_value
                        .unwrap_or_else(|| chars.mana_cost.as_ref().map_or(0, |cost| cost.mana_value()))),
                    _ => unreachable!("linked characteristic guard"),
                }
            })?
        {
            return Ok(total);
        }
        self.object_number(spec, property).map(i64::from)
    }

    /// A numeric answer about "the exiled card" sums the current answers for
    /// every live member of this exact linked ability pair (CR 607.3).
    pub(super) fn linked_exile_characteristic_sum(
        &self,
        spec: &ChooseSpec,
        mut read: impl FnMut(&crate::continuous::CalculatedCharacteristics) -> i64,
    ) -> Result<Option<i64>, ExecutionError> {
        if !matches!(spec.base(), ChooseSpec::Tagged(tag)
            if tag.as_str() == crate::tag::SOURCE_EXILED_TAG)
        {
            return Ok(None);
        }
        let Some(ctx) = self.execution() else {
            return Ok(None);
        };
        let missing = |message: &str| {
            let error = ExecutionError::IncompleteEvidence(message.into());
            self.game.record_token_resource_failure(&error);
            error
        };
        // CR 607.3: repeated executions of the linked exile ability can
        // leave several cards; a characteristic question uses their sum.
        // Read the source incarnation's live link table, never a captured
        // tag or an unrelated prior effect. An empty link set is known
        // zero, including after an exiled card leaves before resolution.
        if self.game.object(ctx.source).is_none()
            && !ctx
                .source_snapshot
                .as_ref()
                .is_some_and(|snapshot| snapshot.object_id == ctx.source)
        {
            return Err(missing(
                "linked exile quantity requires the original source identity",
            ));
        }
        // A program without a stamped pair (an unpaired imprint reader such as
        // Soul Foundry's "{X}, {T}: ... X is the mana value of that card")
        // reads the source's exiled-with links, exactly as its resolution
        // binds the source-exiled tag (CR 607.2a).
        let members = match ctx.linked_exile_owner.as_ref() {
            Some(owner) => self
                .game
                .linked_exile_pair_members(owner)
                .map_err(|error| {
                    self.game.record_token_resource_failure(&error);
                    error
                })?,
            None => self.game.get_exiled_with_source_links(ctx.source),
        };
        members.iter().try_fold(0i64, |total, id| {
            let object = self.game.object(*id).ok_or_else(|| {
                missing("linked exile quantity has an unavailable linked object")
            })?;
            if object.zone != crate::zone::Zone::Exile {
                return Ok(total);
            }
            let chars = self
                .game
                .try_current_characteristics(*id)
                .map_err(|discovery| {
                    let error = ExecutionError::ContinuousDiscovery(discovery);
                    self.game.record_token_resource_failure(&error);
                    error
                })?
                .ok_or_else(|| missing("linked exile characteristics are unavailable"))?;
            // Checked absence is zero (CR 107.2); failed discovery and
            // range validation never fall back to a printed card value.
            let number = read(&chars);
            Ok(total.saturating_add(number))
        }).map(Some)
    }

    pub(super) fn object_number(
        &self,
        spec: &ChooseSpec,
        property: NumericProperty,
    ) -> Result<i32, ExecutionError> {
        if matches!(spec.base(), ChooseSpec::Tagged(tag)
            if tag.as_str() == crate::tag::SOURCE_EMERGE_SACRIFICE_TAG)
        {
            let missing = || {
                let error = ExecutionError::IncompleteEvidence(
                    "Emerge requires a complete original sacrifice receipt".into(),
                );
                self.game.record_token_resource_failure(&error);
                error
            };
            let ctx = self.execution().ok_or_else(missing)?;
            let receipts = ctx
                .tagged_objects
                .get(crate::tag::SOURCE_EMERGE_SACRIFICE_TAG)
                .filter(|receipts| receipts.len() <= 1)
                .ok_or_else(missing)?;
            // A paid cost may be wholly prevented/replaced (CR 118.11,
            // 614.6). The known absence of any sacrificed creature gives
            // zero (CR 107.2), distinct from unavailable payment evidence.
            if receipts.is_empty() {
                return Ok(0);
            }
            let receipt = &receipts[0];
            if receipt.zone != crate::zone::Zone::Battlefield
                || !receipt
                    .card_types
                    .contains(&crate::types::CardType::Creature)
                || receipt.toughness.is_none()
            {
                return Err(missing());
            }
            // A completed sacrifice may be redirected. Later changes or new
            // incarnations cannot overwrite its immutable pre-departure LKI.
            return property.snapshot(receipt).ok_or_else(missing);
        }
        let Some(ctx) = self.execution() else {
            return Ok(self.layer().object_number(spec, property));
        };
        if let ChooseSpec::Tagged(tag) = spec.base()
            && ctx.get_tagged(tag).is_some_and(|card| card.discard_characteristics_undefined)
        {
            return Ok(0); // CR 107.2, 701.9c
        }
        // "the exiled creature's power": the departure history of the
        // instruction's result. When the object never left its zone there is
        // no history; the result itself is then the creature (CR 608.2h).
        if let ChooseSpec::Tagged(tag) = spec.base()
            && let Some(base) = ironsmith_core::tag::pre_move_history_base_tag(tag)
        {
            if let Some(previous) = ctx.get_tagged(tag) {
                return Ok(property.snapshot(previous).unwrap_or(0));
            }
            if ctx.get_tagged_all(tag).is_none() {
                return self.object_number(&ChooseSpec::Tagged(base), property);
            }
        }
        if matches!(spec.base(), ChooseSpec::Source) && property.is_power_or_toughness() {
            return self.source_number(property);
        }
        let missing = |tense| {
            ExecutionError::UnresolvableValue(format!("Target {tense} no {}", property.label()))
        };
        if matches!(spec.base(), ChooseSpec::Source)
            && let Some(snapshot) = source_characteristic_lki_for_execution(self.game, ctx)
        {
            return property.snapshot(snapshot).ok_or_else(|| missing("had"));
        }
        // A completed selection/consultation may authoritatively match no
        // object. Its characteristic is known to be zero (CR 107.2), rather
        // than an invalid target or a request to borrow another result set.
        // An absent tag remains missing evidence and takes the normal error
        // path below; only an explicitly retained empty set qualifies.
        if let ChooseSpec::Tagged(tag) = spec.base()
            && ctx.get_tagged_all(tag).is_some_and(Vec::is_empty)
        {
            return Ok(0);
        }
        // "Exile target creature. Draw cards equal to its power": this
        // instruction's own move took the referenced permanent off the
        // battlefield, where the reference expects it, so its power is its
        // last known information there (CR 608.2h), not the new card's. A
        // melded permanent splits into several cards (CR 713.8c); its
        // departure memory leads to the first of them.
        if property.is_power_or_toughness()
            && let ChooseSpec::Tagged(tag) = spec.base()
            && ironsmith_core::tag::pre_move_history_base_tag(tag).is_none()
            && let Some(current) = ctx.get_tagged(tag)
            && current.zone != crate::zone::Zone::Battlefield
            && self
                .game
                .object(current.object_id)
                .is_some_and(|object| object.zone == current.zone)
            && let Some(departed) = ctx
                .get_tagged_all(ironsmith_core::tag::pre_move_history_tag(tag))
                .and_then(|history| {
                    history.iter().find(|before| {
                        // A graveyard target moved to hand, library, or exile is
                        // likewise read as it last existed in the graveyard.
                        // Its own departure can change a characteristic-
                        // defining count such as cards in graveyards.
                        (before.zone == crate::zone::Zone::Battlefield
                            || (before.zone == crate::zone::Zone::Graveyard
                                && matches!(current.zone, crate::zone::Zone::Exile | crate::zone::Zone::Hand | crate::zone::Zone::Library)))
                            && (before.stable_id == current.stable_id
                                || self
                                    .game
                                    .current_object_id_after_zone_change(before.object_id)
                                    == Some(current.object_id)
                                || self
                                    .game
                                    .zone_change_result_ids(before.object_id)
                                    .contains(&current.object_id))
                    })
                })
        {
            return property.snapshot(departed).ok_or_else(|| missing("had"));
        }
        // "Put target creature card from a graveyard onto the battlefield.
        // You lose life equal to its mana value" (Reanimate): the reference
        // expects the card in the zone it was chosen in, and this
        // instruction's own move took it out of that zone, so the effect uses
        // its last known information there (CR 608.2h), not the new
        // permanent's (which may have entered as a copy, CR 707.2).
        if matches!(property, NumericProperty::ManaValue)
            && let ChooseSpec::Tagged(tag) = spec.base()
            && ironsmith_core::tag::pre_move_history_base_tag(tag).is_none()
            && let Some(current) = ctx.get_tagged(tag)
            && self
                .game
                .object(current.object_id)
                .is_some_and(|object| object.zone == current.zone)
            && let Some(departed) = ctx
                .get_tagged_all(ironsmith_core::tag::pre_move_history_tag(tag))
                .and_then(|history| {
                    history.iter().find(|before| {
                        before.zone != current.zone
                            && (before.stable_id == current.stable_id
                                || self
                                    .game
                                    .current_object_id_after_zone_change(before.object_id)
                                    == Some(current.object_id)
                                || self
                                    .game
                                    .zone_change_result_ids(before.object_id)
                                    .contains(&current.object_id))
                    })
                })
        {
            return property.snapshot(departed).ok_or_else(|| missing("had"));
        }
        // A tagged object that left its zone is read from its last known
        // information before any live lookup, which can no longer find it
        // (CR 608.2h).
        if let Some(snapshot) = tagged_lki_when_object_left(self.game, ctx, spec) {
            return property.snapshot(snapshot).ok_or_else(|| missing("had"));
        }
        let tagged = if let ChooseSpec::Tagged(tag) = spec.base() {
            ctx.get_tagged(tag)
        } else {
            None
        };
        let id = resolve_primary_object_from_value_spec(self.game, spec, ctx)?;
        if let Some(object) = self.game.object(id) {
            // CR 107.2 / 208.3. A tagged noncreature permanent (for
            // example, a kindred enchantment) may legally cause a trigger
            // that asks for its power. Missing objects still error below.
            if property.is_power_or_toughness()
                && object.zone == crate::zone::Zone::Battlefield
                && !self.game.current_is_creature(id)
            {
                return Ok(0);
            }
            property
                .live(self.game, object)
                .ok_or_else(|| missing("has"))
        } else if let Some(snapshot) = tagged.or_else(|| object_lki_snapshot(ctx, id)) {
            property.snapshot(snapshot).ok_or_else(|| missing("had"))
        } else {
            Err(ExecutionError::ObjectNotFound(id))
        }
    }
}

impl EvaluationContext<'_, '_> {
    pub(super) fn unavailable<T>(
        &self,
        value: &Value,
        execution_reason: &str,
        layer_reason: &str,
    ) -> Result<T, ExecutionError> {
        match self.mode {
            Mode::Execution(_) => Err(ExecutionError::UnresolvableValue(execution_reason.into())),
            Mode::Continuous(layer) => layer.unsupported(value, layer_reason),
        }
    }
    pub(super) fn matching_player_ids(&self, filter: &PlayerFilter) -> Vec<PlayerId> {
        match self.mode {
            Mode::Execution(ctx) => {
                let filter_ctx = ctx.filter_context(self.game);
                self.game
                    .players
                    .iter()
                    .filter(|p| {
                        p.is_in_game()
                            && crate::filter::player_filter_matches_game(
                                filter,
                                p.id,
                                self.game,
                                &filter_ctx,
                            )
                    })
                    .map(|p| p.id)
                    .collect()
            }
            Mode::Continuous(layer) => layer.matching_players(filter),
        }
    }
    pub(super) fn library_player_ids(
        &self,
        value: &Value,
        filter: &PlayerFilter,
    ) -> Result<Vec<PlayerId>, ExecutionError> {
        match self.mode {
            Mode::Execution(ctx) => Ok(vec![resolve_player_filter(self.game, filter, ctx)?]),
            Mode::Continuous(layer) => Ok(layer.players(value, filter)),
        }
    }
    pub(super) fn controlled_object_count(&self, filter: &ObjectFilter, player: PlayerId) -> usize {
        match self.mode {
            Mode::Execution(ctx) => {
                count_matching_objects_for_player(self.game, filter, player, ctx)
            }
            Mode::Continuous(layer) => layer.controlled_object_count(filter, player),
        }
    }
    pub(super) fn add_spell_metric(&self, total: i64, value: i64) -> Result<i64, ExecutionError> {
        Ok(total.saturating_add(value))
    }
    pub(super) fn tagged_spell_id(
        &self,
        value: &Value,
        tag: &crate::tag::TagKey,
    ) -> Result<ObjectId, ExecutionError> {
        match self.mode {
            Mode::Execution(ctx) => ctx.get_tagged(tag.as_str()).map(|snapshot| snapshot.object_id).ok_or_else(|| ExecutionError::UnresolvableValue(format!("DamageDealtThisTurnByTaggedSpellCast requires tagged spell snapshot '{tag}'"))),
            Mode::Continuous(layer) => Ok(self.game.object(self.source).and_then(|object| object.cast_tagged_objects.get(tag)).and_then(|snapshots| snapshots.first()).unwrap_or_else(|| layer.unsupported(value, "tagged spell cast is not retained on the continuous-effect source")).object_id),
        }
    }
}

#[cfg(test)]
mod referenced_kicker_count_tests {
    use super::*;
    #[test]
    fn counts_both_kicker_kinds_but_never_wraps_out_of_value_range() {
        let mut paid = crate::cost::OptionalCostsPaid::default();
        paid.costs = vec![
            ("Kicker".into(), 1),
            ("Multikicker".into(), 3),
            ("Buyback".into(), 7),
        ];
        assert_eq!(checked_kicker_count(&paid), Some(4));
        paid.costs[1].1 = i32::MAX as u32;
        assert_eq!(checked_kicker_count(&paid), Some(i32::MAX));
        paid.costs[1].1 = u32::MAX;
        assert_eq!(checked_kicker_count(&paid), Some(i32::MAX));
    }
}

#[cfg(test)]
mod aggregate_life_scope_tests {
    use super::*;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::ids::CardId;
    use crate::types::CardType;
    #[test]
    fn team_scoped_life_aggregates_agree_in_resolution_and_continuous_contexts() {
        let mut game = GameState::new(
            vec![
                "Alice".into(),
                "Teammate".into(),
                "Bob".into(),
                "Charlie".into(),
            ],
            41,
        );
        let [alice, teammate, bob, charlie] = std::array::from_fn(|i| game.players[i].id);
        game.restore_alternating_teams(
            vec![vec![alice, teammate], vec![bob, charlie]],
            vec![alice, bob, teammate, charlie],
            alice,
            crate::game_state::FreeForAllAttackOption::MultiplePlayers,
            None,
            false,
        )
        .unwrap();
        let card = CardBuilder::new(CardId::new(), "Team life source")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(1, 1))
            .build();
        let source = game.create_object_from_card(&card, alice, Zone::Battlefield);
        for (player, life) in [(alice, 20), (teammate, 50), (bob, 10), (charlie, 12)] {
            game.write_life_total(player, life);
        }
        let check = |game: &GameState, controller: PlayerId, value: Value, expected: i32| {
            let ctx = ExecutionContext::new_default(source, controller);
            assert_eq!(
                super::super::resolve(&value, &EvaluationContext::execution_context(game, &ctx))
                    .unwrap(),
                expected
            );
            assert_eq!(
                crate::continuous::resolve_value_direct(
                    &value,
                    game.objects_map(),
                    &[],
                    &game.battlefield,
                    &std::collections::HashSet::new(),
                    source,
                    controller,
                    game
                ),
                expected
            );
        };
        check(
            &game,
            alice,
            Value::MaximumLifeTotal(PlayerFilter::Opponent),
            12,
        );
        check(&game, alice, Value::MaximumLifeTotal(PlayerFilter::Any), 50);
        check(
            &game,
            alice,
            Value::MaximumLifeTotal(PlayerFilter::Teammate),
            50,
        );
        check(
            &game,
            alice,
            Value::MaximumLifeTotal(PlayerFilter::Excluding {
                base: Box::new(PlayerFilter::Any),
                excluded: Box::new(PlayerFilter::Opponent),
            }),
            50,
        );
        check(
            &game,
            alice,
            Value::CountPlayersBelowHalfStartingLifeTotal(PlayerFilter::Opponent),
            2,
        );
        game.write_life_total(teammate, 5);
        check(
            &game,
            alice,
            Value::CountPlayersBelowHalfStartingLifeTotal(PlayerFilter::Opponent),
            2,
        );
        check(
            &game,
            alice,
            Value::CountPlayersBelowHalfStartingLifeTotal(PlayerFilter::Any),
            4,
        );
        check(
            &game,
            bob,
            Value::MaximumLifeTotal(PlayerFilter::Opponent),
            20,
        );
        check(
            &game,
            bob,
            Value::CountPlayersBelowHalfStartingLifeTotal(PlayerFilter::Opponent),
            2,
        );
    }
}

#[cfg(test)]
mod known_noncreature_source_tests {
    use super::*;

    #[test]
    fn source_statistics_use_known_zero_after_type_loss_live_departed_or_phased() {
        for mode in 0..3 {
            let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
            let player = PlayerId::from_index(0);
            let source = game.create_object_from_definition(
                &crate::cards::CardDefinitionBuilder::new(crate::CardId::new(), "Printed creature")
                    .card_types(vec![CardType::Creature])
                    .power_toughness(crate::card::PowerToughness::fixed(7, 9))
                    .build(),
                player,
                Zone::Battlefield,
            );
            crate::effects::execute_effect(
                &mut game,
                &crate::effect::Effect::new(crate::effects::ApplyContinuousEffect::new(
                    crate::continuous::EffectTarget::Specific(source),
                    crate::continuous::Modification::SetCardTypes(vec![CardType::Artifact]),
                    crate::effect::Until::EndOfTurn,
                )),
                &mut ExecutionContext::new_default(source, player),
            )
            .unwrap();
            assert!(!game.current_is_creature(source));
            if mode == 1 {
                crate::effects::execute_effect(
                    &mut game,
                    &crate::effect::Effect::exile(ChooseSpec::SpecificObject(source)),
                    &mut ExecutionContext::new_default(source, player),
                )
                .unwrap();
            } else if mode == 2 {
                game.phase_out(source);
            }
            let mut ctx = ExecutionContext::new_default(source, player);
            if mode != 0 {
                ctx.source_snapshot = game
                    .turn_store
                    .turn_history
                    .source_last_known_snapshot(source)
                    .cloned();
                assert!(ctx.source_snapshot.is_some());
            }
            for value in [
                Value::SourcePower,
                Value::SourceToughness,
                Value::PowerOf(Box::new(ChooseSpec::Source)),
                Value::BasePowerOf(Box::new(ChooseSpec::Source)),
                Value::ToughnessOf(Box::new(ChooseSpec::Source)),
            ] {
                assert_eq!(
                    crate::effects::helpers::resolve_value(&game, &value, &ctx).unwrap(),
                    0,
                    "mode {mode}: {value:?} must not resurrect printed statistics"
                );
            }
        }
    }

    #[test]
    fn absent_source_evidence_and_missing_creature_statistics_remain_errors() {
        let game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let player = PlayerId::from_index(0);
        let source = ObjectId(997);
        let mut ctx = ExecutionContext::new_default(source, player);
        assert!(crate::effects::helpers::resolve_value(&game, &Value::SourcePower, &ctx).is_err());
        let mut snapshot =
            ObjectSnapshot::for_testing(source, player, "Missing creature statistic");
        snapshot.card_types = vec![CardType::Creature];
        snapshot.power = None;
        ctx.source_snapshot = Some(snapshot);
        assert!(matches!(
            crate::effects::helpers::resolve_value(&game, &Value::SourcePower, &ctx),
            Err(ExecutionError::UnresolvableValue(_))
        ));
    }
}

#[cfg(test)]
mod qualified_player_count_tests {
    use super::*;

    #[test]
    fn counted_hand_advantage_matches_current_hands_and_team_opponents_in_both_contexts() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into(), "Teammate".into(), "Dan".into()], 20);
        let [alice, bob, teammate, dan] = std::array::from_fn(|index| game.players[index].id);
        game.restore_alternating_teams(vec![vec![alice, teammate], vec![bob, dan]],
            vec![alice, bob, teammate, dan], alice,
            crate::game_state::FreeForAllAttackOption::MultiplePlayers, None, false).unwrap();
        let card = crate::card::CardBuilder::new(crate::ids::CardId::new(), "Count witness")
            .card_types(vec![crate::types::CardType::Artifact]).build();
        let source = game.create_object_from_card(&card, alice, Zone::Battlefield);
        for (owner, size) in [(alice, 2), (bob, 3), (teammate, 7), (dan, 2)] {
            for _ in 0..size { game.create_object_from_card(&card, owner, Zone::Hand); }
        }
        let count = Value::CountPlayers(PlayerFilter::CardsInHandAtLeastMoreThanYou {
            base: Box::new(PlayerFilter::Opponent), count: 1,
        });
        let check = |game: &GameState, expected| {
            let ctx = ExecutionContext::new_default(source, alice);
            assert_eq!(super::super::resolve(&count, &EvaluationContext::execution_context(game, &ctx)).unwrap(), expected);
            assert_eq!(crate::continuous::resolve_value_direct(&count, game.objects_map(), &[], &game.battlefield,
                &std::collections::HashSet::new(), source, alice, game), expected);
        };
        check(&game, 1);
        let discarded = game.player(bob).unwrap().hand[0];
        game.move_object_by_effect(discarded, Zone::Graveyard);
        check(&game, 0);
        game.create_object_from_card(&card, dan, Zone::Hand);
        check(&game, 1);
        let discarded = game.player(alice).unwrap().hand[0];
        game.move_object_by_effect(discarded, Zone::Graveyard);
        check(&game, 2);
    }
}
