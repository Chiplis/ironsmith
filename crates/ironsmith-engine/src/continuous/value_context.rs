use super::*;

fn filter_is_pure_zone_owner(filter: &ObjectFilter) -> bool {
    if !matches!(
        filter.zone,
        Some(Zone::Graveyard | Zone::Hand | Zone::Library | Zone::Exile | Zone::Command)
    ) {
        return false;
    }
    let mut normalized = (**filter).clone();
    normalized.zone = None;
    normalized.owner = None;
    normalized.union_surface = normalized.union_surface.with_explicit_card_noun(false);
    normalized == ironsmith_core::filter_model::ObjectFilterFields::default()
}

fn filter_may_read_pt(filter: &ObjectFilter) -> bool {
    filter.uses_power_or_toughness_characteristics()
        || filter.modified
        || filter.has_selection_set_constraint()
        || !filter.tagged_constraints.is_empty()
        || !filter.characteristic_relations.is_empty()
        || filter.could_be_targeted_by.is_some()
        || filter.not_targeted_by_ability_from.is_some()
        || filter.would_act_on.is_some()
        || filter.controller_controls.is_some()
        || filter.castable_face_match
        || !filter.any_of.is_empty()
}

fn effect_target_may_read_pt(target: &EffectTarget) -> bool {
    match target {
        EffectTarget::Filter(filter) => filter_may_read_pt(filter),
        EffectTarget::AllPermanents
        | EffectTarget::AllCreatures
        | EffectTarget::Specific(_)
        | EffectTarget::Source
        | EffectTarget::AttachedTo(_) => false,
    }
}

/// Drop `Layer::PowerToughness` effects when evaluating a count filter that
/// cannot read P/T and no earlier-layer effect has a condition or target that
/// can read P/T. This breaks mutual recursion between P/T CDAs (e.g.
/// Cruel Somnophage / Consuming Aberration / Psychosis Crawler).
fn non_pt_effects_for_count(
    filter: &ObjectFilter,
    effects: &[ContinuousEffect],
) -> Option<Vec<ContinuousEffect>> {
    if filter_may_read_pt(filter) {
        return None;
    }
    if !effects
        .iter()
        .any(|e| e.modification.layer() == Layer::PowerToughness)
    {
        return None;
    }
    if effects.iter().any(|e| {
        e.modification.layer() != Layer::PowerToughness
            && (e.condition.as_ref().is_some_and(|c| {
                crate::dependency::condition_could_be_affected_by(
                    c,
                    &Modification::ModifyPower(0),
                )
            }) || effect_target_may_read_pt(&e.applies_to))
    }) {
        return None;
    }
    Some(
        effects
            .iter()
            .filter(|e| e.modification.layer() < Layer::PowerToughness)
            .cloned()
            .collect(),
    )
}

#[derive(Clone, Copy)]
pub(crate) struct LayerValueContext<'a, 'game> {
    pub calculation: &'a CalculationContext<'game>,
    pub source: ObjectId,
    pub controller: PlayerId,
    pub numeric_origin: Option<&'a crate::continuous::AbilityOrigin>,
    direct_counts: Option<(&'a [ContinuousEffect], &'a HashSet<ObjectId>)>,
}

