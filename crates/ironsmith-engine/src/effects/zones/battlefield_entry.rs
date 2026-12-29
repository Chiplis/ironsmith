use crate::effects::ExecutionContext;
use crate::effects::ExecutionError;
use crate::effects::helpers::resolve_value;
#[cfg(test)]
use crate::events::EnterBattlefieldEvent;
use crate::filter::ObjectFilterExt as _;
use crate::game_state::GameState;
use crate::ids::{ObjectId, PlayerId};
use crate::provenance::ProvNodeId;
use crate::triggers::TriggerEvent;
use crate::zone::Zone;

/// Controller policy when an object enters the battlefield.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BattlefieldEntryController {
    /// CR 110.2b. Use the spell's current controller for admission and
    /// ordering, and its original controller beneath continuing layer-2 effects.
    ResolvingSpell,
    Preserve,
    Owner,
    Specific(PlayerId),
}

/// Original entry verdict and all deferred instructions. The enclosing effect
/// finishes authored links/combat state and the whole original batch before
/// executing these programs through `finish_battlefield_entry_receipts`.
#[derive(Debug, Clone)]
#[must_use = "retain and finish every entry receipt after the original batch"]
pub(crate) struct BattlefieldEntryReceipt {
    pub outcome: BattlefieldEntryOutcome,
    pub(crate) entry_attachment: Option<crate::effect::EntryAttachmentChoice>,
    original_object: ObjectId,
    published_outputs: Vec<crate::effects::PublishedEffectOutputs>,
    zone_receipt: crate::events::processing::PreparedEventOutcome<super::AppliedZoneChange>,
}

impl BattlefieldEntryReceipt {
    pub(crate) fn into_zone_receipt(
        self,
    ) -> (
        ObjectId,
        crate::events::processing::PreparedEventOutcome<super::AppliedZoneChange>,
    ) {
        self.into_zone_receipt_with_outputs().0
    }

    /// The original movement and already-published programme results belong to
    /// the same retained entry. Receipt-only compatibility may discard views;
    /// rich owners must retain these genuine producer references.
    pub(crate) fn into_zone_receipt_with_outputs(
        self,
    ) -> (
        (
            ObjectId,
            crate::events::processing::PreparedEventOutcome<super::AppliedZoneChange>,
        ),
        Vec<crate::effects::PublishedEffectOutputs>,
    ) {
        (
            (self.original_object, self.zone_receipt),
            self.published_outputs,
        )
    }
}

pub(crate) fn finish_battlefield_entry_receipts(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    original: crate::effect::EffectOutcome,
    receipts: Vec<BattlefieldEntryReceipt>,
) -> Result<crate::effect::EffectOutcome, ExecutionError> {
    finish_battlefield_entry_receipts_with_outputs(game, ctx, original, receipts)
        .map(crate::effects::CompletedEffectOutputs::into_outcome)
}

pub(crate) fn finish_battlefield_entry_receipts_with_outputs<
    O: crate::effects::OriginalEffectOutput,
>(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    original: O,
    receipts: Vec<BattlefieldEntryReceipt>,
) -> Result<crate::effects::CompletedEffectOutputs, ExecutionError> {
    let mut published = Vec::new();
    let mut zone_receipts = Vec::with_capacity(receipts.len());
    for receipt in receipts {
        let (movement, packets) = receipt.into_zone_receipt_with_outputs();
        zone_receipts.push(movement);
        crate::effects::PublishedEffectOutputs::append_distinct(&mut published, packets);
    }
    let mut original = original.into_outputs();
    original.retain_published_references(published);
    super::finish_zone_change_receipts_with_outputs(game, ctx, original, zone_receipts)
}

/// Config for moving an object to the battlefield through ETB processing.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BattlefieldEntryOptions {
    /// The individual movement cause when a simultaneous instruction joins durations.
    pub cause_override: Option<crate::events::cause::EventCause>,
    /// Player instructed to put this object, independent of its recipient.
    pub putting_player: Option<PlayerId>,
    /// An instruction with an already chosen defender, such as ninjutsu.
    pub recorded_attack_target: Option<crate::combat_state::AttackTarget>,
    pub controller: BattlefieldEntryController,
    pub tapped: bool,
    pub transformed: bool,
    pub face_down: bool,
    pub face_down_form: Option<ironsmith_core::effect::FaceDownForm>,
    pub face_down_abilities: Vec<crate::ability::Ability>,
    /// Authored prospective characteristics, independent of the physical cards.
    pub entry_definition: Option<crate::cards::CardDefinition>,
    pub linked_face_mana_cost: Option<crate::mana::ManaCost>,
    /// Original physical cards that become one entering permanent.
    pub physical_components: Vec<ObjectId>,
    pub initial_counters: Vec<(crate::object::CounterType, u32)>,
    /// One-shot continuous modifications that define how this object enters.
    pub entry_modifications: Vec<crate::continuous::Modification>,
    /// The object or player the effect says this enters attached to ("...
    /// onto the battlefield attached to X"). An Aura then doesn't choose what
    /// to enchant (CR 303.4f).
    pub entry_attachment: Option<crate::object::AttachmentTarget>,
    /// Complete authored role; choose once against resolved prospective entry.
    pub entry_attachment_candidates: Option<Vec<crate::object::AttachmentTarget>>,
    /// An Aura spell becomes unattached if replacement makes it a non-Aura.
    pub entry_attachment_requires_aura: bool,
    /// An authored host may be undefined; that still forbids choosing another.
    pub entry_attachment_specified: bool,
    /// Restricts what an entering Aura may choose to enchant (CR 303.4f).
    pub entry_attachment_filter: Option<crate::filter::ObjectFilter>,
    /// Captured inputs supplied by the enclosing instruction to entry programs.
    pub entry_tagged_objects: std::collections::HashMap<crate::TagKey, Vec<crate::snapshot::ObjectSnapshot>>,
}

impl BattlefieldEntryOptions {
    pub(crate) fn preserve(tapped: bool) -> Self {
        Self {
            cause_override: None,
            putting_player: None,
            recorded_attack_target: None,
            controller: BattlefieldEntryController::Preserve,
            tapped,
            transformed: false,
            face_down: false,
            face_down_form: None,
            face_down_abilities: Vec::new(),
            entry_definition: None,
            linked_face_mana_cost: None,
            physical_components: Vec::new(),
            initial_counters: Vec::new(),
            entry_modifications: Vec::new(),
            entry_attachment: None,
            entry_attachment_candidates: None,
            entry_attachment_requires_aura: false,
            entry_attachment_specified: false,
            entry_attachment_filter: None,
            entry_tagged_objects: Default::default(),
        }
    }

    pub(crate) fn resolving_spell(tapped: bool) -> Self {
        Self { controller: BattlefieldEntryController::ResolvingSpell, ..Self::preserve(tapped) }
    }

    pub(crate) fn owner(tapped: bool) -> Self {
        Self {
            cause_override: None,
            putting_player: None,
            recorded_attack_target: None,
            controller: BattlefieldEntryController::Owner,
            tapped,
            transformed: false,
            face_down: false,
            face_down_form: None,
            face_down_abilities: Vec::new(),
            entry_definition: None,
            linked_face_mana_cost: None,
            physical_components: Vec::new(),
            initial_counters: Vec::new(),
            entry_modifications: Vec::new(),
            entry_attachment: None,
            entry_attachment_candidates: None,
            entry_attachment_requires_aura: false,
            entry_attachment_specified: false,
            entry_attachment_filter: None,
            entry_tagged_objects: Default::default(),
        }
    }

    pub(crate) fn specific(controller: PlayerId, tapped: bool) -> Self {
        Self {
            cause_override: None,
            putting_player: None,
            recorded_attack_target: None,
            controller: BattlefieldEntryController::Specific(controller),
            tapped,
            transformed: false,
            face_down: false,
            face_down_form: None,
            face_down_abilities: Vec::new(),
            entry_definition: None,
            linked_face_mana_cost: None,
            physical_components: Vec::new(),
            initial_counters: Vec::new(),
            entry_modifications: Vec::new(),
            entry_attachment: None,
            entry_attachment_candidates: None,
            entry_attachment_requires_aura: false,
            entry_attachment_specified: false,
            entry_attachment_filter: None,
            entry_tagged_objects: Default::default(),
        }
    }

    pub(crate) fn with_initial_counters(
        mut self,
        counters: Vec<(crate::object::CounterType, u32)>,
    ) -> Self {
        self.initial_counters = counters;
        self
    }

    pub(crate) fn with_entry_modifications(
        mut self,
        modifications: Vec<crate::continuous::Modification>,
    ) -> Self {
        self.entry_modifications = modifications;
        self
    }

    pub(crate) fn with_entry_attachment(
        mut self,
        target: Option<crate::object::AttachmentTarget>,
    ) -> Self {
        self.entry_attachment = target;
        self.entry_attachment_specified = target.is_some();
        self
    }

    pub(crate) fn with_aura_entry_attachment(
        mut self,
        target: Option<crate::object::AttachmentTarget>,
    ) -> Self {
        self.entry_attachment = target;
        self.entry_attachment_requires_aura = true;
        self.entry_attachment_specified = true;
        self
    }

    pub(crate) fn with_entry_attachment_filter(
        mut self,
        filter: Option<crate::filter::ObjectFilter>,
    ) -> Self {
        self.entry_attachment_filter = filter;
        self
    }

    pub(crate) fn with_linked_face_mana_cost(mut self, cost: crate::mana::ManaCost) -> Self {
        self.linked_face_mana_cost = Some(cost);
        self
    }

    pub(crate) fn with_composite_entry(
        mut self,
        definition: crate::cards::CardDefinition,
        components: Vec<ObjectId>,
    ) -> Self {
        self.entry_definition = Some(definition);
        self.physical_components = components;
        self
    }

    pub(crate) fn face_down(mut self, face_down: bool) -> Self {
        self.face_down = face_down;
        self
    }

    pub(crate) fn transformed(mut self, transformed: bool) -> Self {
        self.transformed = transformed;
        self
    }
}

/// Resolve authored one-shot entry-counter metadata before the object changes
/// zones. The resulting concrete counters are passed into ETB replacement
/// processing as part of the original enter event.
pub(crate) fn resolve_battlefield_entry_counters(
    game: &GameState,
    ctx: &ExecutionContext,
    object_id: ObjectId,
    specs: &[ironsmith_core::BattlefieldEntryCounterSpec],
) -> Result<Vec<(crate::object::CounterType, u32)>, ExecutionError> {
    let mut counters = Vec::new();
    for spec in specs {
        if let Some(condition) = &spec.condition
            && !crate::condition_eval::evaluate_condition_resolution(game, condition, ctx)?
        {
            continue;
        }
        if let Some(filter) = &spec.object_filter {
            let Some(object) = game.object(object_id) else {
                continue;
            };
            // CR 614.12 uses the characteristics of the incoming
            // permanent, including existing continuous effects. Evaluate
            // the count itself below in the original resolution state.
            let entry = crate::events::EnterBattlefieldEvent::new(object_id, object.zone);
            let Some(prospective) = entry.try_prospective_game_state(game)
                .map_err(ExecutionError::ContinuousDiscovery)? else {
                continue;
            };
            let filter_ctx = ctx.filter_context(&prospective);
            if !prospective.object(object_id)
                .is_some_and(|entrant| filter.matches(entrant, &filter_ctx, &prospective))
            {
                continue;
            }
        }
        let amount = resolve_value(game, &spec.amount, ctx)?.max(0) as u32;
        if amount > 0 {
            counters.push((spec.counter_type, amount));
        }
    }
    Ok(counters)
}

/// Result for a move-to-battlefield attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BattlefieldEntryOutcome {
    Moved(ObjectId),
    /// The zone movement committed to a non-battlefield destination.
    Redirected(super::AppliedZoneChange),
    Prevented,
}

fn battlefield_entry_controller(
    game: &GameState,
    object: ObjectId,
    options: &BattlefieldEntryOptions,
) -> Option<PlayerId> {
    let object = game.object(object)?;
    Some(match options.controller {
        BattlefieldEntryController::Specific(controller) => controller,
        BattlefieldEntryController::Owner => object.owner,
        BattlefieldEntryController::Preserve | BattlefieldEntryController::ResolvingSpell => game.controller_of(object),
    })
}

fn battlefield_entry_default_controller(
    game: &GameState,
    object: ObjectId,
    policy: BattlefieldEntryController,
) -> Option<PlayerId> {
    match policy {
        BattlefieldEntryController::ResolvingSpell => game.object(object).map(|object| object.initial_controller),
        BattlefieldEntryController::Specific(controller) => Some(controller),
        BattlefieldEntryController::Owner => game.object(object).map(|object| object.owner),
        BattlefieldEntryController::Preserve => None,
    }
}

