//! Grant temporary "you may cast/play this tagged card" permissions.

use crate::effect::EffectOutcome;
use crate::effects::EffectExecutor;
use crate::effects::helpers::resolve_player_filter;
use crate::effects::{ExecutionContext, ExecutionError};
use crate::filter::ObjectFilterExt as _;
use crate::game_state::GameState;
use crate::grant::Grantable;
use crate::grant_registry::{GrantSource, PlayFromConstraints};
use crate::tag::TagKey;
use crate::target::{ObjectFilter, PlayerFilter};
pub use ironsmith_core::GrantPlayTaggedDuration;

/// Grant temporary permission to cast or play cards tagged in the current context.
#[derive(Debug, Clone, PartialEq)]
pub struct GrantPlayTaggedEffect {
    pub tag: TagKey,
    pub player: PlayerFilter,
    pub duration: GrantPlayTaggedDuration,
    /// Authored duration placement and tagged-card reference wording.
    /// Gameplay semantics remain in the ordinary typed grant fields.
    pub surface: Option<ironsmith_core::GrantPlayTaggedSurface>,
    pub allow_land: bool,
    pub mana_spend_mode: ironsmith_core::value_model::ManaSpendMode,
    /// Require exact selected-grant authority for this casting conversion.
    pub permission_bound_mana: bool,
    pub exact_tagged_objects: bool,
    /// Compatibility predicate for older compiled-text pattern matchers.
    /// True for both `AnyColor` and `AnyType`.
    pub allow_any_color_for_cast: bool,
    pub while_on_top_of_library: bool,
    pub filter: Option<ObjectFilter>,
    /// Restriction on the proposed spell, checked when casting a face.
    pub spell_filter: Option<ObjectFilter>,
    /// When present, the persistent grant is active only on turns in which
    /// this counter type was put on the resolving ability's source.
    pub during_turns_counter_put_on_source: Option<crate::object::CounterType>,
    /// Additional mana cost imposed on nonland cards cast through this exact
    /// tagged play permission.
    pub spell_cost_increase: Option<crate::mana::ManaCost>,
    /// When present, `spell_cost_increase` applies only if none of the cast
    /// spell's chosen targets matches this filter.
    pub spell_cost_increase_unless_targets: Option<ObjectFilter>,
    /// Mana reduction for spells cast through this exact permission.
    pub spell_cost_reduction: Option<crate::mana::ManaCost>,
    /// Whether a land played through this exact tagged permission enters
    /// tapped.
    pub lands_enter_tapped: bool,
    /// True when the granted pool holds more than one card, selecting plural
    /// "cast spells from among those exiled cards" wording over the singular
    /// "cast that card this turn". Purely cosmetic; resolution is unaffected.
    pub cast_pool_is_plural: bool,
    /// Total number of plays shared by the tagged collection. The choice of
    /// card is deferred until a card is actually played.
    pub max_plays: Option<u32>,
    pub alternative_cost: Option<crate::cost::TotalCost>,
    /// When present, the persistent grant is active only during turns in
    /// which its player attacked with enough matching creatures.
    pub during_turns_attacked_with: Option<ironsmith_core::effect::AttackedWithTurnCondition>,
    /// When true, the persistent grant is active only while its player has
    /// already cast another spell this turn.
    pub during_turns_cast_another_spell: bool,
    /// Generic reduction per opponent for spells cast through this
    /// permission ("That spell has undaunted", CR 702.125a).
    pub spell_cost_reduction_per_opponent: u32,
    /// "during your turn": usable only while its player is active.
    pub during_your_turns: bool,
    /// Each X in `alternative_cost` is the granted card's mana value.
    pub alternative_cost_x_is_mana_value: bool,
    /// "you may play them if you control a Wizard" (Flameshape): a lasting
    /// permission usable only while its player controls a matching
    /// permanent.
    pub while_player_controls: Option<ObjectFilter>,
    /// A resolving effect duration: ends permanently when its player no longer controls a match.
    pub control_duration: Option<ObjectFilter>,
    /// "If you do, it enters tapped" (Kaldring, the Rimestaff): the land
    /// played or permanent spell cast through this permission enters tapped.
    pub permanents_enter_tapped: bool,
    /// "the player who exiled it may play it" (Vulcan Mind-Meld): each
    /// tagged card's permission belongs to its recorded exiler.
    pub beneficiary_is_each_exiler: bool,
    /// "If you do, it has <keyword>" (Chiss-Goria, Forge Tyrant): static
    /// abilities the spell cast through this permission has as it is put on
    /// the stack, before its total cost is determined (CR 601.2a, 601.2f).
    pub cast_this_way_statics: Vec<crate::static_abilities::StaticAbility>,
}

impl GrantPlayTaggedEffect {
    pub fn new(
        tag: impl Into<TagKey>,
        player: PlayerFilter,
        duration: GrantPlayTaggedDuration,
        allow_land: bool,
        mana_spend_mode: impl Into<ironsmith_core::value_model::ManaSpendMode>,
    ) -> Self {
        let mana_spend_mode = mana_spend_mode.into();
        Self {
            tag: tag.into(),
            player,
            duration,
            surface: None,
            allow_land,
            mana_spend_mode,
            permission_bound_mana: false,
            exact_tagged_objects: false,
            allow_any_color_for_cast: mana_spend_mode.allows_any_color(),
            while_on_top_of_library: false,
            filter: None,
            spell_filter: None,
            during_turns_counter_put_on_source: None,
            spell_cost_increase: None,
            spell_cost_increase_unless_targets: None,
            spell_cost_reduction: None,
            lands_enter_tapped: false,
            cast_pool_is_plural: false,
            max_plays: None,
            alternative_cost: None,
            during_turns_attacked_with: None,
            during_turns_cast_another_spell: false,
            spell_cost_reduction_per_opponent: 0,
            during_your_turns: false,
            alternative_cost_x_is_mana_value: false,
            while_player_controls: None,
            control_duration: None,
            permanents_enter_tapped: false,
            beneficiary_is_each_exiler: false,
            cast_this_way_statics: Vec::new(),
        }
    }

    pub fn with_spell_cost_reduction_per_opponent(mut self, amount: u32) -> Self {
        self.spell_cost_reduction_per_opponent = amount;
        self
    }

    pub fn during_turns_cast_another_spell(mut self) -> Self {
        self.during_turns_cast_another_spell = true;
        self
    }

    pub fn during_turns_attacked_with(
        mut self,
        condition: ironsmith_core::effect::AttackedWithTurnCondition,
    ) -> Self {
        self.during_turns_attacked_with = Some(condition);
        self
    }

    pub fn with_alternative_cost(mut self, cost: crate::cost::TotalCost) -> Self {
        self.alternative_cost = Some(cost);
        self
    }

    pub fn cast_pool_is_plural(mut self, plural: bool) -> Self {
        self.cast_pool_is_plural = plural;
        self
    }

    pub fn with_max_plays(mut self, max_plays: Option<u32>) -> Self {
        self.max_plays = max_plays;
        self
    }

    pub fn with_surface(mut self, surface: ironsmith_core::GrantPlayTaggedSurface) -> Self {
        self.surface = Some(surface);
        self
    }

    pub fn with_mana_spend_mode(
        mut self,
        mode: ironsmith_core::value_model::ManaSpendMode,
    ) -> Self {
        self.mana_spend_mode = mode;
        self.allow_any_color_for_cast = mode.allows_any_color();
        self
    }

    /// Oracle clause appended to a temporary cast permission.
    pub fn mana_spend_cast_clause(&self, spell_reference: &str) -> Option<String> {
        // The permission's holder spends the mana: "that creature's
        // controller may play that card and they may spend mana as though it
        // were mana of any color" (Curse of Hospitality).
        let spender = if matches!(self.player, PlayerFilter::You) {
            "you"
        } else {
            "they"
        };
        match self.mana_spend_mode {
            ironsmith_core::value_model::ManaSpendMode::Normal => None,
            ironsmith_core::value_model::ManaSpendMode::AnyColor => Some(format!(
                "{spender} may spend mana as though it were mana of any color to cast {spell_reference}"
            )),
            ironsmith_core::value_model::ManaSpendMode::AnyType => Some(format!(
                "mana of any type can be spent to cast {spell_reference}"
            )),
            ironsmith_core::value_model::ManaSpendMode::ColorlessAsAnyColor => Some(format!(
                "{spender} may spend colorless mana as though it were mana of any color to cast {spell_reference}"
            )),
        }
    }