impl<'a, 'game> LayerValueContext<'a, 'game> {
    pub fn new(
        calculation: &'a CalculationContext<'game>,
        source: ObjectId,
        controller: PlayerId,
    ) -> Self {
        Self {
            calculation,
            source,
            controller,
            direct_counts: None,
            numeric_origin: None,
        }
    }
    pub fn direct(
        calculation: &'a CalculationContext<'game>,
        source: ObjectId,
        controller: PlayerId,
        effects: &'a [ContinuousEffect],
        commanders: &'a HashSet<ObjectId>,
    ) -> Self {
        Self {
            calculation,
            source,
            controller,
            direct_counts: Some((effects, commanders)),
            numeric_origin: None,
        }
    }
    pub fn with_numeric_origin(mut self,origin:Option<&'a crate::continuous::AbilityOrigin>)->Self{
        self.numeric_origin=origin;self
    }
    pub fn filter_context(&self) -> crate::filter::FilterContext {
        continuous_filter_context(self.calculation.game, self.controller, self.source)
    }
    /// Filter context for a count that may compare against "it", the object
    /// the continuous effect is currently modifying ("each other creature
    /// that shares a creature type with it", Coat of Arms). The affected
    /// object is bound with its in-progress layered subtypes so changeling
    /// and other type-changing effects already applied are respected.
    fn filter_context_for_count(&self, filter: &ObjectFilter) -> crate::filter::FilterContext {
        let mut filter_ctx = self.filter_context();
        // Static counts use Target for the affected object, independently of
        // the ability's source. Keep "you" bound to the source controller.
        use crate::target::ObjectRef;
        let recipient_relative_player = [filter.controller.as_ref(), filter.owner.as_ref()].into_iter().any(|player| {
            matches!(player, Some(PlayerFilter::ControllerOf(ObjectRef::Target)
                | PlayerFilter::OwnerOf(ObjectRef::Target)))
        });
        // "For each other creature" (including named creature types)
        // excludes each anthem recipient, even when its source is a
        // noncreature. An explicit source reference stays source-relative.
        let other_creature = filter.other
            && filter.source_surface.is_none()
            && (filter.card_types == [CardType::Creature]
                || filter.subtypes.iter().any(|subtype| subtype.is_creature_type()));
        if (recipient_relative_player || other_creature)
            && let Some(recipient) = self.calculation.game.object(self.calculation.current_object)
        {
            let mut snapshot = ObjectSnapshot::from_object(recipient, self.calculation.game);
            if let Some(chars) = in_progress_characteristics(self.calculation.game, recipient.id) {
                snapshot.controller = chars.controller;
            }
            filter_ctx.target_objects = vec![snapshot];
        }
        let it = TagKey::from("__it__");
        if filter
            .tagged_constraints
            .iter()
            .any(|constraint| constraint.tag == it)
            && !filter_ctx.tagged_objects.contains_key(&it)
            && let Some(object) = self.calculation.game.object(self.calculation.current_object)
        {
            let mut snapshot = ObjectSnapshot::from_object(object, self.calculation.game);
            if let Some(chars) = in_progress_characteristics(self.calculation.game, object.id) {
                snapshot.name = chars.name.to_string();
                snapshot.other_face_name = chars.alternate_name().map(str::to_string);
                snapshot.all_nonlegendary_creature_names =
                    crate::filter::ObjectNames::layered(object, &chars, self.calculation.game).creature_names;
                snapshot.subtypes = chars.subtypes.to_vec();
                snapshot.card_types = chars.card_types.to_vec();
            }
            filter_ctx.tagged_objects.insert(it, vec![snapshot]);
        }
        filter_ctx
    }
    /// A permanent candidate of a directly evaluated count, from one pass
    /// over the board shared by every candidate of that count. Each candidate
    /// otherwise took a one-object pass of its own, dependency baselines
    /// included, and a candidate with a count of its own (two domain
    /// creatures) nested those passes inside each other.
    fn board_candidate(
        &self,
        board: &mut Option<HashMap<ObjectId, CalculatedCharacteristics>>,
        object: &Object,
        candidates: &[ObjectId],
    ) -> Option<CalculatedCharacteristics> {
        let (effects, commanders) = self.direct_counts?;
        let ctx = self.calculation;
        if characteristics_calculation_in_progress(ctx.game, object.id) {
            return None;
        }
        let calc_board = || {
            // The count's own candidates ride along: cards in a graveyard or
            // in exile otherwise each rebuilt the dependency baseline.
            let mut ids: Vec<ObjectId> = ctx
                .battlefield
                .iter()
                .copied()
                .filter(|&id| !ctx.game.is_phased_out(id))
                .chain(candidates.iter().copied().filter(|id| !ctx.battlefield.contains(id)))
                .filter(|&id| !characteristics_calculation_in_progress(ctx.game, id))
                .collect();
            ids.sort_unstable();
            ids.dedup();
            if ids.len() < 2 {
                return HashMap::new();
            }
            calculate_characteristics_batch_with_effects(
                &ids,
                ctx.objects,
                effects,
                ctx.battlefield,
                commanders,
                ctx.game,
            )
        };
        if board.is_none()
            && std::ptr::eq(ctx.objects, ctx.game.objects_map())
            && let Some(hit) = board_characteristics_memo_get_or_insert(ctx.game, object.id, calc_board)
        {
            return Some(hit.as_ref().clone());
        }
        let board = board.get_or_insert_with(calc_board);
        board.get(&object.id).cloned()
    }
    pub fn count(&self, filter: &ObjectFilter) -> i32 {
        let ctx = self.calculation;
        let filter_ctx = self.filter_context_for_count(filter);
        let Some((effects, commanders)) = self.direct_counts else {
            return count_filter_matches(self.controller, filter, ctx, &filter_ctx);
        };
        if let Some(count) = count_retained_tagged_snapshot_matches(self.controller, filter, ctx.game, &filter_ctx) {
            return count;
        }
        // Pure zone/owner counts (e.g. "cards in your hand", "cards in
        // opponents' graveyards") never depend on layer calculations.
        if filter_is_pure_zone_owner(filter) {
            let mut count = 0i32;
            for_each_filter_candidate(ctx, filter, self.controller, Some(self.source), |object| {
                if filter
                    .owner
                    .as_ref()
                    .is_none_or(|owner| owner.matches_player(object.owner, &filter_ctx))
                {
                    count = count.saturating_add(1);
                }
            });
            return count;
        }
        let mut count = 0i32;
        let set_constrained = filter.has_selection_set_constraint();
        let mut members = Vec::new();
        let mut board = None;
        let mut candidates = Vec::new();
        for_each_filter_candidate(ctx, filter, self.controller, Some(self.source), |object| {
            candidates.push(object.id);
        });
        if let Some(non_pt_effects) = non_pt_effects_for_count(filter, effects) {
            let mut non_pt_board: Option<HashMap<ObjectId, CalculatedCharacteristics>> = None;
            for &id in &candidates {
                let Some(object) = ctx.objects.get(&id) else {
                    continue;
                };
                let mut handle_chars = |chars: &CalculatedCharacteristics| {
                    if filter_matches_with_characteristics_in_context(
                        filter,
                        object,
                        chars,
                        ctx.game,
                        &filter_ctx,
                    ) {
                        count = count.saturating_add(1);
                    }
                };
                if characteristics_calculation_in_progress(ctx.game, id)
                    && with_in_progress_characteristics(ctx.game, id, &mut handle_chars).is_some()
                {
                    continue;
                }
                if std::ptr::eq(ctx.objects, ctx.game.objects_map())
                    && let Some(chars) = ctx.game.cached_characteristics_for_effects(id, effects)
                {
                    handle_chars(chars.as_ref());
                    continue;
                }
                let map = non_pt_board.get_or_insert_with(|| {
                    let mut ids: Vec<ObjectId> = candidates
                        .iter()
                        .copied()
                        .filter(|&id| !characteristics_calculation_in_progress(ctx.game, id))
                        .collect();
                    ids.sort_unstable();
                    ids.dedup();
                    if ids.is_empty() {
                        HashMap::new()
                    } else {
                        calculate_characteristics_batch_with_effects(
                            &ids,
                            ctx.objects,
                            &non_pt_effects,
                            ctx.battlefield,
                            commanders,
                            ctx.game,
                        )
                    }
                });
                if let Some(chars) = map.get(&id) {
                    handle_chars(chars);
                }
            }
            return count;
        }
        for &id in &candidates {
            let Some(object) = ctx.objects.get(&id) else {
                continue;
            };
            let mut handle_chars = |chars: &CalculatedCharacteristics| {
                if filter_matches_with_characteristics_in_context(
                    filter,
                    object,
                    chars,
                    ctx.game,
                    &filter_ctx,
                ) {
                    count = count.saturating_add(1);
                    if set_constrained {
                        members.push(crate::static_abilities::SetMember::layered(object, chars));
                    }
                }
            };
            if characteristics_calculation_in_progress(ctx.game, id)
                && with_in_progress_characteristics(ctx.game, id, &mut handle_chars).is_some()
            {
                continue;
            }
            if std::ptr::eq(ctx.objects, ctx.game.objects_map())
                && let Some(chars) = ctx.game.cached_characteristics_for_effects(id, effects)
            {
                handle_chars(chars.as_ref());
                continue;
            }
            if let Some(chars) = self
                .board_candidate(&mut board, object, &candidates)
                .or_else(|| {
                    calculate_characteristics_with_effects_simple(
                        id,
                        ctx.objects,
                        effects,
                        ctx.battlefield,
                        commanders,
                        ctx.game,
                    )
                })
            {
                handle_chars(&chars);
            }
        }
        if set_constrained {
            return i32::try_from(crate::static_abilities::set_constrained_member_count(
                filter, members,
            ))
            .unwrap_or(i32::MAX);
        }
        count
    }
    // Greatest-count and other aggregate leaves have always used the contextual
    // path, even when reached through the direct evaluator.
    pub fn aggregate_count(&self, filter: &ObjectFilter) -> i32 {
        count_filter_matches(self.controller, filter, self.calculation, &self.filter_context())
    }
    pub fn shared_creature_count(&self, filter: &ObjectFilter) -> i32 {
        greatest_shared_creature_type_count_for_filter(
            self.calculation,
            filter,
            self.controller,
            self.source,
        )
    }
    pub fn visit_layered(
        &self,
        filter: &ObjectFilter,
        visitor: impl FnMut(&Object, &CalculatedCharacteristics),
    ) {
        let Some((effects, _)) = self.direct_counts else {
            return for_each_matching_continuous_object(
                self.calculation,
                filter,
                self.controller,
                self.source,
                visitor,
            );
        };
        // Evaluated against the clean state's own effects, a candidate's
        // characteristics are what the cache already holds. A domain count on
        // a card outside the battlefield otherwise reran a one-object pass,
        // dependency baseline included, for every permanent it looked at.
        let ctx = self.calculation;
        let mut visitor = visitor;
        let mut board = None;
        let mut candidates = Vec::new();
        for_each_filter_candidate(ctx, filter, self.controller, Some(self.source), |object| candidates.push(object.id));
        for_each_filter_candidate(ctx, filter, self.controller, Some(self.source), |object| {
            let cached = if characteristics_calculation_in_progress(ctx.game, object.id)
                || !std::ptr::eq(ctx.objects, ctx.game.objects_map())
            {
                None
            } else {
                ctx.game.cached_characteristics_for_effects(object.id, effects)
            };
            let owned;
            let chars: &CalculatedCharacteristics = match &cached {
                Some(chars) => chars,
                None => {
                    let Some(chars) = self
                        .board_candidate(&mut board, object, &candidates)
                        .or_else(|| {
                            ctx.effects.calculate_characteristics(
                                object.id,
                                ctx.objects,
                                ctx.battlefield,
                                ctx.game,
                            )
                        })
                    else {
                        return;
                    };
                    owned = chars;
                    &owned
                }
            };
            if filter_matches_with_characteristics(
                filter,
                object,
                chars,
                ctx.game,
                self.controller,
                self.source,
            ) {
                visitor(object, chars);
            }
        });
    }
    /// Numeric aggregates have an explicit empty-set identity, unlike a
    /// scalar player reference that must designate an available player.
    pub fn aggregate_players(&self, filter: &PlayerFilter) -> Vec<PlayerId> {
        super::layer_resolution::continuous_value_players(
            self.calculation,
            filter,
            self.controller,
            self.source,
        )
    }
    pub fn players(&self, value: &Value, filter: &PlayerFilter) -> Vec<PlayerId> {
        required_continuous_value_players(
            value,
            self.calculation,
            filter,
            self.controller,
            self.source,
        )
    }
    pub fn filtered_players(&self, filter: &PlayerFilter) -> Vec<PlayerId> {
        let filter_ctx = self.filter_context();
        self.calculation
            .game
            .players
            .iter()
            .filter(|p| p.is_in_game() && self.calculation.game.player_is_within_source_range(self.controller, p.id, Some(self.source)) && filter.matches_player(p.id, &filter_ctx))
            .map(|p| p.id)
            .collect()
    }
    pub fn unsupported(&self, value: &Value, reason: &str) -> ! {
        unsupported_continuous_value(value, reason)
    }