/// Resolve the back-face definition used by an instruction that puts a card
/// onto the battlefield transformed. This is not a transform action, so
/// "can't transform" restrictions do not apply; an object without a
/// permanent transforming back face simply cannot enter this way.
fn transformed_entry_definition(
    game: &GameState,
    object_id: ObjectId,
) -> Option<crate::cards::CardDefinition> {
    let object = game.object(object_id)?;
    if object.linked_face_layout != crate::card::LinkedFaceLayout::TransformLike {
        return None;
    }
    let current = game.linked_face_definition_by_name_or_id(Some(&object.name), object.card)?;
    let other = game.linked_face_definition_by_name_or_id(
        object.other_face_name.as_deref(),
        object.other_face,
    )?;
    if current.card.linked_face_layout != crate::card::LinkedFaceLayout::TransformLike
        || other.card.linked_face_layout != crate::card::LinkedFaceLayout::TransformLike
    {
        return None;
    }

    // Transform-like card families use the lower card id for the front face,
    // matching the existing default-face restoration used by zone changes.
    let transformed = if game.linked_face_is_back(current.card.id, other.card.id) {
        current
    } else {
        other
    };
    (!transformed.card.card_types.iter().any(|card_type| {
        matches!(
            card_type,
            crate::types::CardType::Instant | crate::types::CardType::Sorcery
        )
    }))
    .then_some(transformed)
}

/// Evaluate attachment permissions using the actual linked back face, while
/// preserving the resolving front face in the authoritative game state.
pub(crate) fn transformed_aura_entry_targets(
    game: &GameState, source: ObjectId, controller: PlayerId,
    targets: &[crate::object::AttachmentTarget],
) -> Vec<crate::object::AttachmentTarget> {
    let Some(definition)=transformed_entry_definition(game,source) else{return Vec::new()};
    if !definition.card.subtypes.contains(&crate::types::Subtype::Aura){return Vec::new()}
    let mut preview=game.clone();
    if !apply_entry_definition(&mut preview,source,&definition){return Vec::new()}
    let mut result=Vec::new();
    for target in targets {
        if !result.contains(target) && preview.attachment_target_exists(*target)
            && crate::effects::permanents::aura_can_enter_attached_to(&preview,source,controller,*target) { result.push(*target); }
    }
    result
}

fn apply_entry_definition(
    game: &mut GameState,
    object_id: ObjectId,
    definition: &crate::cards::CardDefinition,
) -> bool {
    let Some(object) = game.object_mut(object_id) else {
        return false;
    };
    object.apply_definition_face(definition);
    true
}

fn apnap_position(game: &GameState, player: PlayerId) -> usize {
    game.team_apnap_player_order()
        .iter()
        .position(|candidate| *candidate == player)
        .unwrap_or(usize::MAX)
}

fn apply_entry_modifications(
    game: &mut GameState,
    ctx: &ExecutionContext,
    object: ObjectId,
    options: &BattlefieldEntryOptions,
) -> Result<Vec<crate::continuous::ContinuousEffectId>, ExecutionError> {
    if options.entry_modifications.is_empty() {
        return Ok(Vec::new());
    }
    let group = game.effect_store.continuous_effects.next_effect_group_id();
    let ids = options
        .entry_modifications
        .iter()
        .map(|modification| {
            game.effect_store.continuous_effects.add_effect(
                crate::continuous::ContinuousEffect::new(
                    ctx.source,
                    ctx.controller,
                    crate::continuous::EffectTarget::Specific(object),
                    modification.clone(),
                )
                .with_group(group),
            )
        })
        .collect();
    game.refresh_continuous_state()
        .map_err(ExecutionError::ContinuousDiscovery)?;
    Ok(ids)
}

fn finish_battlefield_entry(
    game: &mut GameState,
    ctx: &ExecutionContext,
    old_object: ObjectId,
    old_zone: Zone,
    result: crate::game_state::EntersResult,
    notifications: &mut Vec<TriggerEvent>,
) -> Result<BattlefieldEntryOutcome, ExecutionError> {
    let new_id = result.new_id;
    let destination = game
        .object(new_id)
        .ok_or(ExecutionError::ObjectNotFound(new_id))?
        .zone;
    // A failed attachment choice can return the original object without any
    // movement. It is not a completed redirection and must not acquire links.
    if new_id == old_object && destination == old_zone {
        return Ok(BattlefieldEntryOutcome::Prevented);
    }
    if destination != Zone::Battlefield {
        let mut new_ids = game.take_zone_change_results(old_object);
        if new_ids.is_empty() {
            new_ids.push(new_id);
        }
        // Preserve the identity continuation for other consumers of this move.
        game.record_zone_change_results(old_object, new_ids.clone());
        return Ok(BattlefieldEntryOutcome::Redirected(
            super::AppliedZoneChange {
                final_zone: destination,
                new_object_id: Some(new_id),
                new_object_ids: new_ids,
            },
        ));
    }

    game.add_battlefield_put_with_source_link(ctx.source, new_id);
    let enters_tapped = result.enters_tapped;

    notifications.push(super::battlefield_entry_observation(
        game,
        new_id,
        old_zone,
        enters_tapped,
        ProvNodeId::default(),
        Vec::new(),
    )?);
    Ok(BattlefieldEntryOutcome::Moved(new_id))
}

/// Prepare and commit a simultaneous group of battlefield entries.
///
/// Replacement choices are gathered in APNAP order against the pre-entry
/// battlefield. The explicit reserved-ID set excludes pending entrants from
/// entry replacement choices without removing real cards from zone indexes.
/// Replacement programs can therefore execute real movements against a valid
/// game state, while combined costs remain visible to later choices. The fully prepared entries are then committed on a
/// clone and published as one state transition.
pub(crate) fn move_to_battlefield_batch_with_options(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    requests: Vec<(ObjectId, BattlefieldEntryOptions)>,
) -> Result<Vec<BattlefieldEntryReceipt>, ExecutionError> {
    move_to_battlefield_batch_with_companions(
        game,
        ctx,
        requests,
        std::collections::HashMap::new(),
        |_, _| Ok(()),
    )
    .map(|completed| completed.map(|(receipts, ())| receipts).unwrap_or_default())
}

/// Prepare every entry before companion originals commit, retaining prospective
/// entry views and reservations in the staged world. Commit both groups there;
/// no preparation clone can overwrite an independently committed sibling.
/// The enclosing movement adapter completes authored arrival work and additions.
pub(crate) fn move_to_battlefield_batch_with_companions<'a, T>(
    game: &mut GameState,
    ctx: &mut ExecutionContext<'a>,
    requests: Vec<(ObjectId, BattlefieldEntryOptions)>,
    zone_proposals: std::collections::HashMap<
        ObjectId,
        crate::events::processing::PreparedBattlefieldZoneChange,
    >,
    companions: impl FnOnce(&mut GameState, &mut ExecutionContext<'a>) -> Result<T, ExecutionError>,
) -> Result<Option<(Vec<BattlefieldEntryReceipt>, T)>, ExecutionError> {
    crate::effects::composition::execute_transaction(
        game,
        ctx,
        || None,
        |game, ctx| {
            let completed = move_to_battlefield_batch_with_options_inner(
                game,
                ctx,
                requests,
                zone_proposals,
                companions,
            )?;
            // "instead it enters tapped and attacking" (Kira Nerys): choose
            // each marked entrant's attack target once the batch is on the
            // battlefield, with this owner's decision context (CR 508.4).
            if completed.is_some() && !ctx.decision_maker.awaiting_choice() {
                crate::effects::combat::drain_pending_entering_attackers(game, ctx);
            }
            Ok(completed)
        },
    )
}

fn move_to_battlefield_batch_with_options_inner<'a, T>(
    game: &mut GameState,
    ctx: &mut ExecutionContext<'a>,
    requests: Vec<(ObjectId, BattlefieldEntryOptions)>,
    zone_proposals: std::collections::HashMap<
        ObjectId,
        crate::events::processing::PreparedBattlefieldZoneChange,
    >,
    companions: impl FnOnce(&mut GameState, &mut ExecutionContext<'a>) -> Result<T, ExecutionError>,
) -> Result<Option<(Vec<BattlefieldEntryReceipt>, T)>, ExecutionError> {
    if requests.is_empty() {
        return companions(game, ctx).map(|other| Some((Vec::new(), other)));
    }
    let Some(prepared) =
        prepare_battlefield_entry_batch(game, ctx, requests, zone_proposals, None)?
    else {
        return Ok(None);
    };
    prepared.commit_with_companions(game, ctx, companions)
}

#[derive(Debug)]
struct EntryProjection {
    original: crate::object::Object,
    projected: crate::object::Object,
    ids: Vec<crate::continuous::ContinuousEffectId>,
    component_stickers: Vec<(crate::continuous::ContinuousEffectId, ObjectId)>,
    suspended: Option<crate::continuous::SuspendedEntryEffects>,
}
impl EntryProjection {
    fn activate(&mut self, game: &mut GameState) -> Result<(), ExecutionError> {
        let effects = self.suspended.take().ok_or_else(|| {
            ExecutionError::InternalError("entry projection is already active".into())
        })?;
        if let Some(current) = game.object_mut(self.projected.id)
            && current.zone == self.original.zone
            && current.stable_id == self.original.stable_id
        {
            current.restore_entry_presentation_from(&self.projected);
        }
        game.effect_store
            .continuous_effects
            .restore_entry_effects(effects)?;
        for &(id, original) in &self.component_stickers {
            game.effect_store.continuous_effects.project_sticker_onto_entry(id, original, self.projected.id, self.original.zone);
        }
        game.refresh_continuous_state()
            .map_err(ExecutionError::ContinuousDiscovery)
    }
    fn detach(&mut self, game: &mut GameState) -> Result<(), ExecutionError> {
        if self.suspended.is_some() {
            return Err(ExecutionError::InternalError(
                "entry projection is already detached".into(),
            ));
        }
        if let Some(current) = game.object_mut(self.original.id)
            && current.zone == self.original.zone
            && current.stable_id == self.original.stable_id
        {
            current.restore_entry_presentation_from(&self.original);
        }
        for &(id, original) in &self.component_stickers {
            game.effect_store.continuous_effects.retarget_sticker(id, original);
        }
        self.suspended = Some(
            game.effect_store
                .continuous_effects
                .suspend_entry_effects(&self.ids),
        );
        game.refresh_continuous_state()
            .map_err(ExecutionError::ContinuousDiscovery)
    }
}

#[derive(Debug)]
pub(crate) struct PreparedBattlefieldEntryBatch {
    requests: Vec<(ObjectId, BattlefieldEntryOptions)>,
    prepared_entries: Vec<Option<(Zone, crate::game_state::PreparedEtbEntry)>>,
    published_outputs: Vec<Vec<crate::effects::PublishedEffectOutputs>>,
    controllers: Vec<Option<PlayerId>>,
    deferred_programs: Vec<Vec<crate::events::processing::PreparedReplacementProgram>>,
    replaced_entries: std::collections::HashSet<usize>,
    provisional_effects: Vec<crate::continuous::ContinuousEffectId>,
    provisional_entry_effects:
        std::collections::HashMap<ObjectId, Vec<crate::continuous::ContinuousEffectId>>,
    transformed_entry_states:
        std::collections::HashMap<usize, (crate::object::Object, crate::cards::CardDefinition)>,
    projections: std::collections::HashMap<ObjectId, EntryProjection>,
}

/// Prepare complete entry choices/costs against the original world. Projections
/// are detached before returning; only their typed receipts survive to commit.
pub(crate) fn prepare_battlefield_entry_batch(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    requests: Vec<(ObjectId, BattlefieldEntryOptions)>,
    zone_proposals: std::collections::HashMap<
        ObjectId,
        crate::events::processing::PreparedBattlefieldZoneChange,
    >,
    mut draws: Option<&mut super::ZoneInstructionDraws>,
) -> Result<Option<PreparedBattlefieldEntryBatch>, ExecutionError> {
    // The caller owns this collector independently of the Game/context
    // checkpoint. Retain its existing futures; only new preparation outputs
    // and immutable range metadata belong to this attempt.
    let draw_checkpoint = draws
        .as_ref()
        .map(|draws| (draws.draws.checkpoint(), draws.ranges.clone()));
    let result = crate::effects::composition::execute_result_transaction(game, ctx, |game, ctx| {
        prepare_battlefield_entry_batch_inner(
            game,
            ctx,
            requests,
            zone_proposals,
            draws.as_deref_mut(),
        )
    });
    if result.is_err() || ctx.decision_maker.awaiting_choice() {
        if let (Some(draws), Some((outputs, ranges))) = (draws, draw_checkpoint) {
            draws.draws.restore_checkpoint(outputs);
            draws.ranges = ranges;
        }
    }
    result
}