    /// The flexible-mana rider appended to a permission sentence, including
    /// its joiner: either ", and <clause>" or, when authored as a separate
    /// sentence, ". If you cast a spell this way, ...".
    pub fn mana_spend_cast_suffix(&self, spell_reference: &str) -> Option<String> {
        if self
            .surface
            .as_ref()
            .is_some_and(|surface| surface.mana_spend_followup)
        {
            let (mana, kind) = match self.mana_spend_mode {
                ironsmith_core::value_model::ManaSpendMode::Normal => return None,
                ironsmith_core::value_model::ManaSpendMode::AnyColor => ("mana", "color"),
                ironsmith_core::value_model::ManaSpendMode::AnyType => ("mana", "type"),
                ironsmith_core::value_model::ManaSpendMode::ColorlessAsAnyColor => {
                    ("colorless mana", "color")
                }
            };
            if self.mana_spend_mode == ironsmith_core::value_model::ManaSpendMode::AnyType
                && self
                    .surface
                    .as_ref()
                    .is_some_and(|surface| surface.mana_spend_passive)
            {
                return Some(
                    ". If you cast a spell this way, mana of any type can be spent to cast it"
                        .to_string(),
                );
            }
            return Some(format!(
                ". If you cast a spell this way, you may spend {mana} as though it were mana of any {kind} to cast it"
            ));
        }
        self.mana_spend_cast_clause(spell_reference)
            .map(|clause| format!(", and {clause}"))
    }

    pub fn while_on_top_of_library(mut self) -> Self {
        self.while_on_top_of_library = true;
        self
    }

    pub fn while_on_top_of_library_if(mut self, enabled: bool) -> Self {
        self.while_on_top_of_library = enabled;
        self
    }

    pub fn with_filter(mut self, filter: ObjectFilter) -> Self {
        self.filter = Some(filter);
        self
    }

    pub fn during_turns_counter_put_on_source(
        mut self,
        counter_type: crate::object::CounterType,
    ) -> Self {
        self.during_turns_counter_put_on_source = Some(counter_type);
        self
    }

    pub fn with_spell_cost_reduction(mut self, cost: crate::mana::ManaCost) -> Self {
        self.spell_cost_reduction = Some(cost);
        self
    }

    pub fn with_spell_cost_increase(mut self, cost: crate::mana::ManaCost) -> Self {
        self.spell_cost_increase = Some(cost);
        self
    }

    pub fn with_spell_cost_increase_unless_targets(mut self, filter: ObjectFilter) -> Self {
        self.spell_cost_increase_unless_targets = Some(filter);
        self
    }

    pub fn with_lands_enter_tapped(mut self, enabled: bool) -> Self {
        self.lands_enter_tapped = enabled;
        self
    }

    pub fn until_your_next_turn(tag: impl Into<TagKey>, player: PlayerFilter) -> Self {
        Self::new(
            tag,
            player,
            GrantPlayTaggedDuration::UntilYourNextTurnEnd,
            true,
            false,
        )
    }

    /// Compute the turn number corresponding to the end of `player`'s next turn.
    ///
    /// This simulates `GameState::next_turn` turn selection logic (including
    /// multiplayer turn order, queued extra turns, and skipped turns) without
    /// mutating game state.
    fn next_turn_number_for_player(game: &GameState, player: crate::ids::PlayerId) -> u32 {
        game.next_turn_number_if_player_stayed(player)
    }

    fn duration_player(
        &self,
        controller: crate::ids::PlayerId,
        holder: crate::ids::PlayerId,
    ) -> crate::ids::PlayerId {
        // "Your" names the effect controller, independently of the permission holder.
        if matches!(
            self.duration,
            GrantPlayTaggedDuration::UntilYourNextEndStep
                | GrantPlayTaggedDuration::UntilYourNextTurnEnd
                | GrantPlayTaggedDuration::UntilYourNextTurnStart
                | GrantPlayTaggedDuration::DuringYourNextTurn
                | GrantPlayTaggedDuration::UntilEndOfCombatOnYourNextTurn
        ) {
            controller
        } else {
            holder
        }
    }

    fn expires_end_of_turn(&self, game: &GameState, player: crate::ids::PlayerId) -> u32 {
        match self.duration {
            GrantPlayTaggedDuration::UntilEndOfTurn => game.turn.turn_number,
            GrantPlayTaggedDuration::UntilYourNextTurnStart
            | GrantPlayTaggedDuration::UntilPlayerNextTurnStart => {
                Self::next_turn_number_for_player(game, player).saturating_sub(1)
            }
            GrantPlayTaggedDuration::UntilYourNextTurnEnd
            | GrantPlayTaggedDuration::UntilPlayerNextTurnEnd
            | GrantPlayTaggedDuration::DuringYourNextTurn
            | GrantPlayTaggedDuration::DuringPlayerNextTurn
            | GrantPlayTaggedDuration::UntilEndOfCombatOnPlayerNextTurn
            | GrantPlayTaggedDuration::UntilEndOfCombatOnYourNextTurn => {
                Self::next_turn_number_for_player(game, player)
            }
            GrantPlayTaggedDuration::UntilYourNextEndStep
            | GrantPlayTaggedDuration::UntilPlayerNextEndStep => {
                // Play permissions use `GrantSource::EffectUntilPlayerNextEndStep`,
                // which tracks the real end-step boundary. This turn number
                // only bounds the companion mana-spend permission: through
                // the turn containing the player's next end step.
                if game.turn_players().contains(&player)
                    && !matches!(
                        game.turn.step,
                        Some(crate::game_state::Step::End | crate::game_state::Step::Cleanup)
                    )
                {
                    game.turn.turn_number
                } else {
                    Self::next_turn_number_for_player(game, player)
                }
            }
            GrantPlayTaggedDuration::UntilSourceExilesAnother => u32::MAX,
            GrantPlayTaggedDuration::ForAsLongAsExiled | GrantPlayTaggedDuration::AfterCurrentTurnForAsLongAsExiled => u32::MAX,
            GrantPlayTaggedDuration::ForAsLongAsYouControlSource => u32::MAX,
            GrantPlayTaggedDuration::ForAsLongAsSourceOnBattlefield => u32::MAX,
        }
    }
}

crate::effect_defaults!(GrantPlayTaggedEffect => GrantPlayTaggedEffect;
    TargetingCapability, CostCapability, PreparedActionCapability, ManaProductionCapability
);

impl crate::effects::EffectStructure for GrantPlayTaggedEffect {
    fn visit_child_effects(&self, visitor: &mut dyn FnMut(&crate::effect::Effect)) {
        if let Some(cost) = &self.alternative_cost {
            crate::ability::visit_total_cost_owned_effects(cost, visitor);
        }
    }
}

impl crate::effects::EffectForecast for GrantPlayTaggedEffect {
    fn forecast_children(&self) -> crate::effects::ForecastChildren {
        crate::effects::ForecastChildren::Deferred
    }
}