    pub fn party_size(&self, value: &Value, player_filter: &PlayerFilter) -> i32 {
        let ctx = self.calculation;
        self.players(value, player_filter)
            .into_iter()
            .map(|player| {
                // Read the layer calculation's current characteristics, avoiding a
                // fresh GameState query that could recurse into this same value.
                crate::party::party_size_from_roles(ctx.battlefield.iter().filter_map(|id| {
                    // CR 702.26b: phased-out permanents are treated as though
                    // they don't exist.
                    if ctx.game.is_phased_out(*id) {
                        return None;
                    }
                    let chars = ctx.effects.calculate_characteristics(
                        *id,
                        ctx.objects,
                        ctx.battlefield,
                        ctx.game,
                    )?;
                    if chars.controller != player || !chars.card_types.contains(&CardType::Creature)
                    {
                        return None;
                    }
                    Some(crate::party::PARTY_ROLES.iter().enumerate().fold(
                        0u8,
                        |roles, (index, role)| {
                            roles
                                | if chars.subtypes.contains(role) {
                                    1 << index
                                } else {
                                    0
                                }
                        },
                    ))
                }))
            })
            .sum()
    }

    pub fn mana_symbols_in_mana_cost_of(
        &self,
        _value: &Value,
        spec: &Box<ChooseSpec>,
        color: &Color,
    ) -> i32 {
        let ctx = self.calculation;
        let controller = self.controller;
        let source = self.source;
        {
            let count_symbols = |chars: &CalculatedCharacteristics| {
                chars.mana_cost.as_deref().map_or(0, |cost| crate::targeting::mana_symbols_of_color(cost, *color))
            };
            if matches!(spec.unhinted(), ChooseSpec::Iterated)
                && let Some(chars) = in_progress_characteristics(ctx.game, ctx.current_object)
            {
                return count_symbols(&chars);
            }
            if let ChooseSpec::All(filter) = spec.unhinted() {
                let mut total = 0i32;
                for_each_matching_continuous_object(
                    ctx,
                    filter,
                    controller,
                    source,
                    |_, chars| total = total.saturating_add(count_symbols(chars)),
                );
                total
            } else {
                object_for_value_spec(spec, ctx, source)
                    .and_then(|object| ctx.effects.calculate_characteristics(object.id, ctx.objects, ctx.battlefield, ctx.game))
                    .map_or(0, |chars| count_symbols(&chars))
            }
        }
    }