fn prepare_battlefield_entry_batch_inner(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    requests: Vec<(ObjectId, BattlefieldEntryOptions)>,
    mut zone_proposals: std::collections::HashMap<
        ObjectId,
        crate::events::processing::PreparedBattlefieldZoneChange,
    >,
    mut draws: Option<&mut super::ZoneInstructionDraws>,
) -> Result<Option<PreparedBattlefieldEntryBatch>, ExecutionError> {
    if requests.is_empty() {
        return Ok(None);
    }

    // Admission belongs to each original source-zone presentation, before
    // any provisional entry face, copied ability or as-entry program exists.
    let prohibited_entries = requests.iter().enumerate()
        .filter_map(|(index, (object, options))| {
            std::iter::once(*object).chain(options.physical_components.iter().copied())
                .any(|component| game.zone_move_is_prohibited(component, Zone::Battlefield)
                    || game.source_zone_prohibits_entry(component)).then_some(index)
        })
        .collect::<std::collections::HashSet<_>>();
    // Original zone snapshots and observer lookback precede provisional faces,
    // continuous modifications and every entry program in this batch.
    let pre_event_lookback = game.try_trigger_source_lookback_snapshots()?;
    let original_snapshots = requests
        .iter()
        .filter_map(|(id, _)| {
            game.object(*id).map(|object| {
                crate::snapshot::ObjectSnapshot::try_from_object_with_calculated_characteristics(
                    object, game,
                )
                .map(|snapshot| (*id, snapshot))
            })
        })
        .collect::<Result<std::collections::HashMap<_, _>, ExecutionError>>()?;
    let mut physical_entries = std::collections::HashMap::new();
    for (index, (primary, options)) in requests.iter().enumerate() {
        if prohibited_entries.contains(&index) { continue; }
        if options.physical_components.is_empty() {
            continue;
        }
        let unique = options
            .physical_components
            .iter()
            .copied()
            .collect::<std::collections::HashSet<_>>();
        let origin = game
            .object(*primary)
            .ok_or(ExecutionError::ObjectNotFound(*primary))?
            .zone;
        if options.physical_components.first() != Some(primary)
            || unique.len() != options.physical_components.len()
            || options.entry_definition.is_none()
            || origin == Zone::Battlefield
        {
            return Err(ExecutionError::InternalError(
                "invalid composite entry representation".into(),
            ));
        }
        let mut components = Vec::new();
        for &id in &options.physical_components {
            let object = game.object(id).ok_or(ExecutionError::ObjectNotFound(id))?;
            if object.zone != origin || object.kind != crate::object::ObjectKind::Card {
                return Err(ExecutionError::InternalError(
                    "composite entry cards have incompatible origins".into(),
                ));
            }
            let definition = game
                .linked_face_definition_by_name_or_id(Some(object.name.as_str()), object.card)
                .ok_or_else(|| {
                    ExecutionError::InternalError(
                        "composite entry source definition missing".into(),
                    )
                })?;
            components.push(crate::game_state::PreparedEntryComponent {
                snapshot:
                    crate::snapshot::ObjectSnapshot::try_from_object_with_calculated_characteristics(
                        object, game,
                    )?,
                original_definition: definition,
            });
        }
        physical_entries.insert(index, components);
    }
    let additional_effects = ctx.additional_replacement_effects_snapshot();
    let mut working = game.clone();
    // Entry conditions see the state before this event. A nested entry has
    // its own snapshot, including any payments already made by the parent.
    let parent_life_totals = working.effect_store.entry_life_totals.take();
    if requests.len() > 1 {
        working.effect_store.entry_life_totals = Some(game.players.iter()
            .map(|player| (player.id, player.life_for_rules()))
            .collect());
    }
    let opened_spent_scope = working.effect_store.entry_spent_objects.is_none();
    if opened_spent_scope {
        working.effect_store.entry_spent_objects = Some(Default::default());
    }
    let mut transformed_entry_states = std::collections::HashMap::new();
    let mut provisional_effects = Vec::new();
    let mut provisional_entry_effects = std::collections::HashMap::new();
    let mut projections = std::collections::HashMap::new();
    // Build each prospective presentation in isolation, then detach it. A
    // later entrant's conditions must see every other original in its source
    // zone with its real face and characteristics, not another projection.
    for (index, (object, options)) in requests.iter().enumerate() {
        if prohibited_entries.contains(&index) { continue; }
        let Some(original) = working.object(*object).cloned() else {
            continue;
        };
        if original.zone == Zone::Battlefield {
            continue;
        }
        if options.face_down {
            let card = working.object_mut(*object).expect("original");
            if let Some(form) = &options.face_down_form {
                card.apply_face_down_form(form, &options.face_down_abilities);
            } else {
                card.apply_face_down_cast_overlay();
            }
        }
        // CR 702.145b/614.12: at night a daybound permanent enters
        // transformed, so its back face's entry replacements apply.
        let enters_transformed_at_night = !options.face_down
            && options.entry_definition.is_none()
            && working.has_day_night()
            && working.is_night()
            && working.has_day_night_transform_behavior(
                *object,
                crate::static_abilities::StaticAbilityId::Daybound,
            );
        if options.transformed || enters_transformed_at_night || options.entry_definition.is_some() {
            if let Some(definition) = options
                .entry_definition
                .clone()
                .or_else(|| transformed_entry_definition(&working, *object))
            {
                if apply_entry_definition(&mut working, *object, &definition) {
                    transformed_entry_states.insert(index, (original.clone(), definition));
                }
            }
        }
        let component_stickers = options.physical_components.iter().copied()
            .filter(|component| component != object)
            .flat_map(|component| working.sticker_effects_on_object(component).into_iter().map(move |id| (id, component)))
            .collect::<Vec<_>>();
        for &(id, component) in &component_stickers {
            working.effect_store.continuous_effects.project_sticker_onto_entry(id, component, *object, original.zone);
        }
        let ids = apply_entry_modifications(&mut working, ctx, *object, options)?;
        provisional_effects.extend(ids.iter().copied());
        provisional_entry_effects.insert(*object, ids.clone());
        let projected = working
            .object(*object)
            .cloned()
            .ok_or(ExecutionError::ObjectNotFound(*object))?;
        let mut projection = EntryProjection {
            original,
            projected,
            ids,
            component_stickers,
            suspended: None,
        };
        projection.detach(&mut working)?;
        projections.insert(*object, projection);
    }
    let mut eligible_indices = std::collections::HashSet::new();
    for (index, (object, options)) in requests.iter().enumerate() {
        if prohibited_entries.contains(&index) { continue; }
        if let Some(projection) = projections.get_mut(object) {
            projection.activate(&mut working)?;
        }
        #[cfg(test)]
        if !options.entry_modifications.is_empty() {
            eprintln!("ENTRY_PROJECTION eligibility object={object:?} raw={:?} current={:?} forbidden={} effects={:?}",
                working.object(*object).map(|object| object.card_types.to_vec()),
                working.current_card_types(*object), working.card_cannot_enter_as_presented(*object),
                working.effect_store.continuous_effects.effects());
        }
        let eligible = !working
            .object(*object)
            .is_some_and(|object| object.zone == Zone::Battlefield)
            && (!options.transformed || transformed_entry_states.contains_key(&index))
            && !working.card_cannot_enter_as_presented(*object)
            && battlefield_entry_controller(&working, *object, options).is_some_and(|controller| {
                working
                    .player(controller)
                    .is_some_and(|player| player.is_in_game())
            });
        if let Some(projection) = projections.get_mut(object) {
            projection.detach(&mut working)?;
        }
        if eligible {
            eligible_indices.insert(index);
        }
    }
    let mut reserved_objects = requests
        .iter()
        .enumerate()
        .filter(|(index, _)| eligible_indices.contains(index))
        .map(|(_, (object, _))| *object)
        .collect::<std::collections::HashSet<_>>();
    for &index in &eligible_indices {
        if let Some(components) = physical_entries.get(&index) {
            reserved_objects.extend(
                components
                    .iter()
                    .map(|component| component.snapshot.object_id),
            );
        }
    }

    let mut proposal_order = eligible_indices.iter().copied().collect::<Vec<_>>();
    proposal_order.sort_by_key(|index| {
        let (object, options) = &requests[*index];
        let controller =
            battlefield_entry_controller(&working, *object, options).unwrap_or(ctx.controller);
        (apnap_position(&working, controller), *index)
    });

    let preparation_order = proposal_order.clone();
    let mut proposals = vec![None; requests.len()];
    let mut proposal_lookbacks = std::collections::HashMap::new();
    // Retain instructions even for proposals rejected by prospective entry
    // restrictions. The original verdict does not erase previously applied
    // zone replacement instructions.
    let mut deferred_programs = requests
        .iter()
        .map(|(object, _)| {
            zone_proposals
                .get_mut(object)
                .map(|proposal| proposal.take_programs())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>();
    let mut replaced_entries = std::collections::HashSet::new();
    let mut published_outputs = vec![Vec::new(); requests.len()];
    for index in proposal_order {
        let (object, options) = &requests[index];
        if let Some(projection) = projections.get_mut(object) {
            projection.activate(&mut working)?;
        }
        let Some(old_zone) = working.object(*object).map(|object| object.zone) else {
            if let Some(projection) = projections.get_mut(object) {
                projection.detach(&mut working)?;
            }
            continue;
        };
        let entering_controller = battlefield_entry_default_controller(&working, *object, options.controller);
        let (mut scope, scoped_additional, lookback, programs) = match zone_proposals.remove(object)
        {
            Some(proposal) => proposal.into_entry_scope(),
            None => (
                crate::events::processing::ReplacementEventContext::with_scope(
                    &working,
                    crate::events::Event::zone_change(
                        *object,
                        old_zone,
                        Zone::Battlefield,
                        options.cause_override.clone().unwrap_or_else(|| ctx.cause.clone()),
                        original_snapshots.get(object).cloned(),
                    )
                    .with_provenance(ctx.provenance),
                    &ctx.replacement,
                ),
                additional_effects.clone(),
                pre_event_lookback.clone(),
                Vec::new(),
            ),
        };
        if let Some(components) = physical_entries.get(&index) {
            let snapshots = components
                .iter()
                .map(|component| component.snapshot.clone())
                .collect::<Vec<_>>();
            let zone = crate::events::zones::ZoneChangeEvent::batch_with_snapshots(
                snapshots
                    .iter()
                    .map(|snapshot| snapshot.object_id)
                    .collect(),
                old_zone,
                Zone::Battlefield,
                options.cause_override.clone().unwrap_or_else(|| ctx.cause.clone()),
                snapshots,
            );
            scope.event = crate::events::Event::new_with_provenance(zone.clone(), ctx.provenance);
            scope.zone_change_context = Some(zone);
        }
        if let Some(actor) = options.putting_player {
            if scope.zone_change_context.is_none() {
                scope.zone_change_context = crate::events::downcast_event::<crate::events::ZoneChangeEvent>(
                    scope.event.inner(),
                ).cloned();
            }
            if let Some(change) = &mut scope.zone_change_context {
                change.putting_player = Some(actor);
            }
        }
        scope.entry_program_imports.extend(options.entry_tagged_objects.clone());
        deferred_programs[index].extend(programs);
        proposal_lookbacks.insert(index, lookback);
        // Store only source presentations overlaid for this proposal. Instead
        // programs operate on the real originals after entry has been replaced.
        let original_source_faces = if let Some(components) = physical_entries.get(&index) {
            components
                .iter()
                .filter_map(|component| game.object(component.snapshot.object_id).cloned())
                .collect::<Vec<_>>()
        } else {
            projections
                .get(object)
                .map(|projection| projection.original.clone())
                .into_iter()
                .collect()
        };
        let draw_start = draws.as_ref().map_or(0, |draws| draws.draws.0.len());
        let mut result =
            crate::events::processing::process_etb_batch_proposal_with_scope_and_draws(
                &mut working,
                *object,
                old_zone,
                &mut ctx.decision_maker,
                options.initial_counters.clone(),
                options.tapped,
                entering_controller,
                &reserved_objects,
                scope,
                &scoped_additional,
                &original_source_faces,
                draws.as_deref_mut().map(|draws| &mut draws.draws),
            )?;
        if let Some(draws) = draws.as_deref_mut() {
            draws.record(*object, draw_start);
        }
        if ctx.decision_maker.awaiting_choice() {
            return Ok(None);
        }
        crate::effects::PublishedEffectOutputs::append_distinct(
            &mut published_outputs[index],
            result.completed_program_outputs.iter().cloned(),
        );
        deferred_programs[index].append(&mut result.additional_programs);
        if result.replaced {
            replaced_entries.insert(index);
        }
        reserved_objects.extend(result.linked_exile_with_entering.iter().copied());
        proposals[index] = Some((old_zone, result));
        if let Some(projection) = projections.get_mut(object) {
            projection.detach(&mut working)?;
        }
    }

    let mut prepared_entries = vec![None; requests.len()];
    let mut controllers = vec![None; requests.len()];
    for &index in &preparation_order {
        let Some((old_zone, proposal)) = proposals[index].take() else {
            continue;
        };
        let (object, options) = &requests[index];
        if let Some(projection) = projections.get_mut(object) {
            projection.activate(&mut working)?;
        }
        let entering_controller = battlefield_entry_default_controller(&working, *object, options.controller);
        let Some(mut prepared) = working.prepare_etb_entry_with_controller_and_dm(
            *object,
            proposal,
            entering_controller,
            &mut ctx.decision_maker,
        )?
        else {
            return Ok(None);
        };
        if ctx.decision_maker.awaiting_choice() {
            return Ok(None);
        }
        crate::effects::PublishedEffectOutputs::append_distinct(
            &mut published_outputs[index],
            prepared.choices.as_enters_outputs.iter().cloned(),
        );
        crate::effects::PublishedEffectOutputs::append_distinct(
            &mut published_outputs[index],
            prepared.result.completed_program_outputs.iter().cloned(),
        );
        prepared.zone_entry_lookback = Some(
            proposal_lookbacks
                .remove(&index)
                .unwrap_or_else(|| pre_event_lookback.clone()),
        );
        prepared.entry_definition = transformed_entry_states
            .get(&index)
            .map(|(_, definition)| definition.clone());
        prepared.physical_components = physical_entries.remove(&index).unwrap_or_default();
        prepared.linked_face_mana_cost = options.linked_face_mana_cost.clone();
        // Retarget authored characteristic changes with the actual entrant,
        // before attachment legality and other commit-time checks inspect it.
        if let Some(effects) = provisional_entry_effects.get(object) {
            prepared
                .choices
                .as_enters_continuous_effects
                .extend(effects.iter().copied());
        }
        prepared.entry_attachment = options.entry_attachment;
        prepared.entry_attachment_requires_aura = options.entry_attachment_requires_aura;
        prepared.entry_attachment_specified = options.entry_attachment_specified;
        prepared.entry_attachment_filter = options.entry_attachment_filter.clone();
        controllers[index] = entering_controller.or_else(|| working.current_controller(*object));
        #[cfg(test)]
        if !options.entry_modifications.is_empty() {
            eprintln!("ENTRY_PROJECTION prepared object={object:?} prevented={} new_destination={:?} current={:?}",
                prepared.result.prevented, prepared.result.new_destination, working.current_card_types(*object));
        }
        prepared_entries[index] = Some((old_zone, prepared));
        if let Some(projection) = projections.get_mut(object) {
            projection.detach(&mut working)?;
        }
    }

    // Choose hosts against each prospective entrant and the pre-event battlefield.
    // Even a single request can be one player’s part of a simultaneous action.
    // Companion permanents cannot change the available hosts (CR 101.4, 303.4f–g).
    for index in preparation_order {
        let (object, options) = &requests[index];
        let Some((_, prepared)) = prepared_entries[index].as_mut() else { continue };
        if prohibited_entries.contains(&index) || prepared.result.prevented { continue; }
        let destinations = options.entry_attachment_candidates.as_deref()
            .or_else(|| options.entry_attachment.as_ref().map(std::slice::from_ref));
        let may_enter_as_aura = || {
            let face = prepared.result.enters_as_copy_of.unwrap_or(*object);
            working.object(face).is_some_and(|card| card.subtypes.contains(&crate::types::Subtype::Aura))
                || prepared.result.added_subtypes.contains(&crate::types::Subtype::Aura)
                || prepared.entry_definition.as_ref().is_some_and(|def| def.card.subtypes.contains(&crate::types::Subtype::Aura))
        };
        if destinations.is_none()
            && (options.entry_attachment_specified || !may_enter_as_aura())
        {
            continue;
        }
        if let Some(projection) = projections.get_mut(object) { projection.activate(&mut working)?; }
        let prospective = working.prepared_entry_attachment_game_state(*object, prepared, controllers[index])?
            .ok_or_else(|| ExecutionError::IncompleteEvidence("prepared entry lost its prospective attachment world".into()))?;
        if let Some(destinations) = destinations {
            prepared.entry_attachment = crate::effects::permanents::choose_attachment_destination(
                &prospective, ctx, *object, destinations,
            )?;
            prepared.choices.prepared_attachment = Some(prepared.entry_attachment);
        } else if prospective.calculated_subtypes(*object).contains(&crate::types::Subtype::Aura)
            && let Some(filter) = prospective.object(*object).and_then(|card| card.aura_attach_filter_owned())
        {
            prepared.choices.prepared_attachment = Some(prospective.choose_entering_aura_host(
                *object, filter, options.entry_attachment_filter.as_ref(), ctx.decision_maker,
            ));
        }
        if let Some(projection) = projections.get_mut(object) { projection.detach(&mut working)?; }
        if ctx.decision_maker.awaiting_choice() {
            game.retain_pending_decision_controllers_from(&mut working);
            return Ok(None);
        }
    }

    working.effect_store.entry_life_totals = parent_life_totals;
    if opened_spent_scope {
        working.effect_store.entry_spent_objects = None;
    }
    *game = working;
    Ok(Some(PreparedBattlefieldEntryBatch {
        requests,
        prepared_entries,
        published_outputs,
        controllers,
        deferred_programs,
        replaced_entries,
        provisional_effects,
        provisional_entry_effects,
        transformed_entry_states,
        projections,
    }))
}

impl PreparedBattlefieldEntryBatch {
    pub(crate) fn commit(
        self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<Vec<BattlefieldEntryReceipt>, ExecutionError> {
        crate::effects::composition::execute_result_transaction(game, ctx, |game, ctx| {
            self.commit_with_companions(game, ctx, |_, _| Ok(()))
                .map(|value| value.map(|(receipts, ())| receipts).unwrap_or_default())
        })
    }
    pub(crate) fn commit_with_companions<'a, T>(
        self,
        game: &mut GameState,
        ctx: &mut ExecutionContext<'a>,
        companions: impl FnOnce(&mut GameState, &mut ExecutionContext<'a>) -> Result<T, ExecutionError>,
    ) -> Result<Option<(Vec<BattlefieldEntryReceipt>, T)>, ExecutionError> {
        let Self {
            requests,
            mut prepared_entries,
            mut published_outputs,
            controllers,
            mut deferred_programs,
            mut replaced_entries,
            mut provisional_effects,
            provisional_entry_effects,
            transformed_entry_states,
            mut projections,
        } = self;
        let mut working = game.clone();
        // The containing simultaneous owner prepares every participant before
        // any commit. Keep batch one-shots alive through all those proposals.
        working
            .effect_store
            .replacement_effects
            .consume_pending_batch_one_shot_effects();
        let mut notifications = Vec::new();
        // CR 603.2c: the entries are one simultaneous event, so "whenever one or
        // more creatures enter" sees them together.
        let opened_batch = working.open_simultaneous_action();
        let other = companions(&mut working, ctx)?;
        if ctx.decision_maker.awaiting_choice() {
            game.retain_pending_decision_controllers_from(&mut working);
            return Ok(None);
        }
        let mut outcomes = vec![BattlefieldEntryOutcome::Prevented; requests.len()];
        let mut entry_attachments = vec![None; requests.len()];
        for (index, (object, options)) in requests.iter().enumerate() {
            let Some((old_zone, prepared_entry)) = prepared_entries[index].take() else {
                continue;
            };
            if !working
                .object(*object)
                .is_some_and(|current| current.zone == old_zone)
            {
                continue;
            }
            if let Some(projection) = projections.get_mut(object) {
                projection.activate(&mut working)?;
            }
            let entering_controller = controllers[index];
            let committed = working.commit_prepared_etb_with_cause_and_options_and_dm(
                *object,
                prepared_entry,
                entering_controller,
                options.cause_override.clone().unwrap_or_else(|| ctx.cause.clone()),
                !options.entry_attachment_specified,
                &mut ctx.decision_maker,
            );
            let mut committed = committed?;
            #[cfg(test)]
            if !options.entry_modifications.is_empty() {
                eprintln!("ENTRY_PROJECTION committed object={object:?} pending={} outcome={:?} current={:?}",
                    committed.pending, committed.original, working.current_card_types(*object));
            }
            if committed.pending || ctx.decision_maker.awaiting_choice() {
                game.retain_pending_decision_controllers_from(&mut working);
                return Ok(None);
            }
            deferred_programs[index].append(&mut committed.programs);
            let result = match committed.original {
                crate::events::processing::EventOutcome::Proceed(result) => result,
                crate::events::processing::EventOutcome::Replaced => {
                    replaced_entries.insert(index);
                    continue;
                }
                crate::events::processing::EventOutcome::Prevented
                | crate::events::processing::EventOutcome::NotApplicable => continue,
            };
            entry_attachments[index] = result.entry_attachment;
            // Provisional modifications participate in replacement matching above;
            // lasting entry effects belong only to an actual battlefield entrant.
            if working
                .object(result.new_id)
                .is_some_and(|object| object.zone == Zone::Battlefield)
            {
                // These effects now describe the committed entrant. Keep them;
                // redirected and prevented proposals still lose provisional effects.
                if let Some(effects) = provisional_entry_effects.get(object) {
                    provisional_effects.retain(|id| !effects.contains(id));
                    // CR 613.7n: the entrant's own static abilities take the
                    // entry timestamp; the instruction's simultaneous entry
                    // modifications are newer than them.
                    working.effect_store.continuous_effects.restamp_effects(effects);
                }
            }
            outcomes[index] = finish_battlefield_entry(
                &mut working,
                ctx,
                *object,
                old_zone,
                result,
                &mut notifications,
            )?;
        }

        let entrants: Vec<ObjectId> = outcomes
            .iter()
            .filter_map(|outcome| match outcome {
                BattlefieldEntryOutcome::Moved(id) => Some(*id),
                BattlefieldEntryOutcome::Redirected(_) | BattlefieldEntryOutcome::Prevented => None,
            })
            .collect();
        if !order_simultaneous_creation_entry_timestamps(&mut working, ctx, &entrants)? {
            game.retain_pending_decision_controllers_from(&mut working);
            return Ok(None);
        }

        for (index, (object_id, _)) in requests.iter().enumerate() {
            if outcomes[index] != BattlefieldEntryOutcome::Prevented {
                continue;
            }
            let Some((original, _)) = transformed_entry_states.get(&index) else {
                continue;
            };
            if let Some(object) = working.object_mut(*object_id) {
                object.restore_entry_presentation_from(original);
            }
        }

        for (index, (object, _)) in requests.iter().enumerate() {
            if outcomes[index] == BattlefieldEntryOutcome::Prevented {
                if let Some(original) = projections
                    .get(object)
                    .map(|projection| &projection.original)
                {
                    if let Some(current) = working.object_mut(*object)
                        && current.zone == original.zone
                        && current.stable_id == original.stable_id
                    {
                        current.restore_entry_presentation_from(original);
                    }
                }
            }
        }

        for id in provisional_effects {
            working.effect_store.continuous_effects.remove_effect(id);
        }
        working
            .refresh_continuous_state()
            .map_err(ExecutionError::ContinuousDiscovery)?;
        // CR 508.4. An entrant is already attacking when entry conditions
        // are evaluated. Include that status in the frozen entry snapshot.
        for ((_, options), outcome) in requests.iter().zip(&outcomes) {
            if let Some(target) = options.recorded_attack_target.as_ref()
                && let BattlefieldEntryOutcome::Moved(id) = outcome
            {
                crate::effects::combat::enter_attacking_recorded_target(&mut working, *id, target.clone());
            }
        }
        // The complete original batch and its simultaneous timestamps are now
        // fixed. Freeze every entry before any deferred replacement program runs.
        working.close_simultaneous_action(opened_batch);
        working.freeze_completed_entry_events(notifications.iter_mut())?;
        for event in notifications {
            working.queue_trigger_event(ctx.provenance, event);
        }
        *game = working;
        let receipts = outcomes
            .into_iter()
            .enumerate()
            .map(|(index, outcome)| {
                use crate::events::processing::{EventOutcome, PreparedEventOutcome};
                let original = match &outcome {
                    BattlefieldEntryOutcome::Moved(id) => {
                        EventOutcome::Proceed(super::AppliedZoneChange {
                            final_zone: Zone::Battlefield,
                            new_object_id: Some(*id),
                            new_object_ids: vec![*id],
                        })
                    }
                    BattlefieldEntryOutcome::Redirected(change) => {
                        EventOutcome::Proceed(change.clone())
                    }
                    BattlefieldEntryOutcome::Prevented if replaced_entries.contains(&index) => {
                        EventOutcome::Replaced
                    }
                    BattlefieldEntryOutcome::Prevented => EventOutcome::Prevented,
                };
                BattlefieldEntryReceipt {
                    entry_attachment: entry_attachments[index],
                    outcome,
                    original_object: requests[index].0,
                    published_outputs: std::mem::take(&mut published_outputs[index]),
                    zone_receipt: PreparedEventOutcome {
                        original,
                        programs: std::mem::take(&mut deferred_programs[index]),
                    },
                }
            })
            .collect();
        Ok(Some((receipts, other)))
    }
}

/// Layers and attached permanents (including the Role SBA) can observe
/// timestamp ordering before any player receives priority.
fn entry_timestamp_matters(game: &GameState, id: ObjectId) -> bool {
    let Some(object) = game.object(id) else {
        return false;
    };
    if object.zone != Zone::Battlefield {
        return false;
    }
    if object.attached_to.is_some() {
        return true;
    }
    let controller = game.controller_of(object);
    object.abilities.iter().any(|ability| {
        let crate::ability::AbilityKind::Static(static_ability) = &ability.kind else {
            return false;
        };
        ability.functions_in(&object.zone)
            && !static_ability
                .generate_effects(id, controller, game)
                .is_empty()
    })
}

/// Order simultaneous entrants' timestamps in APNAP order (CR 613.7m): the
/// active player's objects come first in the order that player chooses,
/// followed by each other player's objects in turn order, each in the order
/// of its controller's choice. The leftmost item receives the oldest
/// timestamp. Returns `None` while a decision is still pending.
fn choose_simultaneous_timestamp_order(
    game: &GameState,
    decision_maker: &mut dyn crate::decision::DecisionMaker,
    entrants: &[ObjectId],
) -> Option<Vec<ObjectId>> {
    let controller_of = |id: &ObjectId| {
        game.current_controller(*id)
            .or_else(|| game.object(*id).map(|object| object.owner))
            .unwrap_or(game.turn.active_player)
    };
    let mut sorted: Vec<ObjectId> = entrants.to_vec();
    sorted.sort_by_key(|id| apnap_position(game, controller_of(id)));
    let mut ordered = Vec::with_capacity(sorted.len());
    let mut start = 0;
    while start < sorted.len() {
        let player = controller_of(&sorted[start]);
        let mut end = start + 1;
        while end < sorted.len() && controller_of(&sorted[end]) == player {
            end += 1;
        }
        let group = &sorted[start..end];
        if group.len() >= 2 {
            ordered.extend(choose_player_timestamp_order(
                game,
                decision_maker,
                player,
                group,
            )?);
        } else {
            ordered.extend_from_slice(group);
        }
        start = end;
    }
    Some(ordered)
}

fn choose_player_timestamp_order(
    game: &GameState,
    decision_maker: &mut dyn crate::decision::DecisionMaker,
    player: PlayerId,
    entrants: &[ObjectId],
) -> Option<Vec<ObjectId>> {
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let items: Vec<(ObjectId, String)> = entrants
        .iter()
        .map(|id| {
            let name = game
                .object(*id)
                .map(|object| object.name.to_string())
                .unwrap_or_else(|| "Permanent".to_string());
            let ordinal = seen.entry(name.clone()).or_insert(0);
            *ordinal += 1;
            let label = if *ordinal > 1 {
                format!("{name} ({ordinal})")
            } else {
                name
            };
            (*id, label)
        })
        .collect();
    let context = crate::decisions::context::enrich_display_hints(
        game,
        crate::decisions::context::DecisionContext::Order(
            crate::decisions::context::OrderContext::new(
                player,
                None,
                "Choose the timestamp order for permanents entering at the same time. \
                 The leftmost item is treated as having entered first.",
                items,
            ),
        ),
    )
    .into_order();
    let response = decision_maker.decide_order(game, &context);
    if decision_maker.awaiting_choice() {
        return None;
    }

    let mut remaining: Vec<ObjectId> = entrants.to_vec();
    let mut ordered = Vec::with_capacity(remaining.len());
    for id in response {
        if let Some(position) = remaining.iter().position(|candidate| *candidate == id) {
            ordered.push(remaining.remove(position));
        }
    }
    ordered.extend(remaining);
    Some(ordered)
}

/// Move an object to the battlefield with ETB replacement processing and policy hooks.
pub(crate) fn move_to_battlefield_with_options(
    game: &mut GameState,
    ctx: &mut ExecutionContext,
    object_id: ObjectId,
    options: BattlefieldEntryOptions,
) -> Result<Option<BattlefieldEntryReceipt>, ExecutionError> {
    Ok(
        move_to_battlefield_batch_with_options(game, ctx, vec![(object_id, options)])?
            .into_iter()
            .next(),
    )
}

#[cfg(test)]
impl BattlefieldEntryReceipt {
    pub(crate) fn assert_without_additions(&self) -> &BattlefieldEntryOutcome {
        assert!(
            self.zone_receipt.programs.is_empty(),
            "fixture must finish its added entry programs"
        );
        &self.outcome
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::ability::Ability;
    use crate::card::CardBuilder;
    use crate::color::Color;
    use crate::decision::DecisionMaker;
    use crate::decisions::context::{ColorsContext, SelectObjectsContext};
    use crate::ids::CardId;
    use crate::object::{AttachmentTarget, AuraAttachmentFilter, Object};
    use crate::static_abilities::StaticAbility;
    use crate::target::ObjectFilter;
    use crate::types::{CardType, Subtype};

    struct EntryOrderDm {
        untapper: ObjectId,
        untapped_last: bool,
        choices: usize,
    }

    impl DecisionMaker for EntryOrderDm {
        fn decide_options(
            &mut self,
            _game: &GameState,
            ctx: &crate::decisions::context::SelectOptionsContext,
        ) -> Vec<usize> {
            self.choices += 1;
            let option = ctx
                .options
                .iter()
                .find(|option| {
                    option.legal && (option.object_id == Some(self.untapper)) != self.untapped_last
                })
                .expect("both entry replacements should be offered");
            vec![option.index]
        }
    }

    fn check_tapped_instruction(has_untapper: bool, intrinsic_tapped: bool, untapped_last: bool) {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let source = game.new_object_id();
        let card = CardBuilder::new(CardId::new(), "Entry Untapper")
            .card_types(vec![CardType::Enchantment])
            .build();
        let mut object = Object::from_card(source, &card, alice, Zone::Battlefield);
        if has_untapper {
            object.abilities_mut().push(Ability::static_ability(
                StaticAbility::enters_untapped_for_filter(ObjectFilter::land().you_control()),
            ));
        }
        game.add_object(object);
        let requests = (0..3)
            .map(|_| {
                let id = game.new_object_id();
                let card = CardBuilder::new(CardId::new(), "Entering Land")
                    .card_types(vec![CardType::Land])
                    .build();
                let mut object = Object::from_card(id, &card, alice, Zone::Library);
                if intrinsic_tapped {
                    object.abilities_mut().push(Ability::static_ability(
                        StaticAbility::enters_tapped_ability(),
                    ));
                }
                game.add_object(object);
                (id, BattlefieldEntryOptions::specific(alice, true))
            })
            .collect();
        let mut dm = EntryOrderDm {
            untapper: source,
            untapped_last,
            choices: 0,
        };
        let mut ctx = ExecutionContext::new(source, alice, &mut dm);
        let outcomes = move_to_battlefield_batch_with_options(&mut game, &mut ctx, requests)
            .expect("replacement operation must execute successfully in this scenario");
        let expected_tapped = !has_untapper || (intrinsic_tapped && !untapped_last);
        for outcome in outcomes {
            let BattlefieldEntryOutcome::Moved(id) = outcome.assert_without_additions() else {
                panic!("all three lands should enter");
            };
            assert_eq!(game.is_tapped(*id), expected_tapped);
        }
        let events = game.take_pending_trigger_events();
        let entries: Vec<_> = events
            .iter()
            .filter_map(|event| {
                crate::events::downcast_event::<EnterBattlefieldEvent>(event.inner())
            })
            .collect();
        assert_eq!(entries.len(), 3);
        assert!(
            entries
                .iter()
                .all(|event| event.enters_tapped == expected_tapped)
        );
        assert_eq!(
            dm.choices,
            if has_untapper && intrinsic_tapped {
                3
            } else {
                0
            }
        );
    }

    #[test]
    fn tapped_instruction_allows_untapped_replacement_last() {
        check_tapped_instruction(true, true, true);
    }

    #[test]
    fn tapped_instruction_allows_tapped_replacement_last() {
        check_tapped_instruction(true, true, false);
    }

    #[test]
    fn tapped_instruction_is_replaced_for_plain_lands() {
        check_tapped_instruction(true, false, true);
    }

    #[test]
    fn tapped_instruction_without_replacement_stays_tapped() {
        check_tapped_instruction(false, false, false);
    }

    fn create_creature(game: &mut GameState, name: &str, owner: PlayerId) -> ObjectId {
        let id = game.new_object_id();
        let card = CardBuilder::new(CardId::from_raw(id.0 as u32), name)
            .card_types(vec![CardType::Creature])
            .build();
        game.add_object(Object::from_card(id, &card, owner, Zone::Battlefield));
        id
    }

    fn create_hand_aura(
        game: &mut GameState,
        name: &str,
        owner: PlayerId,
        filter: ObjectFilter,
    ) -> ObjectId {
        let id = game.new_object_id();
        let card = CardBuilder::new(CardId::from_raw(id.0 as u32), name)
            .card_types(vec![CardType::Enchantment])
            .subtypes(vec![Subtype::Aura])
            .build();
        let mut object = Object::from_card(id, &card, owner, Zone::Hand);
        object.aura_attach_filter = Some(AuraAttachmentFilter::from(filter).into());
        game.add_object(object);
        id
    }

    struct ChooseObjectDm {
        desired: ObjectId,
        chooser: Option<PlayerId>,
    }

    impl DecisionMaker for ChooseObjectDm {
        fn decide_objects(
            &mut self,
            _game: &GameState,
            ctx: &SelectObjectsContext,
        ) -> Vec<ObjectId> {
            self.chooser = Some(ctx.player);
            ctx.candidates
                .iter()
                .any(|candidate| candidate.id == self.desired)
                .then_some(vec![self.desired])
                .unwrap_or_default()
        }
    }

    fn create_color_chooser(
        game: &mut GameState,
        name: &str,
        owner: PlayerId,
        zone: Zone,
    ) -> ObjectId {
        let id = game.new_object_id();
        let card = CardBuilder::new(CardId::from_raw(id.0 as u32), name)
            .card_types(vec![CardType::Artifact])
            .build();
        let mut object = Object::from_card(id, &card, owner, zone);
        object.abilities_mut().push(Ability::static_ability(
            StaticAbility::choose_color_as_enters(None, "As this enters, choose a color.".into()),
        ));
        game.add_object(object);
        id
    }

    struct InspectColorChoiceDm {
        color: Color,
        awaiting: bool,
        suspend_on_color_choice: bool,
        sources: Vec<Option<ObjectId>>,
        source_zones: Vec<Option<Zone>>,
        battlefield_sizes: Vec<usize>,
    }

    impl InspectColorChoiceDm {
        fn synchronous(color: Color) -> Self {
            Self {
                color,
                awaiting: false,
                suspend_on_color_choice: false,
                sources: Vec::new(),
                source_zones: Vec::new(),
                battlefield_sizes: Vec::new(),
            }
        }
    }

    impl DecisionMaker for InspectColorChoiceDm {
        fn awaiting_choice(&self) -> bool {
            self.awaiting
        }

        fn decide_colors(&mut self, game: &GameState, ctx: &ColorsContext) -> Vec<Color> {
            self.sources.push(ctx.source);
            self.source_zones.push(
                ctx.source
                    .and_then(|source| game.object(source).map(|object| object.zone)),
            );
            self.battlefield_sizes.push(game.battlefield.len());
            if self.suspend_on_color_choice {
                self.awaiting = true;
            }
            vec![self.color]
        }
    }

    #[test]
    fn as_enters_choice_is_requested_before_the_destination_object_is_committed() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let entrant = create_color_chooser(&mut game, "Chromatic Reliquary", alice, Zone::Hand);
        let mut dm = InspectColorChoiceDm::synchronous(Color::Blue);

        let result = game
            .move_object_with_etb_processing_with_dm(entrant, Zone::Battlefield, &mut dm)
            .expect("replacement operation must execute successfully in this scenario")
            .assert_completed_without_additions()
            .expect("the permanent should enter after its choice is complete");

        assert_eq!(dm.sources, vec![Some(entrant)]);
        assert_eq!(dm.source_zones, vec![Some(Zone::Hand)]);
        assert_eq!(dm.battlefield_sizes, vec![0]);
        assert_eq!(game.chosen_color(result.new_id), Some(Color::Blue));
    }

    #[test]
    fn instant_card_is_rejected_before_etb_replacements_or_choices_are_proposed() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let entrant = game.new_object_id();
        let card = CardBuilder::new(CardId::from_raw(entrant.0 as u32), "Impossible Instant")
            .card_types(vec![CardType::Instant])
            .build();
        let mut object = Object::from_card(entrant, &card, alice, Zone::Hand);
        object.abilities_mut().push(Ability::static_ability(
            StaticAbility::choose_color_as_enters(None, "As this enters, choose a color.".into()),
        ));
        game.add_object(object);
        let mut dm = InspectColorChoiceDm::synchronous(Color::Blue);

        let result = game
            .move_object_with_etb_processing_with_dm(entrant, Zone::Battlefield, &mut dm)
            .expect("replacement operation must execute successfully in this scenario");

        assert!(!result.pending);
        assert!(result.programs.is_empty());
        assert!(matches!(
            result.original,
            crate::events::processing::EventOutcome::NotApplicable
        ));
        assert!(dm.sources.is_empty(), "no ETB choice should be proposed");
        assert_eq!(
            game.object(entrant).expect("instant remains").zone,
            Zone::Hand
        );
        assert!(game.battlefield.is_empty());
    }

    #[test]
    fn suspended_as_enters_choice_keeps_the_whole_entry_uncommitted() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let entrant = create_color_chooser(&mut game, "Pending Reliquary", alice, Zone::Hand);
        let mut dm = InspectColorChoiceDm {
            suspend_on_color_choice: true,
            ..InspectColorChoiceDm::synchronous(Color::Red)
        };

        let result = game
            .move_object_with_etb_processing_with_dm(entrant, Zone::Battlefield, &mut dm)
            .expect("replacement operation must execute successfully in this scenario");

        assert!(result.pending);
        assert!(result.programs.is_empty());
        assert_eq!(dm.source_zones, vec![Some(Zone::Hand)]);
        assert_eq!(
            game.object(entrant).map(|object| object.zone),
            Some(Zone::Hand)
        );
        assert!(game.battlefield.is_empty());
        assert!(game.chosen_color(entrant).is_none());
    }

    #[test]
    fn copied_as_enters_abilities_are_used_by_the_prospective_choice_record() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let copy_source =
            create_color_chooser(&mut game, "Chromatic Blueprint", alice, Zone::Battlefield);
        let entrant_id = game.new_object_id();
        let entrant_card =
            CardBuilder::new(CardId::from_raw(entrant_id.0 as u32), "Unfinished Replica")
                .card_types(vec![CardType::Artifact])
                .build();
        game.add_object(Object::from_card(
            entrant_id,
            &entrant_card,
            alice,
            Zone::Hand,
        ));
        let mut dm = InspectColorChoiceDm::synchronous(Color::Black);
        let proposal = crate::events::processing::EtbEventResult {
            enters_as_copy_of: Some(copy_source),
            ..Default::default()
        };

        let prepared = game
            .prepare_etb_entry_with_controller_and_dm(entrant_id, proposal, None, &mut dm)
            .expect("replacement operation must execute successfully in this scenario")
            .expect("copy-derived entry choice should be prepared");
        assert_eq!(dm.source_zones, vec![Some(Zone::Hand)]);
        let result = game
            .commit_prepared_etb_with_controller_and_dm(entrant_id, prepared, None, &mut dm)
            .expect("replacement operation must execute successfully in this scenario")
            .assert_completed_without_additions()
            .expect("the prepared copy should enter");

        assert_eq!(game.chosen_color(result.new_id), Some(Color::Black));
        assert_eq!(
            game.object(result.new_id)
                .map(|object| object.name.as_ref()),
            Some("Chromatic Blueprint")
        );
    }

    #[test]
    fn simultaneous_as_enters_choices_are_all_collected_before_batch_commit() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let first = create_color_chooser(&mut game, "First Prism", alice, Zone::Hand);
        let second = create_color_chooser(&mut game, "Second Prism", alice, Zone::Hand);
        let mut dm = InspectColorChoiceDm::synchronous(Color::Green);
        let mut ctx = ExecutionContext::new(ObjectId::from_raw(9_031), alice, &mut dm);

        let outcomes = move_to_battlefield_batch_with_options(
            &mut game,
            &mut ctx,
            vec![
                (first, BattlefieldEntryOptions::preserve(false)),
                (second, BattlefieldEntryOptions::preserve(false)),
            ],
        )
        .expect("replacement operation must execute successfully in this scenario");

        assert!(outcomes.iter().all(|outcome| matches!(
            outcome.assert_without_additions(),
            BattlefieldEntryOutcome::Moved(_)
        )));
        assert_eq!(dm.source_zones, vec![Some(Zone::Hand), Some(Zone::Hand)]);
        assert_eq!(dm.battlefield_sizes, vec![0, 0]);
    }

    #[test]
    fn simultaneous_entry_batch_skips_instant_without_blocking_legal_permanent() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let instant_id = game.new_object_id();
        let instant_card = CardBuilder::new(
            CardId::from_raw(instant_id.0 as u32),
            "Batch Impossible Instant",
        )
        .card_types(vec![CardType::Instant])
        .build();
        game.add_object(Object::from_card(
            instant_id,
            &instant_card,
            alice,
            Zone::Hand,
        ));
        let permanent_id = game.new_object_id();
        let permanent_card =
            CardBuilder::new(CardId::from_raw(permanent_id.0 as u32), "Batch Bear")
                .card_types(vec![CardType::Creature])
                .build();
        game.add_object(Object::from_card(
            permanent_id,
            &permanent_card,
            alice,
            Zone::Hand,
        ));
        let mut dm = InspectColorChoiceDm::synchronous(Color::Green);
        let mut ctx = ExecutionContext::new(ObjectId::from_raw(9_032), alice, &mut dm);

        let outcomes = move_to_battlefield_batch_with_options(
            &mut game,
            &mut ctx,
            vec![
                (instant_id, BattlefieldEntryOptions::preserve(false)),
                (permanent_id, BattlefieldEntryOptions::preserve(false)),
            ],
        )
        .expect("replacement operation must execute successfully in this scenario");

        assert!(matches!(
            outcomes[0].assert_without_additions(),
            BattlefieldEntryOutcome::Prevented
        ));
        assert!(matches!(
            outcomes[1].assert_without_additions(),
            BattlefieldEntryOutcome::Moved(_)
        ));
        assert_eq!(
            game.object(instant_id).expect("instant remains").zone,
            Zone::Hand
        );
        assert!(game.battlefield.iter().any(|id| {
            game.object(*id)
                .is_some_and(|object| object.name == "Batch Bear")
        }));
    }

    #[test]
    fn described_entry_eligibility_uses_projected_card_types_without_leaking_to_siblings() {
        use crate::continuous::Modification;
        let alice = PlayerId::from_index(0);
        // CR 205.1a: setting a sorcery's card types still retains Sorcery, so
        // neither setting nor adding Creature admits it (CR 307.4). A described
        // Artifact that becomes a Creature enters; conversely, a Creature
        // described as an Instant cannot enter even though its printed types
        // are permanent types.
        for (printed, modification, should_enter) in [
            (CardType::Sorcery, Modification::SetCardTypes(vec![CardType::Creature]), false),
            (CardType::Artifact, Modification::SetCardTypes(vec![CardType::Creature]), true),
            (CardType::Sorcery, Modification::AddCardTypes(vec![CardType::Creature]), false),
            (CardType::Creature, Modification::SetCardTypes(vec![CardType::Instant]), false),
        ] {
            let mut game = crate::tests::test_helpers::setup_two_player_game();
            let entrant = game.new_object_id();
            let card = CardBuilder::new(CardId::from_raw(entrant.0 as u32), "Described entrant")
                .card_types(vec![printed]).build();
            game.add_object(Object::from_card(entrant, &card, alice, Zone::Hand));
            let stable = game.object(entrant).unwrap().stable_id;
            let sibling = game.new_object_id();
            let card = CardBuilder::new(CardId::from_raw(sibling.0 as u32), "Undescribed sorcery")
                .card_types(vec![CardType::Sorcery]).build();
            game.add_object(Object::from_card(sibling, &card, alice, Zone::Hand));
            let mut dm = InspectColorChoiceDm::synchronous(Color::Green);
            let mut ctx = ExecutionContext::new(ObjectId::from_raw(9_033), alice, &mut dm);
            let outcomes = move_to_battlefield_batch_with_options(&mut game, &mut ctx, vec![
                (entrant, BattlefieldEntryOptions::preserve(false).with_entry_modifications(vec![modification])),
                (sibling, BattlefieldEntryOptions::preserve(false)),
            ]).unwrap();
            let current = game.find_object_by_stable_id(stable).unwrap();
            assert_eq!(game.object(current).unwrap().zone,
                if should_enter { Zone::Battlefield } else { Zone::Hand },
                "printed={printed:?} expected_entry={should_enter} actual_current={:?}", game.current_card_types(current));
            assert_eq!(matches!(outcomes[0].assert_without_additions(), BattlefieldEntryOutcome::Moved(_)), should_enter);
            assert!(matches!(outcomes[1].assert_without_additions(), BattlefieldEntryOutcome::Prevented));
            assert_eq!(game.object(sibling).unwrap().zone, Zone::Hand);
            if should_enter {
                assert!(game.current_has_card_type(current, CardType::Creature));
                assert!(!game.current_has_card_type(current, CardType::Sorcery));
            } else {
                assert_eq!(game.object(entrant).unwrap().card_types.as_slice(), &[printed]);
            }
        }
    }

    #[test]
    fn discard_hand_as_enters_finishes_before_the_battlefield_zone_change() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let entrant_id = game.new_object_id();
        let entrant_card = CardBuilder::new(CardId::from_raw(entrant_id.0 as u32), "Memory Eraser")
            .card_types(vec![CardType::Artifact])
            .build();
        let mut entrant = Object::from_card(entrant_id, &entrant_card, alice, Zone::Hand);
        entrant.abilities_mut().push(Ability::static_ability(
            StaticAbility::discard_hand_as_enters("As this enters, discard your hand.".into()),
        ));
        game.add_object(entrant);

        let discarded_id = game.new_object_id();
        let discarded_card =
            CardBuilder::new(CardId::from_raw(discarded_id.0 as u32), "Forgotten Card").build();
        game.add_object(Object::from_card(
            discarded_id,
            &discarded_card,
            alice,
            Zone::Hand,
        ));
        let mut dm = crate::decision::SelectFirstDecisionMaker;

        let entered = game
            .move_object_with_etb_processing_with_dm(entrant_id, Zone::Battlefield, &mut dm)
            .expect("replacement operation must execute successfully in this scenario")
            .assert_completed_without_additions()
            .expect("the permanent should enter after discarding the rest of the hand");
        let discarded_new_id = game
            .player(alice)
            .and_then(|player| player.graveyard.first().copied())
            .expect("the other hand card should be discarded");
        let zone_change_objects = game
            .take_pending_trigger_events()
            .into_iter()
            .filter(|event| event.kind() == crate::events::EventKind::ZoneChange)
            .filter_map(|event| event.object_id())
            .collect::<Vec<_>>();

        assert_eq!(zone_change_objects, vec![discarded_new_id, entered.new_id]);
    }

    struct RevealFromHandDm {
        desired: ObjectId,
        choice_source_zone: Option<Zone>,
        view_source_zones: Vec<Option<Zone>>,
        viewed_cards: Vec<Vec<ObjectId>>,
    }

    impl DecisionMaker for RevealFromHandDm {
        fn decide_objects(
            &mut self,
            game: &GameState,
            ctx: &SelectObjectsContext,
        ) -> Vec<ObjectId> {
            self.choice_source_zone = ctx
                .source
                .and_then(|source| game.object(source).map(|object| object.zone));
            vec![self.desired]
        }

        fn view_cards(
            &mut self,
            game: &GameState,
            _viewer: PlayerId,
            cards: &[ObjectId],
            ctx: &crate::decisions::context::ViewCardsContext,
        ) {
            self.view_source_zones.push(
                ctx.source
                    .and_then(|source| game.object(source).map(|object| object.zone)),
            );
            self.viewed_cards.push(cards.to_vec());
        }
    }

    #[test]
    fn reveal_from_hand_as_enters_is_selected_and_published_before_commit() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let entrant_id = game.new_object_id();
        let entrant_card =
            CardBuilder::new(CardId::from_raw(entrant_id.0 as u32), "Revealing Reliquary")
                .card_types(vec![CardType::Artifact])
                .build();
        let mut entrant = Object::from_card(entrant_id, &entrant_card, alice, Zone::Hand);
        entrant.abilities_mut().push(Ability::static_ability(
            StaticAbility::reveal_from_hand_as_enters(
                ObjectFilter::creature().in_zone(Zone::Hand),
                crate::ChoiceCount::any_number(),
                true,
                "As this enters, you may reveal any number of creature cards from your hand."
                    .into(),
            ),
        ));
        game.add_object(entrant);

        let creature_id = game.new_object_id();
        let creature_card =
            CardBuilder::new(CardId::from_raw(creature_id.0 as u32), "Revealed Bear")
                .card_types(vec![CardType::Creature])
                .build();
        game.add_object(Object::from_card(
            creature_id,
            &creature_card,
            alice,
            Zone::Hand,
        ));
        let mut dm = RevealFromHandDm {
            desired: creature_id,
            choice_source_zone: None,
            view_source_zones: Vec::new(),
            viewed_cards: Vec::new(),
        };

        game.move_object_with_etb_processing_with_dm(entrant_id, Zone::Battlefield, &mut dm)
            .expect("replacement operation must execute successfully in this scenario")
            .assert_completed_without_additions()
            .expect("the revealing permanent should enter");

        assert_eq!(dm.choice_source_zone, Some(Zone::Hand));
        assert_eq!(
            dm.view_source_zones,
            vec![Some(Zone::Hand), Some(Zone::Hand)]
        );
        assert_eq!(dm.viewed_cards, vec![vec![creature_id], vec![creature_id]]);
    }

    #[test]
    fn nonspell_aura_entry_uses_the_entering_controller_to_choose_attachment() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let _alice_creature = create_creature(&mut game, "Alice Bear", alice);
        let bob_creature = create_creature(&mut game, "Bob Bear", bob);
        let aura = create_hand_aura(
            &mut game,
            "Borrowed Blessing",
            alice,
            ObjectFilter::creature().you_control(),
        );
        let mut dm = ChooseObjectDm {
            desired: bob_creature,
            chooser: None,
        };

        let outcome = {
            let mut ctx = ExecutionContext::new(ObjectId::from_raw(9000), bob, &mut dm);
            move_to_battlefield_with_options(
                &mut game,
                &mut ctx,
                aura,
                BattlefieldEntryOptions::specific(bob, false),
            )
            .expect("replacement operation must execute successfully in this scenario")
        };

        let BattlefieldEntryOutcome::Moved(new_id) = outcome
            .as_ref()
            .expect("completed Aura entry receipt")
            .assert_without_additions()
            .clone()
        else {
            panic!("Aura should enter attached");
        };
        assert_eq!(dm.chooser, Some(bob));
        assert_eq!(game.current_controller(new_id), Some(bob));
        assert_eq!(
            game.object(new_id).and_then(|object| object.attached_to),
            Some(AttachmentTarget::Object(bob_creature))
        );
    }

    #[test]
    fn nonspell_aura_with_no_legal_attachment_remains_in_its_current_zone() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let aura = create_hand_aura(
            &mut game,
            "Lonely Blessing",
            alice,
            ObjectFilter::creature(),
        );
        let mut ctx = ExecutionContext::new_default(ObjectId::from_raw(9001), alice);

        let outcome = move_to_battlefield_with_options(
            &mut game,
            &mut ctx,
            aura,
            BattlefieldEntryOptions::specific(alice, false),
        )
        .expect("replacement operation must execute successfully in this scenario");

        assert_eq!(
            outcome
                .as_ref()
                .expect("completed prevented entry receipt")
                .assert_without_additions(),
            &BattlefieldEntryOutcome::Prevented
        );
        assert_eq!(
            game.object(aura).map(|object| object.zone),
            Some(Zone::Hand)
        );
        assert!(
            game.player(alice)
                .is_some_and(|player| player.hand.contains(&aura))
        );
        assert!(game.battlefield.iter().all(|id| *id != aura));
        assert!(
            game.player(alice)
                .is_some_and(|player| player.graveyard.is_empty())
        );
    }

    #[test]
    fn simultaneous_entrants_are_reserved_from_as_enters_zone_change_choices() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let mox_id = game.new_object_id();
        let mox = CardBuilder::new(CardId::from_raw(mox_id.0 as u32), "Batch Mox")
            .card_types(vec![CardType::Artifact])
            .build();
        let mut mox = Object::from_card(mox_id, &mox, alice, Zone::Hand);
        mox.abilities_mut().push(Ability::static_ability(
            StaticAbility::discard_or_redirect_replacement(
                ObjectFilter::land().in_zone(Zone::Hand),
                Zone::Graveyard,
            ),
        ));
        game.add_object(mox);

        let land_id = game.new_object_id();
        let land = CardBuilder::new(CardId::from_raw(land_id.0 as u32), "Entering Land")
            .card_types(vec![CardType::Land])
            .build();
        game.add_object(Object::from_card(land_id, &land, alice, Zone::Hand));

        let mut ctx = ExecutionContext::new_default(ObjectId::from_raw(9002), alice);
        let outcomes = move_to_battlefield_batch_with_options(
            &mut game,
            &mut ctx,
            vec![
                (mox_id, BattlefieldEntryOptions::preserve(false)),
                (land_id, BattlefieldEntryOptions::preserve(false)),
            ],
        )
        .expect("replacement operation must execute successfully in this scenario");

        assert!(
            matches!(outcomes[0].assert_without_additions(), BattlefieldEntryOutcome::Redirected(receipt) if receipt.final_zone == Zone::Graveyard)
        );
        assert!(matches!(
            outcomes[1].assert_without_additions(),
            BattlefieldEntryOutcome::Moved(_)
        ));
        assert!(game.battlefield.iter().any(|id| {
            game.object(*id)
                .is_some_and(|object| object.name == "Entering Land")
        }));
        assert!(game.player(alice).is_some_and(|player| {
            player.graveyard.iter().any(|id| {
                game.object(*id)
                    .is_some_and(|object| object.name == "Batch Mox")
            })
        }));
    }

    struct DeclineDiscardDm;

    struct PayDiscardDm;

    impl DecisionMaker for PayDiscardDm {
        fn decide_objects(&mut self, _game: &GameState, ctx: &SelectObjectsContext) -> Vec<ObjectId> {
            vec![
                ctx.candidates
                    .iter()
                    .find(|candidate| candidate.legal)
                    .unwrap()
                    .id,
            ]
        }

        fn decide_options(
            &mut self,
            _game: &GameState,
            ctx: &crate::decisions::context::SelectOptionsContext,
        ) -> Vec<usize> {
            vec![
                ctx.options
                    .iter()
                    .find(|option| option.description == "Top of library")
                    .unwrap()
                    .index,
            ]
        }
    }

    #[test]
    fn discard_entry_payment_rolls_back_hidden_destination_but_accepts_public_replacement() {
        for destination in [Zone::Library, Zone::Exile, Zone::Graveyard] {
            let mut game = crate::tests::test_helpers::setup_two_player_game();
            let alice = PlayerId::from_index(0);
            // A different characteristic and fallback exercise the shared
            // payment mechanism without either named card's definition.
            let entrant = crate::CardDefinitionBuilder::new(CardId::new(), "Discard gate")
                .card_types(vec![CardType::Artifact])
                .with_ability(Ability::static_ability(
                    StaticAbility::discard_or_redirect_replacement(
                        ObjectFilter::creature().in_zone(Zone::Hand),
                        Zone::Exile,
                    ),
                ))
                .build();
            let entrant = game.create_object_from_definition(&entrant, alice, Zone::Hand);
            let payment = CardBuilder::new(CardId::new(), "Creature payment")
                .card_types(vec![CardType::Creature])
                .build();
            let payment = game.create_object_from_card(&payment, alice, Zone::Hand);
            if destination != Zone::Graveyard {
                let replacement = if destination == Zone::Library {
                    StaticAbility::effect_discard_to_library_replacement()
                } else {
                    StaticAbility::exile_to_exile_instead_of_graveyard(
                        ObjectFilter::creature().in_zone(Zone::Hand),
                        crate::target::PlayerFilter::Any,
                    )
                };
                let source = crate::CardDefinitionBuilder::new(CardId::new(), "Discard replacement")
                    .card_types(vec![CardType::Artifact])
                    .with_ability(Ability::static_ability(replacement))
                    .build();
                game.create_object_from_definition(&source, alice, Zone::Battlefield);
            }
            game.take_pending_trigger_events();
            let mut dm = PayDiscardDm;
            let mut ctx = ExecutionContext::new(ObjectId::from_raw(9_202), alice, &mut dm);
            let receipt = move_to_battlefield_with_options(
                &mut game,
                &mut ctx,
                entrant,
                BattlefieldEntryOptions::preserve(false),
            )
            .expect("discard entry payment resolves")
            .expect("completed entry");
            let events = game.take_pending_trigger_events();
            let discards = events
                .iter()
                .filter(|event| {
                    matches!(
                        event.kind(),
                        crate::events::EventKind::Discard | crate::events::EventKind::CardDiscarded
                    )
                })
                .count();
            if destination == Zone::Library {
                assert!(matches!(
                    receipt.assert_without_additions(),
                    BattlefieldEntryOutcome::Redirected(receipt) if receipt.final_zone == Zone::Exile
                ));
                assert_eq!(game.player(alice).unwrap().hand, vec![payment]);
                assert_eq!(game.object(payment).unwrap().zone, Zone::Hand);
                assert!(game.player(alice).unwrap().library.is_empty());
                assert!(game.player(alice).unwrap().graveyard.is_empty());
                assert_eq!(discards, 0);
            } else {
                assert!(matches!(
                    receipt.assert_without_additions(),
                    BattlefieldEntryOutcome::Moved(_)
                ));
                assert!(game.player(alice).unwrap().hand.is_empty());
                let payments = if destination == Zone::Exile {
                    &game.exile
                } else {
                    &game.player(alice).unwrap().graveyard
                };
                assert_eq!(payments.len(), 1);
                assert_eq!(game.object(payments[0]).unwrap().name, "Creature payment");
                assert_eq!(discards, 2);
            }
        }
    }

    impl DecisionMaker for DeclineDiscardDm {
        fn decide_objects(
            &mut self,
            _game: &GameState,
            ctx: &crate::decisions::context::SelectObjectsContext,
        ) -> Vec<ObjectId> {
            assert_eq!(ctx.min, 0, "discard-or-redirect must allow declining with a land in hand");
            assert_eq!(ctx.max, Some(1));
            Vec::new()
        }
    }

    #[test]
    fn declined_mox_redirect_is_a_new_event_other_replacements_apply_to() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let mox_id = game.new_object_id();
        let mox = CardBuilder::new(CardId::from_raw(mox_id.0 as u32), "Mox Diamond")
            .card_types(vec![CardType::Artifact])
            .build();
        let mut mox = Object::from_card(mox_id, &mox, alice, Zone::Hand);
        mox.abilities_mut().push(Ability::static_ability(
            StaticAbility::discard_or_redirect_replacement(
                ObjectFilter::land().in_zone(Zone::Hand),
                Zone::Graveyard,
            ),
        ));
        game.add_object(mox);
        let land_id = game.new_object_id();
        let land = CardBuilder::new(CardId::from_raw(land_id.0 as u32), "Kept Land")
            .card_types(vec![CardType::Land])
            .build();
        game.add_object(Object::from_card(land_id, &land, alice, Zone::Hand));
        // Rest in Peace: "If a card or token would be put into a graveyard
        // from anywhere, exile it instead."
        let rest_in_peace = ObjectId::from_raw(9_101);
        game.effect_store.replacement_effects.add_effect(
            crate::replacement::ZoneReplacementSpec::new(ObjectFilter::default(), Zone::Exile)
                .to_zone(Zone::Graveyard)
                .build(rest_in_peace, alice),
        );

        // Declining the discard puts the Mox into the graveyard instead, and
        // Rest in Peace replaces that new event (CR 614.6, 616.1f).
        let mut dm = DeclineDiscardDm;
        let mut ctx = ExecutionContext::new(ObjectId::from_raw(9_102), alice, &mut dm);
        move_to_battlefield_with_options(
            &mut game,
            &mut ctx,
            mox_id,
            BattlefieldEntryOptions::preserve(false),
        )
        .expect("redirected entry resolves");

        assert!(game.battlefield.iter().all(|id| {
            game.object(*id)
                .is_none_or(|object| object.name != "Mox Diamond")
        }));
        assert!(
            game.player(alice)
                .is_some_and(|player| player.graveyard.is_empty())
        );
        assert!(game.exile.iter().any(|id| {
            game.object(*id)
                .is_some_and(|object| object.name == "Mox Diamond")
        }));
    }

    #[test]
    fn multiplayer_800_4b_keeps_object_in_zone_when_entering_controller_left() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into(), "Charlie".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let card_id = game.new_object_id();
        let card = CardBuilder::new(CardId::from_raw(90_003), "Stranded Permanent")
            .card_types(vec![CardType::Artifact])
            .build();
        game.add_object(Object::from_card(card_id, &card, bob, Zone::Graveyard));
        game.player_mut(alice).expect("Alice").has_left_game = true;
        let mut ctx = ExecutionContext::new_default(ObjectId::from_raw(9003), bob);

        let outcome = move_to_battlefield_with_options(
            &mut game,
            &mut ctx,
            card_id,
            BattlefieldEntryOptions::specific(alice, false),
        )
        .expect("replacement operation must execute successfully in this scenario");

        assert_eq!(
            outcome
                .as_ref()
                .expect("completed prevented entry receipt")
                .assert_without_additions(),
            &BattlefieldEntryOutcome::Prevented
        );
        assert_eq!(
            game.object(card_id).map(|object| object.zone),
            Some(Zone::Graveyard)
        );
    }

    struct ReverseOrderDm {
        prompts: Vec<String>,
    }

    impl DecisionMaker for ReverseOrderDm {
        fn decide_order(
            &mut self,
            _game: &GameState,
            ctx: &crate::decisions::context::OrderContext,
        ) -> Vec<ObjectId> {
            self.prompts.push(ctx.description.clone());
            ctx.items.iter().rev().map(|(id, _)| *id).collect()
        }
    }

    fn create_hand_creature_with_static_effect(
        game: &mut GameState,
        name: &str,
        owner: PlayerId,
    ) -> ObjectId {
        let id = game.new_object_id();
        let card = CardBuilder::new(CardId::from_raw(id.0 as u32), name)
            .card_types(vec![CardType::Creature])
            .build();
        let mut object = Object::from_card(id, &card, owner, Zone::Hand);
        object
            .abilities_mut()
            .push(Ability::static_ability(StaticAbility::make_colorless(
                ObjectFilter::source(),
            )));
        game.add_object(object);
        id
    }

    fn entry_timestamp(game: &GameState, id: ObjectId) -> u64 {
        game.effect_store
            .continuous_effects
            .get_entry_timestamp(id)
            .expect("battlefield permanent should have an entry timestamp")
    }

    #[test]
    fn simultaneous_entrants_receive_timestamps_in_the_active_players_order() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let first = create_hand_creature_with_static_effect(&mut game, "First Drone", alice);
        let second = create_hand_creature_with_static_effect(&mut game, "Second Drone", alice);
        let mut dm = ReverseOrderDm {
            prompts: Vec::new(),
        };
        let mut ctx = ExecutionContext::new(ObjectId::from_raw(9_041), alice, &mut dm);

        let outcomes = move_to_battlefield_batch_with_options(
            &mut game,
            &mut ctx,
            vec![
                (first, BattlefieldEntryOptions::preserve(false)),
                (second, BattlefieldEntryOptions::preserve(false)),
            ],
        )
        .expect("replacement operation must execute successfully in this scenario");
        let ids: Vec<ObjectId> = outcomes
            .iter()
            .map(|outcome| match outcome.assert_without_additions() {
                BattlefieldEntryOutcome::Moved(id) => *id,
                BattlefieldEntryOutcome::Redirected(_) | BattlefieldEntryOutcome::Prevented => {
                    panic!("both permanents should enter")
                }
            })
            .collect();

        assert_eq!(
            dm.prompts.len(),
            1,
            "the active player is asked once per batch"
        );
        // The player put the second entrant first, so it holds the older timestamp.
        assert!(
            entry_timestamp(&game, ids[1]) < entry_timestamp(&game, ids[0]),
            "CR 613.7j: the chosen order decides the relative timestamps"
        );
    }

    #[test]
    fn simultaneous_entry_without_two_relevant_entrants_asks_nothing() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let relevant = create_hand_creature_with_static_effect(&mut game, "Lone Drone", alice);
        let plain_id = game.new_object_id();
        let plain_card = CardBuilder::new(CardId::from_raw(plain_id.0 as u32), "Plain Bear")
            .card_types(vec![CardType::Creature])
            .build();
        game.add_object(Object::from_card(plain_id, &plain_card, alice, Zone::Hand));
        let mut dm = ReverseOrderDm {
            prompts: Vec::new(),
        };
        let mut ctx = ExecutionContext::new(ObjectId::from_raw(9_042), alice, &mut dm);

        let outcomes = move_to_battlefield_batch_with_options(
            &mut game,
            &mut ctx,
            vec![
                (relevant, BattlefieldEntryOptions::preserve(false)),
                (plain_id, BattlefieldEntryOptions::preserve(false)),
            ],
        )
        .expect("replacement operation must execute successfully in this scenario");
        assert!(outcomes.iter().all(|outcome| matches!(
            outcome.assert_without_additions(),
            BattlefieldEntryOutcome::Moved(_)
        )));
        assert!(dm.prompts.is_empty());
    }

    #[test]
    fn pending_batch_entry_stops_before_later_prompts_and_rolls_back_payments() {
        struct Answers {
            calls: usize,
            pause_second: bool,
            pending: bool,
        }
        impl DecisionMaker for Answers {
            fn decide_boolean(
                &mut self,
                _: &GameState,
                _: &crate::decisions::context::BooleanContext,
            ) -> bool {
                self.calls += 1;
                self.pending = self.pause_second && self.calls == 2;
                !self.pending
            }
            fn awaiting_choice(&self) -> bool {
                self.pending
            }
        }
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let card = crate::card::CardBuilder::new(crate::ids::CardId::new(), "Batch land")
            .card_types(vec![crate::types::CardType::Land])
            .build();
        let mut requests = Vec::new();
        let mut shields = Vec::new();
        for _ in 0..3 {
            let object = game.create_object_from_card(&card, alice, Zone::Hand);
            shields.push(game.effect_store.replacement_effects.add_one_shot_effect(
                crate::replacement::ReplacementEffect::with_matcher(
                    object,
                    alice,
                    crate::events::zones::matchers::WouldEnterBattlefieldMatcher::new(
                        crate::target::ObjectFilter::specific(object),
                    ),
                    crate::replacement::ReplacementAction::InteractivePayLifeOrEnterTapped {
                        life_cost: 2,
                    },
                ),
            ));
            requests.push((object, BattlefieldEntryOptions::preserve(false)));
        }
        let mut dm = Answers {
            calls: 0,
            pause_second: true,
            pending: false,
        };
        let mut ctx = ExecutionContext::new(requests[0].0, alice, &mut dm);
        let pending = move_to_battlefield_batch_with_options(&mut game, &mut ctx, requests.clone())
            .expect("replacement operation must execute successfully in this scenario");
        drop(ctx);
        assert_eq!(
            dm.calls, 2,
            "a pending prompt must stop the batch immediately"
        );
        assert!(pending.iter().all(|result| matches!(
            result.assert_without_additions(),
            BattlefieldEntryOutcome::Prevented
        )));
        assert_eq!(game.player(alice).unwrap().life, 20);
        for (object, _) in &requests {
            assert_eq!(game.object(*object).unwrap().zone, Zone::Hand);
        }
        for effect in &shields {
            assert!(
                game.effect_store
                    .replacement_effects
                    .get_effect(*effect)
                    .is_some()
            );
        }
        assert!(game.take_pending_trigger_events().is_empty());
        dm.calls = 0;
        dm.pause_second = false;
        dm.pending = false;
        let mut ctx = ExecutionContext::new(requests[0].0, alice, &mut dm);
        let completed = move_to_battlefield_batch_with_options(&mut game, &mut ctx, requests)
            .expect("replacement operation must execute successfully in this scenario");
        assert!(completed.iter().all(|result| matches!(
            result.assert_without_additions(),
            BattlefieldEntryOutcome::Moved(_)
        )));
        assert_eq!(game.player(alice).unwrap().life, 14);
        for effect in &shields {
            assert!(
                game.effect_store
                    .replacement_effects
                    .get_effect(*effect)
                    .is_none()
            );
        }
    }
}