impl EffectExecutor for GrantPlayTaggedEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        let previous_permissions = std::mem::take(&mut ctx.last_play_permissions);
        let same_play_tag = ctx.last_play_permission_tag.take().as_ref() == Some(&self.tag);
        // A rider on a control-duration permission cannot outlive that
        // permission or authorize another independently granted cast.
        let permission_bound_mana = self.permission_bound_mana
            || (self.control_duration.is_some() && !self.mana_spend_mode.is_normal());
        if self.alternative_cost.as_ref().is_some_and(|cost| cost.as_all().is_none()
            || cost.as_all().is_some_and(|components| components.iter().any(|cost| cost.dynamic_mana_cost_ref().is_some()))) {
            return Err(ExecutionError::InternalError("temporary casting price requires an announced flat cost".into()));
        }
        if self.duration == GrantPlayTaggedDuration::ForAsLongAsSourceOnBattlefield {
            if self.mana_spend_mode != ironsmith_core::value_model::ManaSpendMode::Normal
                || self.while_on_top_of_library || self.during_turns_counter_put_on_source.is_some()
                || self.during_turns_attacked_with.is_some() || self.during_turns_cast_another_spell
            { return Err(ExecutionError::IncompleteEvidence("unsupported extra source-lifetime permission scope".into())); }
            if !game.object(ctx.source).is_some_and(|source| source.zone == crate::zone::Zone::Battlefield)
                || game.is_phased_out(ctx.source)
            { return Ok(EffectOutcome::count(0)); }
        }
        if permission_bound_mana && (self.mana_spend_mode.is_normal()
            || self.alternative_cost.is_some() || self.while_on_top_of_library || self.during_turns_counter_put_on_source.is_some()
            || self.during_turns_attacked_with.is_some() || self.during_turns_cast_another_spell
            || matches!(self.duration, GrantPlayTaggedDuration::UntilSourceExilesAnother
                | GrantPlayTaggedDuration::ForAsLongAsYouControlSource | GrantPlayTaggedDuration::ForAsLongAsSourceOnBattlefield))
        { return Err(ExecutionError::IncompleteEvidence("unsupported marked tagged-permission scope".into())); }
        let player_is_each_tagged_owner = matches!(
            &self.player,
            PlayerFilter::OwnerOf(crate::target::ObjectRef::Tagged(tag))
                | PlayerFilter::AliasedOwnerOf(crate::target::ObjectRef::Tagged(tag))
                if tag == &self.tag
        );
        let fixed_player_id = if player_is_each_tagged_owner || self.beneficiary_is_each_exiler {
            None
        } else {
            Some(resolve_player_filter(game, &self.player, ctx)?)
        };
        if (permission_bound_mana || self.duration == GrantPlayTaggedDuration::ForAsLongAsSourceOnBattlefield)
            && (self.tag.as_str() == ironsmith_core::SOURCE_EXILED_TAG || ctx.get_tagged_all(self.tag.as_str()).is_none())
        { return Err(ExecutionError::IncompleteEvidence("source-lifetime permission lost its exact exile antecedent".into())); }
        let snapshots = ctx.get_tagged_all(self.tag.as_str()).cloned().or_else(|| {
            if permission_bound_mana || self.duration == GrantPlayTaggedDuration::ForAsLongAsSourceOnBattlefield { return None; }

            // "You may play the exiled card this turn" on a linked source
            // with no exile in this resolution names its linked card
            // (CR 607.2a).
            (self.tag.as_str() == "__source_exiled__" || self.tag.as_str() == crate::tag::PRIOR_EXILED_CARD_TAG).then(|| {
                let linked = game
                    .get_exiled_with_source_links(ctx.source)
                    .iter()
                    .filter_map(|id| game.object(*id))
                    .map(|object| crate::snapshot::ObjectSnapshot::from_object(object, game))
                    .collect::<Vec<_>>();
                if !linked.is_empty() || self.tag.as_str() == crate::tag::PRIOR_EXILED_CARD_TAG {
                    return linked;
                }
                // Sorted by tag so grant order is identical on every peer.
                let mut helper_tags = ctx
                    .tagged_objects
                    .iter()
                    .filter(|(tag, _)| tag.as_str().starts_with("__sentence_helper_exiled"))
                    .collect::<Vec<_>>();
                helper_tags.sort_by(|(left, _), (right, _)| left.as_str().cmp(right.as_str()));
                helper_tags
                    .into_iter()
                    .flat_map(|(_, snapshots)| snapshots.iter().cloned())
                    .collect::<Vec<_>>()
            })
        });
        // "you may cast this card from your graveyard ..." in the card's own
        // ability: the permission names the ability's source card (CR
        // 113.7a), found through its last-known snapshot and stable identity
        // after a zone change; the characteristic filter keeps the named zone.
        let snapshots = snapshots.or_else(|| {
            (self.tag.as_str() == crate::tag::SOURCE_OBJECT_TAG
                && !permission_bound_mana
                && self.duration != GrantPlayTaggedDuration::ForAsLongAsSourceOnBattlefield)
                .then(|| {
                    game.object(ctx.source)
                        .map(|source| crate::snapshot::ObjectSnapshot::from_object(source, game))
                        .or_else(|| ctx.source_snapshot.clone())
                })
                .flatten()
                .map(|snapshot| vec![snapshot])
        });
        let Some(snapshots) = snapshots.filter(|snapshots| !snapshots.is_empty()) else {
            return Ok(EffectOutcome::count(0));
        };

        let first_grant = game.effect_store.grant_registry.grants.len();
        let mut granted = 0usize;
        let mut seen = std::collections::HashSet::new();
        let mut shared_usage_by_player = std::collections::HashMap::new();
        // Ordered: permissions are pushed into a game-state Vec per player.
        let mut mana_permission_stable_ids =
            std::collections::BTreeMap::<crate::ids::PlayerId, Vec<crate::ids::StableId>>::new();
        for mut snapshot in snapshots {
            // CR 400.7j: a card this resolution itself just exiled ("exiles a
            // card from their hand and may play that card") is the object
            // the permission names, even when it was chosen in another zone.
            if snapshot.zone != crate::zone::Zone::Exile
                && game.object(snapshot.object_id).is_none()
                && let Some(arrival) = ctx
                    .get_tagged_all(crate::tag::SOURCE_EXILED_THIS_RESOLUTION_TAG)
                    .and_then(|exiled| exiled.iter().find(|card| card.stable_id == snapshot.stable_id))
            {
                // Use the actual arrival, including face-down library cards.
                // A later visit to exile must not inherit this permission.
                snapshot = arrival.clone();
            } else if snapshot.zone != crate::zone::Zone::Exile
                && game.object(snapshot.object_id).is_none()
                && let Some(floor) = ctx.resolution_object_id_floor
                && let Some(current) = game.find_object_by_stable_id(snapshot.stable_id)
                && current.0 >= floor.0
                && game
                    .object(current)
                    .is_some_and(|object| object.zone == crate::zone::Zone::Exile)
            {
                snapshot.object_id = current;
                snapshot.zone = crate::zone::Zone::Exile;
            }
            // An open-ended exile permission names this exile incarnation.
            // Leaving and later reentering exile must not revive it, and a
            // card that left before this instruction resolves gets no grant.
            if (permission_bound_mana || matches!(self.duration, GrantPlayTaggedDuration::ForAsLongAsExiled | GrantPlayTaggedDuration::AfterCurrentTurnForAsLongAsExiled | GrantPlayTaggedDuration::ForAsLongAsSourceOnBattlefield))
                && (snapshot.zone != crate::zone::Zone::Exile
                    || !game.object(snapshot.object_id).is_some_and(|object|
                        object.zone == crate::zone::Zone::Exile))
            { continue; }
            let mut object_id = snapshot.object_id;
            if game.object(object_id).is_none() {
                if self.alternative_cost.is_some() || self.exact_tagged_objects { continue; }
                if let Some(found) = game.find_object_by_stable_id(snapshot.stable_id) {
                    object_id = found;
                } else {
                    continue;
                }
            }

            let Some(object) = game.object(object_id) else {
                continue;
            };
            let filter_ctx = ctx.filter_context(game);
            // The permission names a card that is no longer on the
            // battlefield ("you may cast it if it's a creature spell"); a
            // default battlefield zone on its characteristic filter describes
            // the noun, not where the card must be.
            let matches_characteristics = |filter: &ObjectFilter| {
                let unzoned;
                let filter = if filter.zone == Some(crate::zone::Zone::Battlefield)
                    && object.zone != crate::zone::Zone::Battlefield
                {
                    let mut copy = filter.clone();
                    copy.zone = None;
                    unzoned = copy;
                    &unzoned
                } else {
                    filter
                };
                // Evaluate the proposed face-up spell without exposing the face
                // to other filters or changing the card's state in exile.
                if object.zone == crate::zone::Zone::Exile && game.is_face_down(object_id) {
                    let mut face = crate::snapshot::ObjectSnapshot::from_object(object, game);
                    face.face_down = false;
                    filter.matches_snapshot(&face, &filter_ctx, game)
                } else {
                    filter.matches(object, &filter_ctx, game)
                }
            };
            if self
                .filter
                .as_ref()
                .is_some_and(|filter| !matches_characteristics(filter))
            {
                continue;
            }
            let object_is_land = object.is_land();
            // A permission to *cast* a card still covers a land card cast face
            // down (morph, disguise: CR 702.37c, 702.168a), but never playing
            // it as a land (Gonti, Lord of Luxury and Zoetic Cavern).
            let face_down_land_cast = !self.allow_land
                && object_is_land
                && self.spell_filter.is_none()
                && self.alternative_cost.is_none()
                && crate::decision::spell_can_be_cast_face_down(game, object);
            // A permission to *cast* a modal DFC whose front face is a spell
            // (Akoum Warrior // Akoum Teeth) never lets its land face be
            // played (CR 712.12, 305.9): only nonland proposed faces qualify.
            let land_face_excluded = !self.allow_land
                && !object_is_land
                && self.spell_filter.is_none()
                && crate::decision::linked_other_face_land_definition(game, object).is_some();
            if (!self.allow_land && object_is_land && self.spell_filter.is_none() && self.alternative_cost.is_none()
                    && !face_down_land_cast)
                || !seen.insert(object_id)
            {
                continue;
            }
            let object_stable_id = object.stable_id;
            let object_zone = object.zone;
            let object_owner = object.owner;
            // "cast it ... as an Adventure" (Hildibrand Manderville): the
            // Adventure-subtype filter names the proposed spell face, but an
            // adventurer card also matches "Adventure" through its linked
            // face. Bind the permission to the Adventure half itself so the
            // creature face is never authorized (CR 715.3, 715.4).
            let adventure_face_name = self
                .spell_filter
                .as_ref()
                .filter(|filter| filter.subtypes.contains(&crate::types::Subtype::Adventure))
                .filter(|_| !object.zone_subtypes().contains(&crate::types::Subtype::Adventure))
                .and_then(|_| object.other_face_name.as_deref().map(str::to_string));
            // "the player who exiled it may play it" (Vulcan Mind-Meld): the
            // exile instruction recorded each card's exiler.
            let player_id = if self.beneficiary_is_each_exiler {
                match game.source_exiler(object_id) {
                    Some(exiler) => exiler,
                    None => continue,
                }
            } else {
                fixed_player_id.unwrap_or(object_owner)
            };
            let duration_player = self.duration_player(ctx.controller, player_id);
            let expires_end_of_turn = self.expires_end_of_turn(game, duration_player);

            if !permission_bound_mana && !self.mana_spend_mode.is_normal() && (!object_is_land || face_down_land_cast) {
                mana_permission_stable_ids
                    .entry(player_id)
                    .or_default()
                    .push(object_stable_id);
            }

            if let Some(filter) = &self.control_duration {
                let filter_ctx = crate::filter::FilterContext::new(player_id).with_source(ctx.source);
                if !game.battlefield.iter().any(|id| game.object(*id).is_some_and(|object|
                    game.controller_of(object) == player_id && !game.is_phased_out(*id) && filter.matches(object, &filter_ctx, game))) {
                    continue;
                }
            }
            let source = if let Some(counter_type) = self.during_turns_counter_put_on_source {
                GrantSource::EffectDuringTurnsCounterPutOnSource {
                    source_id: ctx.source,
                    counter_type,
                }
            } else if let Some(condition) = &self.during_turns_attacked_with {
                // "During any turn you attacked with ...": the exact source and
                // player are fixed now; the attack history is read each turn.
                GrantSource::EffectDuringTurnsAttackedWith {
                    source_id: ctx.source,
                    player: player_id,
                    filter: condition.filter.clone(),
                    minimum: condition.minimum,
                }
            } else if self.during_turns_cast_another_spell {
                // "As long as you've cast another spell this turn": the
                // player is fixed now; the cast history is read each turn.
                GrantSource::EffectDuringTurnsCastAnotherSpell {
                    source_id: ctx.source,
                    player: player_id,
                }
            } else if let Some(filter) = self.control_duration.as_ref().or(self.while_player_controls.as_ref())
                && self.duration == GrantPlayTaggedDuration::ForAsLongAsExiled
            {
                // "... if you control a Wizard": the player is fixed now;
                // what they control is read whenever the permission is used.
                GrantSource::EffectWhilePlayerControls {
                    expires_when_false: self.control_duration.is_some(),
                    source_id: ctx.source,
                    player: player_id,
                    filter: filter.clone(),
                }
            } else if self.while_on_top_of_library {
                GrantSource::EffectWhileStableCardOnTopOfLibrary {
                    source_id: ctx.source,
                    expires_end_of_turn,
                    stable_id: object_stable_id,
                    player: object_owner,
                    library_top_revision: game.library_top_revision(object_owner),
                }
            } else if self.duration == GrantPlayTaggedDuration::ForAsLongAsSourceOnBattlefield {
                GrantSource::EffectWhileSourceOnBattlefield { source_id: ctx.source }
            } else if self.duration == GrantPlayTaggedDuration::ForAsLongAsYouControlSource {
                GrantSource::EffectWhileControlled {
                    source_id: ctx.source,
                    controller: ctx.controller,
                }
            } else if self.duration == GrantPlayTaggedDuration::UntilSourceExilesAnother {
                GrantSource::until_source_exiles_another(
                    ctx.source,
                    game.exiled_with_source_revision(ctx.source),
                )
            } else if matches!(self.duration, GrantPlayTaggedDuration::UntilYourNextTurnStart | GrantPlayTaggedDuration::UntilPlayerNextTurnStart) {
                GrantSource::until_player_next_turn_start(
                    ctx.source,
                    duration_player,
                    game.turn.turn_number,
                )
            } else if matches!(
                self.duration,
                GrantPlayTaggedDuration::UntilYourNextTurnEnd
                    | GrantPlayTaggedDuration::UntilPlayerNextTurnEnd
            ) {
                GrantSource::until_player_next_turn_end(ctx.source, duration_player, expires_end_of_turn)
            } else if matches!(self.duration, GrantPlayTaggedDuration::DuringYourNextTurn | GrantPlayTaggedDuration::DuringPlayerNextTurn) {
                GrantSource::during_player_next_turn(ctx.source, duration_player, expires_end_of_turn)
            } else if matches!(self.duration, GrantPlayTaggedDuration::UntilEndOfCombatOnYourNextTurn | GrantPlayTaggedDuration::UntilEndOfCombatOnPlayerNextTurn) {
                GrantSource::until_end_of_combat_on_player_next_turn(
                    ctx.source,
                    duration_player,
                    expires_end_of_turn,
                )
            } else if matches!(
                self.duration,
                GrantPlayTaggedDuration::UntilYourNextEndStep
                    | GrantPlayTaggedDuration::UntilPlayerNextEndStep
            ) {
                GrantSource::until_player_next_end_step(ctx.source, duration_player, game)
            } else {
                GrantSource::Effect {
                    source_id: ctx.source,
                    expires_end_of_turn,
                }
            };
            let constraints = PlayFromConstraints {
                spell_cost_increase: self.spell_cost_increase.clone(),
                spell_cost_increase_unless_targets: self.spell_cost_increase_unless_targets.clone(),
                spell_cost_reduction: self.spell_cost_reduction.clone(),
                spell_cost_reduction_per_opponent: self.spell_cost_reduction_per_opponent,
                lands_enter_tapped: self.lands_enter_tapped,
                top_card_only: false, instant_timing: false, may_look_at_top: false,
                requires_cast_receipt: false,
                requires_tagged_price: false,
                cast_mana_spend_mode: if permission_bound_mana { self.mana_spend_mode } else { ironsmith_core::value_model::ManaSpendMode::Normal },
                max_total_mana_spent: None,
            };
            let shared_usage_id = self.max_plays.map(|max_plays| {
                *shared_usage_by_player.entry(player_id).or_insert_with(|| {
                    game.effect_store
                        .grant_registry
                        .create_shared_usage_budget(max_plays)
                })
            });
            if let Some(cost) = &self.alternative_cost {
                // One permission family owns both faces and its one-play
                // budget. Only the land face receives an ordinary PlayFrom;
                // every spell face must pay this exact replacement price.
                let mut spell_filter = self.spell_filter.clone().unwrap_or_default();
                spell_filter.zone = None;
                if !spell_filter.excluded_card_types.contains(&crate::types::CardType::Land) {
                    spell_filter.excluded_card_types.push(crate::types::CardType::Land);
                }
                let mut mana = cost.costs().iter().filter_map(|cost| cost.mana_cost_ref())
                    .fold(crate::mana::ManaCost::new(), |sum, part| crate::decision::add_mana_cost(&sum, part));
                if self.alternative_cost_x_is_mana_value {
                    // "{X} rather than paying its mana cost, where X is its
                    // mana value": X is fixed by this card, not announced.
                    let x_pips = mana.pips().iter()
                        .filter(|pip| pip.as_slice() == [crate::mana::ManaSymbol::X]).count() as u32;
                    let waterbend = mana.has_waterbend_obligation();
                    let other_pips = mana.pips().iter()
                        .filter(|pip| pip.as_slice() != [crate::mana::ManaSymbol::X]).cloned().collect::<Vec<_>>();
                    let mut bound = crate::mana::ManaCost::from_pips(other_pips);
                    let generic = x_pips.saturating_mul(snapshot.mana_value());
                    if generic > 0 {
                        bound = bound.add_generic(generic);
                    }
                    if waterbend && !bound.is_empty() {
                        bound = bound.with_waterbend();
                    }
                    mana = bound;
                }
                let mut components = cost.costs().iter().filter(|cost| cost.mana_cost_ref().is_none()).cloned().collect::<Vec<_>>();
                if !mana.is_empty() { components.insert(0, crate::costs::Cost::mana(mana)); }
                let price = crate::cost::TotalCost::from_costs(components);
                // Older programs emit "play ... without paying" as a play
                // permission followed by a free price on the same tag. Keep
                // the ordinary route only for land plays. An earlier separate
                // permission (even from this source) retains its own price.
                if same_play_tag && price.costs().is_empty() && shared_usage_id.is_none() {
                    for prior in &mut game.effect_store.grant_registry.grants {
                        if prior.target_id == Some(object_id) && prior.player == player_id
                            && prior.source == source && prior.zone == object_zone
                            && matches!(prior.grantable, Grantable::PlayFrom)
                            && prior.shared_usage_id.is_none()
                            && prior.permission_identity.as_ref().is_some_and(|id| previous_permissions.contains(id))
                        {
                            prior.play_from_constraints.requires_tagged_price = true;
                        }
                    }
                }
                game.effect_store.grant_registry.grant_to_card(object_id, object_zone, player_id,
                    Grantable::AlternativeCast(crate::alternative_cast::AlternativeCastingMethod::cast_from_zone_with_total_cost(
                        if price.costs().is_empty() { "Without paying its mana cost" } else { "Effect casting price" }, object_zone, price, None, false)), source.clone());
                // A price added to an existing play permission shares its use budget.
                let bound_permission = if shared_usage_id.is_none() {
                    game.effect_store.grant_registry.grants.iter().rev().find(|grant| {
                        grant.target_id == Some(object_id) && grant.player == player_id
                            && matches!(grant.grantable, Grantable::PlayFrom)
                            && grant.source.source_id() == ctx.source && grant.shared_usage_id.is_some()
                    }).map(|grant| (grant.shared_usage_id, grant.filter.clone()))
                } else {
                    None
                };
                let shared_usage_id = shared_usage_id.or_else(|| bound_permission.as_ref().and_then(|(id, _)| *id));
                // The price is usable only where the permission it spends is
                // ("for each nonland card type, you may cast a card of that
                // type ... without paying its mana cost", Aminatou's Augury):
                // an unfiltered price inherits that permission's card filter.
                if self.spell_filter.is_none()
                    && let Some((_, Some(permission_filter))) = bound_permission
                {
                    let mut inherited = permission_filter;
                    inherited.zone = None;
                    if !inherited.excluded_card_types.contains(&crate::types::CardType::Land) {
                        inherited.excluded_card_types.push(crate::types::CardType::Land);
                    }
                    spell_filter = inherited;
                }
                let grant = game.effect_store.grant_registry.grants.last_mut().expect("inserted priced grant");
                grant.filter = Some(spell_filter);
                grant.play_from_constraints = constraints.clone();
                grant.shared_usage_id = shared_usage_id;
                if self.allow_land {
                    game.effect_store.grant_registry.grant_play_from_to_card(object_id, object_zone, player_id, constraints, source);
                    let grant = game.effect_store.grant_registry.grants.last_mut().expect("inserted land grant");
                    let mut land_filter = ObjectFilter::land(); land_filter.zone = None;
                    grant.filter = Some(land_filter);
                    grant.shared_usage_id = shared_usage_id;
                }
                granted += 1;
                continue;
            }
            if let Some(shared_usage_id) = shared_usage_id {
                let target_stable_id = ((constraints != PlayFromConstraints::default()
                    && !permission_bound_mana
                    && !matches!(self.duration, GrantPlayTaggedDuration::ForAsLongAsExiled | GrantPlayTaggedDuration::AfterCurrentTurnForAsLongAsExiled | GrantPlayTaggedDuration::ForAsLongAsSourceOnBattlefield))
                    || self.during_turns_counter_put_on_source.is_some()
                    || self.during_turns_attacked_with.is_some()
                    || self.during_turns_cast_another_spell)
                .then_some(object_stable_id);
                game.effect_store
                    .grant_registry
                    .grant_play_from_to_card_in_shared_budget(
                        object_id,
                        target_stable_id,
                        object_zone,
                        player_id,
                        constraints,
                        source,
                        shared_usage_id,
                    );
            } else if constraints != PlayFromConstraints::default() {
                if permission_bound_mana || matches!(self.duration, GrantPlayTaggedDuration::ForAsLongAsExiled | GrantPlayTaggedDuration::AfterCurrentTurnForAsLongAsExiled | GrantPlayTaggedDuration::ForAsLongAsSourceOnBattlefield) {
                    game.effect_store.grant_registry.grant_play_from_to_card(
                        object_id,
                        object_zone,
                        player_id,
                        constraints,
                        source,
                    );
                } else {
                    game.effect_store
                        .grant_registry
                        .grant_play_from_to_stable_card(
                            object_id,
                            object_stable_id,
                            object_zone,
                            player_id,
                            constraints,
                            source,
                        );
                }
            } else if matches!(self.duration, GrantPlayTaggedDuration::ForAsLongAsExiled | GrantPlayTaggedDuration::AfterCurrentTurnForAsLongAsExiled | GrantPlayTaggedDuration::ForAsLongAsSourceOnBattlefield) {
                game.effect_store.grant_registry.grant_to_card(
                    object_id,
                    object_zone,
                    player_id,
                    Grantable::PlayFrom,
                    source,
                );
            } else if self.during_turns_counter_put_on_source.is_some() {
                game.effect_store.grant_registry.grant_to_stable_card(
                    object_id,
                    object_stable_id,
                    object_zone,
                    player_id,
                    Grantable::PlayFrom,
                    source,
                );
            } else {
                game.effect_store.grant_registry.grant_to_card(
                    object_id,
                    object_zone,
                    player_id,
                    Grantable::PlayFrom,
                    source,
                );
            }
            if let Some(filter) = &self.spell_filter {
                // Every path above creates exactly one permission for this
                // card. Its filter is evaluated against the proposed face.
                game.effect_store
                    .grant_registry
                    .grants
                    .last_mut()
                    .expect("created tagged play grant")
                    .filter = Some(filter.clone());
                if let Some(face) = adventure_face_name {
                    game.effect_store
                        .grant_registry
                        .grants
                        .last_mut()
                        .expect("created tagged play grant")
                        .required_face_name = Some(face);
                }
            } else if face_down_land_cast || land_face_excluded {
                // Only the face-down spell (a nonland 2/2) or the spell face
                // is a proposed face this permission admits; the land face
                // can't be played.
                let mut nonland = ObjectFilter::default();
                nonland.excluded_card_types.push(crate::types::CardType::Land);
                game.effect_store
                    .grant_registry
                    .grants
                    .last_mut()
                    .expect("created tagged play grant")
                    .filter = Some(nonland);
            }
            granted += 1;
        }

        if self.duration == GrantPlayTaggedDuration::AfterCurrentTurnForAsLongAsExiled {
            // Existing registry queries enforce this exact grant's start turn,
            // including ordinary/exact selection and hidden exile admission.
            for grant in &mut game.effect_store.grant_registry.grants[first_grant..] {
                grant.available_starting_turn = Some(game.turn.turn_number.saturating_add(1));
            }
        }
        if self.permanents_enter_tapped {
            // "If you do, it enters tapped": the land played through this
            // permission enters tapped, and so does the permanent a spell
            // cast through it becomes (CR 614.1c).
            for grant in &mut game.effect_store.grant_registry.grants[first_grant..] {
                grant.play_from_constraints.lands_enter_tapped = true;
                grant
                    .cast_this_way_grants
                    .push(crate::static_abilities::StaticAbility::enters_tapped_ability());
            }
        }
        if !self.cast_this_way_statics.is_empty() {
            for grant in &mut game.effect_store.grant_registry.grants[first_grant..] {
                grant
                    .cast_this_way_grants
                    .extend(self.cast_this_way_statics.iter().cloned());
            }
        }
        if self.during_your_turns {
            // "you may cast the exiled card during your turn": every
            // permission this instruction created is usable only while its
            // player is the active player.
            for grant in &mut game.effect_store.grant_registry.grants[first_grant..] {
                grant.usage_limit = Some(crate::grant::GrantUsageLimit::DuringYourTurns);
            }
        }

        for (player_id, mana_permission_stable_ids) in mana_permission_stable_ids {
            let permission = match self.mana_spend_mode {
                ironsmith_core::value_model::ManaSpendMode::Normal => {
                    unreachable!("normal mana spending does not collect permission stable ids")
                }
                ironsmith_core::value_model::ManaSpendMode::AnyColor => {
                    crate::effect::ManaSpendPermission::any_color_for_casting_stable_ids(
                        crate::target::PlayerFilter::You,
                        mana_permission_stable_ids,
                    )
                }
                ironsmith_core::value_model::ManaSpendMode::AnyType => {
                    crate::effect::ManaSpendPermission::any_type_for_casting_stable_ids(
                        crate::target::PlayerFilter::You,
                        mana_permission_stable_ids,
                    )
                }
                // CR 609.4b: only colorless mana converts; other mana is
                // spent normally.
                ironsmith_core::value_model::ManaSpendMode::ColorlessAsAnyColor => {
                    let mut permission =
                        crate::effect::ManaSpendPermission::any_color_for_casting_stable_ids(
                            crate::target::PlayerFilter::You,
                            mana_permission_stable_ids,
                        );
                    permission.mode = ironsmith_core::value_model::ManaSpendMode::Normal;
                    permission.any_color_mana_symbol = Some(crate::mana::ManaSymbol::Colorless);
                    permission
                }
            };
            let play_permission_identities = game.effect_store.grant_registry.grants[first_grant..].iter()
                .filter(|grant| grant.player == player_id).filter_map(|grant| grant.permission_identity.clone()).collect();
            let expires_end_of_turn = self.expires_end_of_turn(
                game, self.duration_player(ctx.controller, player_id),
            );
            game.effect_store.mana_spend_effects.permissions.push(
                crate::game_state::ActiveManaSpendPermission {
                    play_permission_identities: Some(play_permission_identities),
                    permission,
                    controller: player_id,
                    source: crate::game_state::ManaSpendPermissionSource::Effect {
                        source_id: ctx.source,
                        expires_end_of_turn,
                    },
                },
            );
        }

        ctx.last_play_permission_tag = Some(self.tag.clone());
        ctx.last_play_permissions = game.effect_store.grant_registry.grants[first_grant..].iter()
            .filter_map(|grant| grant.permission_identity.clone()).collect();
        Ok(EffectOutcome::count(granted as i32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Zone;
    use crate::card::CardBuilder;
    use crate::decision::SelectFirstDecisionMaker;
    use crate::effects::ExecutionContext;
    use crate::ids::{CardId, ObjectId, PlayerId};
    use crate::snapshot::ObjectSnapshot;


    #[test]
    fn marked_tagged_conversion_is_one_exact_grant_and_has_no_stable_card_mana_side_effect() {
        let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
        let player = PlayerId::from_index(0);
        let card = CardBuilder::new(CardId::from_raw(70), "Marked member").build();
        let source = game.create_object_from_card(&card, player, Zone::Battlefield);
        let member = game.create_object_from_card(&card, player, Zone::Exile);
        let snapshot = ObjectSnapshot::from_object(game.object(member).unwrap(), &game);
        let mut effect = GrantPlayTaggedEffect::new("exact", PlayerFilter::You,
            GrantPlayTaggedDuration::ForAsLongAsExiled, true, ironsmith_core::value_model::ManaSpendMode::AnyColor);
        effect.permission_bound_mana = true;
        let mut dm = SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source, player, &mut dm).with_tagged_objects(
            std::collections::HashMap::from([(TagKey::from("exact"), vec![snapshot.clone()])]));
        effect.execute(&mut game, &mut ctx).unwrap();
        let grant = game.effect_store.grant_registry.grants.last().unwrap();
        assert_eq!(grant.target_id, Some(member)); assert!(grant.target_stable_id.is_none());
        assert_eq!(grant.play_from_constraints.cast_mana_spend_mode, ironsmith_core::value_model::ManaSpendMode::AnyColor);
        assert!(game.effect_store.mana_spend_effects.permissions.is_empty());
        let hand = game.move_object_by_game_rule(member, Zone::Hand).unwrap();
        let returned = game.move_object_by_game_rule(hand, Zone::Exile).unwrap();
        assert!(!game.effect_store.grant_registry.card_can_play_from_zone(&game, returned, Zone::Exile, player));
        let before = game.effect_store.grant_registry.grants.len();
        effect.execute(&mut game, &mut ctx).unwrap();
        assert_eq!(game.effect_store.grant_registry.grants.len(), before, "stale snapshot cannot follow a stable card");
        ctx.tagged_objects.insert(TagKey::from("exact"), vec![]);
        effect.execute(&mut game, &mut ctx).unwrap();
        assert_eq!(game.effect_store.grant_registry.grants.len(), before, "known-empty antecedent creates no authority");
        ctx.tagged_objects.remove(&TagKey::from("exact"));
        assert!(matches!(effect.execute(&mut game, &mut ctx), Err(ExecutionError::IncompleteEvidence(_))));
        assert_eq!(game.effect_store.grant_registry.grants.len(), before);
    }

    #[test]
    fn grant_play_tagged_until_your_next_turn_applies_to_tagged_exile_cards() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);

        let card = CardBuilder::new(CardId::from_raw(1), "Exiled Card").build();
        let exiled_id = game.create_object_from_card(&card, alice, Zone::Exile);
        let snapshot =
            ObjectSnapshot::from_object(game.object(exiled_id).expect("exiled card"), &game);

        let mut tags = std::collections::HashMap::new();
        tags.insert(TagKey::from("it"), vec![snapshot]);

        let mut dm = SelectFirstDecisionMaker;
        let source = ObjectId::from_raw(100);
        let mut ctx = ExecutionContext::new(source, alice, &mut dm).with_tagged_objects(tags);

        let effect = GrantPlayTaggedEffect::until_your_next_turn("it", PlayerFilter::You);
        let outcome = effect
            .execute(&mut game, &mut ctx)
            .expect("effect should resolve");
        assert_eq!(outcome.value, crate::effect::OutcomeValue::Count(1));
        assert!(
            game.effect_store.grant_registry.card_can_play_from_zone(
                &game,
                exiled_id,
                Zone::Exile,
                alice
            ),
            "tagged card should be playable from exile"
        );

        let grant = game
            .effect_store
            .grant_registry
            .grants
            .first()
            .expect("grant should exist");
        match grant.source {
            GrantSource::EffectUntilPlayerNextTurnEnd {
                expires_end_of_turn,
                duration_player,
                ..
            } => {
                assert_eq!(duration_player, alice);
                assert_eq!(
                    expires_end_of_turn,
                    game.turn.turn_number + 2,
                    "when cast on your own turn, permission should last through your next turn"
                );
            }
            _ => panic!("expected effect grant source"),
        }
    }

    #[test]
    fn source_exile_permission_reads_links_from_prior_abilities() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let source = ObjectId::from_raw(101);
        let other_source = ObjectId::from_raw(102);
        let card = CardBuilder::new(CardId::from_raw(11), "Exiled Probe").build();
        let linked = game.create_object_from_card(&card, alice, Zone::Exile);
        let unrelated = game.create_object_from_card(&card, alice, Zone::Exile);
        game.add_exiled_with_source_link(source, linked);
        game.add_exiled_with_source_link(other_source, unrelated);
        let mut dm = SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source, alice, &mut dm);
        GrantPlayTaggedEffect::new(
            crate::tag::SOURCE_EXILED_TAG,
            PlayerFilter::You,
            GrantPlayTaggedDuration::UntilEndOfTurn,
            true,
            false,
        )
        .execute(&mut game, &mut ctx)
        .unwrap();
        assert!(game.effect_store.grant_registry.card_can_play_from_zone(
            &game,
            linked,
            Zone::Exile,
            alice
        ));
        assert!(!game.effect_store.grant_registry.card_can_play_from_zone(
            &game,
            unrelated,
            Zone::Exile,
            alice
        ));
    }

    #[test]
    fn shared_tagged_play_budget_is_consumed_by_first_cast() {
        use crate::alternative_cast::CastingMethod;

        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let first = CardBuilder::new(CardId::from_raw(11), "First Exiled Card").build();
        let second = CardBuilder::new(CardId::from_raw(12), "Second Exiled Card").build();
        let first_id = game.create_object_from_card(&first, alice, Zone::Exile);
        let second_id = game.create_object_from_card(&second, alice, Zone::Exile);
        let snapshots = [first_id, second_id]
            .into_iter()
            .map(|id| ObjectSnapshot::from_object(game.object(id).unwrap(), &game))
            .collect();
        let mut tags = std::collections::HashMap::new();
        tags.insert(TagKey::from("witness_cards"), snapshots);

        let source = ObjectId::from_raw(101);
        let mut dm = SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source, alice, &mut dm).with_tagged_objects(tags);
        GrantPlayTaggedEffect::until_your_next_turn("witness_cards", PlayerFilter::You)
            .with_max_plays(Some(1))
            .execute(&mut game, &mut ctx)
            .expect("shared tagged permission should resolve");

        assert!(game.effect_store.grant_registry.card_can_play_from_zone(
            &game,
            first_id,
            Zone::Exile,
            alice,
        ));
        assert!(game.effect_store.grant_registry.card_can_play_from_zone(
            &game,
            second_id,
            Zone::Exile,
            alice,
        ));

        crate::game_loop::propose_spell_cast(
            &mut game,
            first_id,
            Zone::Exile,
            alice,
            &CastingMethod::PlayFrom {
                source,
                zone: Zone::Exile,
                use_alternative: None,
            },
        )
        .expect("first card should use the shared permission");

        assert!(
            !game.effect_store.grant_registry.card_can_play_from_zone(
                &game,
                second_id,
                Zone::Exile,
                alice,
            ),
            "playing either card must exhaust the collection's shared budget"
        );
    }

    #[test]
    fn grant_play_tagged_until_your_next_turn_uses_multiplayer_turn_order() {
        let mut game = GameState::new(
            vec!["Alice".to_string(), "Bob".to_string(), "Cara".to_string()],
            20,
        );
        let alice = PlayerId::from_index(0);

        // Alice is active now. In a 3-player game, Alice's next turn ends at +3.
        game.turn.active_player = alice;
        game.turn.turn_number = 10;

        let expires = GrantPlayTaggedEffect::until_your_next_turn("it", PlayerFilter::You)
            .expires_end_of_turn(&game, alice);
        assert_eq!(
            expires, 13,
            "duration should last through Alice's next turn in multiplayer"
        );
    }

    #[test]
    fn grant_play_tagged_until_your_next_turn_respects_extra_and_skipped_turns() {
        let mut game = GameState::new(
            vec!["Alice".to_string(), "Bob".to_string(), "Cara".to_string()],
            20,
        );
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        // Grant on Bob's turn with queued extra turn for Alice.
        game.turn.active_player = bob;
        game.turn.turn_number = 20;
        game.turn_store.extra_turns = vec![alice];
        let expires_with_extra =
            GrantPlayTaggedEffect::until_your_next_turn("it", PlayerFilter::You)
                .expires_end_of_turn(&game, alice);
        assert_eq!(
            expires_with_extra, 21,
            "queued extra turn for Alice should make her next turn immediate"
        );

        // If Alice's next turn is skipped, duration should extend to the following turn she takes.
        game.turn_store.extra_turns.clear();
        game.turn.active_player = bob;
        game.turn.turn_number = 30;
        game.turn_store.skip_next_turn = [alice].into_iter().collect();
        let expires_with_skip =
            GrantPlayTaggedEffect::until_your_next_turn("it", PlayerFilter::You)
                .expires_end_of_turn(&game, alice);
        assert_eq!(
            expires_with_skip, 34,
            "skipped next turn should defer expiration to Alice's subsequent turn"
        );
    }

    #[test]
    fn grant_play_tagged_any_color_permission_survives_refresh_until_turn_ends() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);

        let card = CardBuilder::new(CardId::from_raw(2), "Exiled Spell")
            .card_types(vec![crate::types::CardType::Instant])
            .build();
        let exiled_id = game.create_object_from_card(&card, alice, Zone::Exile);
        let snapshot =
            ObjectSnapshot::from_object(game.object(exiled_id).expect("exiled spell"), &game);

        let mut tags = std::collections::HashMap::new();
        tags.insert(TagKey::from("it"), vec![snapshot]);

        let mut dm = SelectFirstDecisionMaker;
        let source = ObjectId::from_raw(101);
        let mut ctx = ExecutionContext::new(source, alice, &mut dm).with_tagged_objects(tags);

        let effect = GrantPlayTaggedEffect::new(
            "it",
            PlayerFilter::You,
            GrantPlayTaggedDuration::UntilEndOfTurn,
            false,
            true,
        );
        effect
            .execute(&mut game, &mut ctx)
            .expect("effect should resolve");

        assert!(game.can_spend_mana_as_any_color(alice, Some(exiled_id)));

        game.update_cant_effects();
        assert!(
            game.can_spend_mana_as_any_color(alice, Some(exiled_id)),
            "temporary effect-sourced mana permission should survive tracker refreshes"
        );
    }

    #[test]
    fn grant_play_tagged_colorless_as_any_color_converts_only_colorless_mana() {
        // CR 609.4b (Abstruse Appropriation): only colorless mana may be
        // spent as though it were mana of any color to cast the exiled card.
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let card = CardBuilder::new(CardId::from_raw(3), "Exiled Permanent")
            .card_types(vec![crate::types::CardType::Creature])
            .build();
        let exiled_id = game.create_object_from_card(&card, alice, Zone::Exile);
        let snapshot =
            ObjectSnapshot::from_object(game.object(exiled_id).expect("exiled card"), &game);
        let mut tags = std::collections::HashMap::new();
        tags.insert(TagKey::from("it"), vec![snapshot]);
        let mut dm = SelectFirstDecisionMaker;
        let source = ObjectId::from_raw(102);
        let mut ctx = ExecutionContext::new(source, alice, &mut dm).with_tagged_objects(tags);
        let effect = GrantPlayTaggedEffect::new(
            "it",
            PlayerFilter::You,
            GrantPlayTaggedDuration::ForAsLongAsExiled,
            false,
            ironsmith_core::value_model::ManaSpendMode::ColorlessAsAnyColor,
        );
        assert!(!effect.allow_any_color_for_cast);
        effect.execute(&mut game, &mut ctx).expect("effect should resolve");

        assert!(
            !game.can_spend_mana_as_any_color(alice, Some(exiled_id)),
            "colored mana is not converted"
        );
        let policy = game.mana_spend_policy(alice, Some(exiled_id));
        assert_eq!(policy.mode, ironsmith_core::value_model::ManaSpendMode::Normal);
        assert_eq!(policy.any_color_mana_symbols, vec![crate::mana::ManaSymbol::Colorless]);
        assert!(!policy.other_mana_only_as_colorless);
    }

    #[test]
    fn grant_play_tagged_for_as_long_as_exiled_uses_open_ended_exile_permission() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);

        let card = CardBuilder::new(CardId::from_raw(3), "Exiled Spell")
            .card_types(vec![crate::types::CardType::Instant])
            .build();
        let exiled_id = game.create_object_from_card(&card, alice, Zone::Exile);
        let snapshot =
            ObjectSnapshot::from_object(game.object(exiled_id).expect("exiled spell"), &game);

        let mut tags = std::collections::HashMap::new();
        tags.insert(TagKey::from("it"), vec![snapshot]);

        let mut dm = SelectFirstDecisionMaker;
        let source = ObjectId::from_raw(102);
        let mut ctx = ExecutionContext::new(source, alice, &mut dm).with_tagged_objects(tags);

        let effect = GrantPlayTaggedEffect::new(
            "it",
            PlayerFilter::You,
            GrantPlayTaggedDuration::ForAsLongAsExiled,
            true,
            true,
        );
        effect
            .execute(&mut game, &mut ctx)
            .expect("effect should resolve");

        assert!(
            game.effect_store.grant_registry.card_can_play_from_zone(
                &game,
                exiled_id,
                Zone::Exile,
                alice
            ),
            "tagged card should be playable from exile"
        );
        assert!(game.can_spend_mana_as_any_color(alice, Some(exiled_id)));

        game.turn.turn_number = game.turn.turn_number.saturating_add(20);
        assert!(
            game.effect_store.grant_registry.card_can_play_from_zone(
                &game,
                exiled_id,
                Zone::Exile,
                alice
            ),
            "while-exiled grant should not expire at end of turn"
        );
        assert!(
            !game.effect_store.grant_registry.card_can_play_from_zone(
                &game,
                exiled_id,
                Zone::Graveyard,
                alice
            ),
            "grant remains tied to the exile zone"
        );

        let graveyard_id = game
            .move_object(
                exiled_id,
                Zone::Graveyard,
                crate::events::cause::EventCause::effect(),
            )
            .expect("test card should move to graveyard");
        assert!(
            !game.can_spend_mana_as_any_color(alice, Some(graveyard_id)),
            "any-mana permission for spells cast this way should not apply after the card leaves exile"
        );
        let reexiled_id = game
            .move_object(
                graveyard_id,
                Zone::Exile,
                crate::events::cause::EventCause::effect(),
            )
            .expect("test card should return to exile as a new object");
        assert!(
            !game.effect_store.grant_registry.card_can_play_from_zone(
                &game,
                reexiled_id,
                Zone::Exile,
                alice,
            ),
            "a later exile must not reactivate an old for-as-long-as-exiled permission"
        );
    }

    #[test]
    fn tagged_owner_permission_is_correlated_per_card_and_keeps_linked_constraints() {
        let mut game = GameState::new(
            vec!["Alice".to_string(), "Bob".to_string(), "Cara".to_string()],
            20,
        );
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let cara = PlayerId::from_index(2);

        let bob_card = CardBuilder::new(CardId::from_raw(30), "Bob's Exiled Spell")
            .card_types(vec![crate::types::CardType::Instant])
            .build();
        let cara_card = CardBuilder::new(CardId::from_raw(31), "Cara's Exiled Spell")
            .card_types(vec![crate::types::CardType::Instant])
            .build();
        let bob_exiled = game.create_object_from_card(&bob_card, bob, Zone::Exile);
        let cara_exiled = game.create_object_from_card(&cara_card, cara, Zone::Exile);
        let snapshots = vec![
            ObjectSnapshot::from_object(game.object(bob_exiled).expect("Bob's exiled card"), &game),
            ObjectSnapshot::from_object(
                game.object(cara_exiled).expect("Cara's exiled card"),
                &game,
            ),
        ];

        let tag = TagKey::from("each_player_exiled");
        let mut tags = std::collections::HashMap::new();
        tags.insert(tag.clone(), snapshots);
        let source = ObjectId::from_raw(103);
        let mut dm = SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source, alice, &mut dm).with_tagged_objects(tags);
        let tax = crate::mana::ManaCost::from_symbols(vec![crate::mana::ManaSymbol::Generic(1)]);
        GrantPlayTaggedEffect::new(
            tag.clone(),
            PlayerFilter::OwnerOf(crate::target::ObjectRef::Tagged(tag)),
            GrantPlayTaggedDuration::ForAsLongAsExiled,
            true,
            false,
        )
        .with_spell_cost_increase(tax.clone())
        .with_lands_enter_tapped(true)
        .execute(&mut game, &mut ctx)
        .expect("correlated play permissions should resolve");

        let can_play = |card, player| {
            game.effect_store.grant_registry.card_can_play_from_zone(
                &game,
                card,
                Zone::Exile,
                player,
            )
        };
        assert!(can_play(bob_exiled, bob));
        assert!(can_play(cara_exiled, cara));
        assert!(!can_play(bob_exiled, cara));
        assert!(!can_play(cara_exiled, bob));

        for (card, owner) in [(bob_exiled, bob), (cara_exiled, cara)] {
            let constraints = game
                .effect_store
                .grant_registry
                .play_from_constraints_for_card(&game, card, Zone::Exile, owner, source);
            assert_eq!(constraints.spell_cost_increase, Some(tax.clone()));
            assert!(constraints.lands_enter_tapped);
            assert!(
                game.effect_store
                    .grant_registry
                    .land_play_from_permissions_enters_tapped(&game, card, Zone::Exile, owner,)
            );
        }
    }

    #[test]
    fn grant_play_tagged_expires_on_sources_next_exile_event() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);

        let source_card = CardBuilder::new(CardId::from_raw(20), "Permission Source").build();
        let source_id = game.create_object_from_card(&source_card, alice, Zone::Battlefield);
        let other_source_card = CardBuilder::new(CardId::from_raw(21), "Other Source").build();
        let other_source_id =
            game.create_object_from_card(&other_source_card, alice, Zone::Battlefield);

        let card = CardBuilder::new(CardId::from_raw(22), "Initially Exiled Card").build();
        let exiled_id = game.create_object_from_card(&card, alice, Zone::Exile);
        game.add_exiled_with_source_link(source_id, exiled_id);
        let snapshot =
            ObjectSnapshot::from_object(game.object(exiled_id).expect("exiled card"), &game);

        let mut tags = std::collections::HashMap::new();
        tags.insert(TagKey::from("it"), vec![snapshot]);
        let mut dm = SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source_id, alice, &mut dm).with_tagged_objects(tags);
        GrantPlayTaggedEffect::new(
            "it",
            PlayerFilter::You,
            GrantPlayTaggedDuration::UntilSourceExilesAnother,
            true,
            false,
        )
        .execute(&mut game, &mut ctx)
        .expect("grant should resolve");

        let can_play = |game: &GameState| {
            game.effect_store.grant_registry.card_can_play_from_zone(
                game,
                exiled_id,
                Zone::Exile,
                alice,
            )
        };
        assert!(can_play(&game));

        // Re-recording the same link is not a new exile event.
        game.add_exiled_with_source_link(source_id, exiled_id);
        assert!(can_play(&game));

        let unrelated = CardBuilder::new(CardId::from_raw(23), "Unrelated Exiled Card").build();
        let unrelated_id = game.create_object_from_card(&unrelated, alice, Zone::Exile);
        game.add_exiled_with_source_link(other_source_id, unrelated_id);
        assert!(
            can_play(&game),
            "another source must not end the permission"
        );

        let next = CardBuilder::new(CardId::from_raw(24), "Next Exiled Card").build();
        let next_id = game.create_object_from_card(&next, alice, Zone::Exile);
        game.add_exiled_with_source_link(source_id, next_id);
        assert!(
            !can_play(&game),
            "the same source's next successful exile must end the permission"
        );
    }

    #[test]
    fn gwen_stacy_grant_play_permission_ends_when_you_lose_control_of_source() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let source_card = CardBuilder::new(CardId::from_raw(10), "Gwen Stacy source").build();
        let source_id = game.create_object_from_card(&source_card, alice, Zone::Battlefield);

        let card = CardBuilder::new(CardId::from_raw(11), "Exiled Card").build();
        let exiled_id = game.create_object_from_card(&card, alice, Zone::Exile);
        let snapshot =
            ObjectSnapshot::from_object(game.object(exiled_id).expect("exiled card"), &game);

        let mut tags = std::collections::HashMap::new();
        tags.insert(TagKey::from("it"), vec![snapshot]);

        let mut dm = SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source_id, alice, &mut dm).with_tagged_objects(tags);

        let effect = GrantPlayTaggedEffect::new(
            "it",
            PlayerFilter::You,
            GrantPlayTaggedDuration::ForAsLongAsYouControlSource,
            true,
            false,
        );
        effect
            .execute(&mut game, &mut ctx)
            .expect("effect should resolve");

        assert!(
            game.effect_store.grant_registry.card_can_play_from_zone(
                &game,
                exiled_id,
                Zone::Exile,
                alice
            ),
            "Gwen Stacy permission should apply while you control the source"
        );

        game.set_current_controller(source_id, bob).expect("finite controller fixture must refresh successfully");
        assert!(
            !game.effect_store.grant_registry.card_can_play_from_zone(
                &game,
                exiled_id,
                Zone::Exile,
                alice
            ),
            "Gwen Stacy permission should end once you lose control of the source"
        );
    }

    #[test]
    fn gwen_stacy_grant_play_permission_survives_turn_changes_while_controlled() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);

        let source_card = CardBuilder::new(CardId::from_raw(12), "Gwen Stacy source").build();
        let source_id = game.create_object_from_card(&source_card, alice, Zone::Battlefield);

        let card = CardBuilder::new(CardId::from_raw(13), "Exiled Card").build();
        let exiled_id = game.create_object_from_card(&card, alice, Zone::Exile);
        let snapshot =
            ObjectSnapshot::from_object(game.object(exiled_id).expect("exiled card"), &game);

        let mut tags = std::collections::HashMap::new();
        tags.insert(TagKey::from("it"), vec![snapshot]);

        let mut dm = SelectFirstDecisionMaker;
        let mut ctx = ExecutionContext::new(source_id, alice, &mut dm).with_tagged_objects(tags);

        let effect = GrantPlayTaggedEffect::new(
            "it",
            PlayerFilter::You,
            GrantPlayTaggedDuration::ForAsLongAsYouControlSource,
            true,
            false,
        );
        effect
            .execute(&mut game, &mut ctx)
            .expect("effect should resolve");

        game.turn.turn_number = game.turn.turn_number.saturating_add(5);
        assert!(
            game.effect_store.grant_registry.card_can_play_from_zone(
                &game,
                exiled_id,
                Zone::Exile,
                alice
            ),
            "Gwen Stacy permission should not expire by turn count while source stays controlled"
        );
    }
}