    pub fn mana_from_source_spent_to_cast_this_spell(
        &self,
        _value: &Value,
        source_filter: &ObjectFilter,
    ) -> i32 {
        let ctx = self.calculation;
        let controller = self.controller;
        let source = self.source;
        {
            let filter_ctx = continuous_filter_context(ctx.game, controller, source);
            ctx.game
                .object(source)
                .and_then(|object| {
                    object
                        .cast_tagged_objects
                        .get(ironsmith_core::MANA_SOURCES_SPENT_TO_CAST_TAG)
                })
                .map(|snapshots| {
                    snapshots
                        .iter()
                        .filter(|snapshot| {
                            source_filter.matches_snapshot(snapshot, &filter_ctx, ctx.game)
                        })
                        .count() as i32
                })
                .unwrap_or(0)
        }
    }

    pub fn named_action_count(&self,spec:&ChooseSpec,label:&str,this_turn:bool)->Result<i64,crate::effects::ExecutionError> {
        Ok(object_for_value_spec(spec,self.calculation,self.source).map(|object|
            i64::from(self.calculation.game.named_action_count(object.id,label,this_turn))).unwrap_or(0))
    }
    pub fn counters_on_source(&self, _value: &Value, counter_type: &CounterType) -> i64 {
        let ctx = self.calculation;
        let source = self.source;
        ctx.objects
            .get(&source)
            .map(|o| i64::from(o.counters.get(counter_type).copied().unwrap_or(0)))
            .unwrap_or(0)
    }
    pub fn counters_on(
        &self,
        _value: &Value,
        spec: &Box<ChooseSpec>,
        counter_type: &Option<CounterType>,
    ) -> Result<i64, crate::effects::ExecutionError> {
        let ctx = self.calculation;
        let controller = self.controller;
        let source = self.source;
        let counter_total = |object: &Object| match counter_type {
            Some(counter_type) => Ok(i64::from(object.counters.get(counter_type).copied().unwrap_or(0))),
            None => object.counters.values().try_fold(0i64, |sum, count|
                checked_counter_total(sum, i64::from(*count))),
        };

        if let ChooseSpec::All(filter) = spec.unhinted() {
            let filter_ctx = continuous_filter_context(ctx.game, controller, source);
            let mut total = Ok(0i64);
            for_each_filter_candidate(ctx, filter, self.controller, Some(self.source), |object| {
                let subtotal = match &total { Ok(value) => *value, Err(_) => return };
                let matches = ctx.effects.calculate_characteristics(
                    object.id, ctx.objects, ctx.battlefield, ctx.game,
                ).is_some_and(|chars| {
                    filter_matches_with_characteristics(
                        filter, object, &chars, ctx.game,
                        filter_ctx.you.unwrap_or(object.owner),
                        filter_ctx.source.unwrap_or(ctx.current_object),
                    )
                });
                if matches {
                    total = counter_total(object).and_then(|count| checked_counter_total(subtotal, count));
                }
            });
            total
        } else {
            object_for_value_spec(spec, ctx, source).map(counter_total).unwrap_or(Ok(0))
        }
    }

}
/// Keep counter cardinalities wide until their consumer narrows them. Game
/// quantities saturate: a multi-object sum clamps at the wide range.
fn checked_counter_total(total: i64, count: i64) -> Result<i64, crate::effects::ExecutionError> {
    Ok(total.saturating_add(count))
}