#[cfg(test)]
#[path = "entry_tapped_tests.rs"]
mod entry_tapped_tests;

#[cfg(test)]
mod authored_attachment_entry_contract_tests {
    use super::*;
    use crate::ability::Ability;
    use crate::ids::{CardId, PlayerId};
    use crate::object::{AttachmentTarget, AuraAttachmentFilter};
    use crate::static_abilities::StaticAbility;
    use crate::types::{CardType, Subtype};
    fn definitions() -> (crate::cards::CardDefinition, crate::cards::CardDefinition) {
        let aura = crate::CardDefinitionBuilder::new(CardId::new(), "Requested aura")
            .card_types(vec![CardType::Enchantment])
            .subtypes(vec![Subtype::Aura])
            .with_ability(Ability::static_ability(StaticAbility::enchant(
                AuraAttachmentFilter::Object(crate::target::ObjectFilter::creature()),
            )))
            .build();
        let source = crate::CardDefinitionBuilder::new(CardId::new(), "Entry owner")
            .card_types(vec![CardType::Artifact])
            .build();
        (aura, source)
    }
    #[test]
    fn illegal_authored_aura_attachment_does_not_commit_entry() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let (aura, source) = definitions();
        let parent = game.create_object_from_definition(&source, alice, Zone::Battlefield);
        let target = game.create_object_from_definition(&source, alice, Zone::Battlefield);
        let original = game.create_object_from_definition(&aura, alice, Zone::Graveyard);
        game.take_pending_trigger_events();
        let ids = game.next_object_id_counter();
        let objects = game.objects_in_deterministic_order().len();
        let mut ctx = ExecutionContext::new_default(parent, alice);
        let _receipt = move_to_battlefield_with_options(
            &mut game,
            &mut ctx,
            original,
            BattlefieldEntryOptions::preserve(false)
                .with_entry_attachment(Some(AttachmentTarget::Object(target))),
        )
        .unwrap();
        assert!(
            game.object(original)
                .is_some_and(|object| object.zone == Zone::Graveyard),
            "an Aura with an illegal specified attachment stays in its original zone"
        );
        assert_eq!(game.next_object_id_counter(), ids);
        assert_eq!(game.objects_in_deterministic_order().len(), objects);
        assert_eq!(game.battlefield.len(), 2);
        assert!(game.object(target).unwrap().attachments.is_empty());
        assert!(
            game.take_pending_trigger_events().is_empty(),
            "a rejected entry publishes no completed movement or ETB"
        );
    }
    #[test]
    fn legal_authored_aura_attachment_is_present_when_entry_is_published() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let alice = PlayerId::from_index(0);
        let (aura, source) = definitions();
        let parent = game.create_object_from_definition(&source, alice, Zone::Battlefield);
        let creature = crate::CardDefinitionBuilder::new(CardId::new(), "Attachment target")
            .card_types(vec![CardType::Creature])
            .power_toughness(crate::card::PowerToughness::fixed(2, 2))
            .build();
        let target = game.create_object_from_definition(&creature, alice, Zone::Battlefield);
        let original = game.create_object_from_definition(&aura, alice, Zone::Graveyard);
        game.take_pending_trigger_events();
        let mut ctx = ExecutionContext::new_default(parent, alice);
        let _receipt = move_to_battlefield_with_options(
            &mut game,
            &mut ctx,
            original,
            BattlefieldEntryOptions::preserve(false)
                .with_entry_attachment(Some(AttachmentTarget::Object(target))),
        )
        .unwrap();
        assert!(game.object(original).is_none());
        let attached = game.object(target).unwrap().attachments.clone();
        assert_eq!(attached.len(), 1);
        assert_eq!(
            game.object(attached[0]).unwrap().attached_to,
            Some(AttachmentTarget::Object(target))
        );
        let events = game.take_pending_trigger_events();
        assert_eq!(
            events
                .iter()
                .filter(|event| event.kind() == crate::events::EventKind::EnterBattlefield)
                .count(),
            1
        );
    }
}

#[cfg(test)]
mod replacement_invalid_entry_answer_contract_tests {
    use super::*;
    use crate::replacement::{ReplacementAction, ReplacementEffect};
    struct Answer(Vec<usize>);
    impl crate::decision::DecisionMaker for Answer {
        fn decide_options(
            &mut self,
            _: &GameState,
            _: &crate::decisions::context::SelectOptionsContext,
        ) -> Vec<usize> {
            self.0.clone()
        }
    }
    fn invalid(indices: Vec<usize>) {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let source = game.create_object_from_card(
            &crate::card::CardBuilder::new(crate::ids::CardId::new(), "Entry choice source")
                .card_types(vec![crate::types::CardType::Enchantment])
                .build(),
            alice,
            Zone::Battlefield,
        );
        let entrant = game.create_object_from_card(
            &crate::card::CardBuilder::new(crate::ids::CardId::new(), "Entry choice land")
                .card_types(vec![crate::types::CardType::Land])
                .build(),
            alice,
            Zone::Hand,
        );
        let mut shields = Vec::new();
        for action in [
            ReplacementAction::EnterTapped,
            ReplacementAction::EnterUntapped,
        ] {
            shields.push(game.effect_store.replacement_effects.add_one_shot_effect(
                ReplacementEffect::with_matcher(
                    source,
                    alice,
                    crate::events::zones::matchers::WouldEnterBattlefieldMatcher::new(
                        crate::target::ObjectFilter::specific(entrant),
                    ),
                    action,
                ),
            ));
        }
        game.take_pending_trigger_events();
        let ids = game.next_object_id_counter();
        let mut dm = Answer(indices);
        let result =
            game.move_object_with_etb_processing_with_dm(entrant, Zone::Battlefield, &mut dm);
        assert!(
            matches!(
                result,
                Err(crate::effects::ExecutionError::InternalError(_))
            ),
            "entry must not treat malformed replacement input as an authorized default"
        );
        assert_eq!(game.object(entrant).unwrap().zone, Zone::Hand);
        assert_eq!(game.next_object_id_counter(), ids);
        for shield in shields {
            assert!(
                game.effect_store
                    .replacement_effects
                    .get_effect(shield)
                    .is_some()
            );
        }
        assert!(game.take_pending_trigger_events().is_empty());
    }
    #[test]
    fn entry_empty_answer_is_invalid() {
        invalid(vec![]);
    }
    #[test]
    fn entry_out_of_range_answer_is_invalid() {
        invalid(vec![usize::MAX]);
    }
    #[test]
    fn entry_multiple_answers_are_invalid() {
        invalid(vec![0, 1]);
    }
}

#[cfg(test)]
#[path = "battlefield_entry_preparation_tests.rs"]
mod preparation_tests;

/// Creation and movement obey the same native simultaneous-entry timestamps.
pub(crate) fn order_simultaneous_creation_entry_timestamps(
    game: &mut GameState, ctx: &mut ExecutionContext, entries: &[ObjectId],
) -> Result<bool, ExecutionError> {
    if entries.len() < 2 {
        return Ok(true);
    }
    let relevant = entries.iter().copied()
        .filter(|id| entry_timestamp_matters(game, *id)).collect::<Vec<_>>();
    if relevant.len() < 2 {
        return Ok(true);
    }
    let Some(order) = choose_simultaneous_timestamp_order(game, ctx.decision_maker, &relevant) else {
        return Ok(false);
    };
    for id in order {
        game.effect_store.continuous_effects.record_entry(id);
        // Entry attachments have their own timestamps (CR 613.7e). Give
        // them the same relative order as their simultaneous entries.
        if game.object(id).is_some_and(|object| object.attached_to.is_some()) {
            game.effect_store.continuous_effects.record_attachment(id);
        }
    }
    game.mark_continuous_state_dirty();
    Ok(true)
}