fn object_for_value_spec<'a>(
    spec: &ChooseSpec,
    ctx: &'a CalculationContext<'_>,
    source: ObjectId,
) -> Option<&'a Object> {
    match spec.base() {
        ChooseSpec::Iterated => ctx.objects.get(&ctx.current_object).map(|object| &**object),
        ChooseSpec::Source => ctx.objects.get(&source).map(|object| &**object),
        ChooseSpec::SpecificObject(object_id) => ctx.objects.get(object_id).map(|object| &**object),
        _ => None,
    }
}

impl LayerValueContext<'_, '_> {
    pub fn source_number(
        &self,
        property: crate::effects::helpers::value_eval::NumericProperty,
    ) -> i32 {
        self.number_at(self.source, property)
    }
    pub fn object_number(
        &self,
        spec: &ChooseSpec,
        property: crate::effects::helpers::value_eval::NumericProperty,
    ) -> i32 {
        // "the exiled card's mana value/power" on a static ability (Idris,
        // Soul of the TARDIS; Phyrexian Ingester): the cards currently
        // exiled with this source (CR 607.2a); several sum (CR 607.3), none
        // is zero.
        if let ChooseSpec::Tagged(tag) = spec.base()
            && tag.as_str() == crate::tag::SOURCE_EXILED_TAG
        {
            let game = self.calculation.game;
            return game
                .get_exiled_with_source_links(self.source)
                .iter()
                .filter(|id| {
                    game.object(**id)
                        .is_some_and(|object| object.zone == crate::zone::Zone::Exile)
                })
                .fold(0i32, |total, id| {
                    if !property.is_power_or_toughness() {
                        return total.saturating_add(self.number_at(*id, property));
                    }
                    let filter = ObjectFilter::specific(*id).in_zone(crate::zone::Zone::Exile);
                    let mut number = 0;
                    self.visit_layered(&filter, |_, chars| number = property.characteristics(chars).unwrap_or(0));
                    total.saturating_add(number)
                });
        }
        object_for_value_spec(spec, self.calculation, self.source)
            .map(|object| self.number_at(object.id, property))
            .unwrap_or(0)
    }
    fn number_at(
        &self,
        id: ObjectId,
        property: crate::effects::helpers::value_eval::NumericProperty,
    ) -> i32 {
        use crate::effects::helpers::value_eval::NumericProperty;
        let ctx = self.calculation;
        if matches!(property, NumericProperty::ManaValue) {
            let Some(object) = ctx.objects.get(&id) else {
                return 0;
            };
            // Layer-1 copies, face-down values and linked-face rules are
            // already present in the in-progress view at the P/T layer.
            // Reading the printed object here loses that mana cost.
            return in_progress_characteristics(ctx.game, id)
                .or_else(|| {
                    ctx.effects.calculate_characteristics(
                        id,
                        ctx.objects,
                        ctx.battlefield,
                        ctx.game,
                    )
                })
                .map_or_else(
                    || crate::filter::object_mana_value_for_filter(object),
                    |chars| crate::filter::calculated_mana_value_for_filter(object, &chars),
                );
        }
        if matches!(
            property,
            NumericProperty::ManaSpent | NumericProperty::KickerCount
        ) {
            return ctx
                .objects
                .get(&id)
                .and_then(|object| property.raw(object))
                .unwrap_or(0);
        }
        in_progress_characteristics(ctx.game, id)
            .and_then(|chars| property.characteristics(&chars))
            .or_else(|| {
                ctx.effects
                    .calculate_characteristics(id, ctx.objects, ctx.battlefield, ctx.game)
                    .and_then(|chars| property.characteristics(&chars))
            })
            .or_else(|| ctx.objects.get(&id).and_then(|object| property.raw(object)))
            .unwrap_or(0)
    }
}

impl LayerValueContext<'_, '_> {
    pub fn matching_players(&self, filter: &PlayerFilter) -> Vec<PlayerId> {
        continuous_value_players(self.calculation, filter, self.controller, self.source)
    }
    pub fn controlled_object_count(&self, filter: &ObjectFilter, player: PlayerId) -> usize {
        let mut filter = filter.clone();
        filter.controller = Some(PlayerFilter::Specific(player));
        count_filter_matches(self.controller, &filter, self.calculation, &self.filter_context()) as usize
    }
}
