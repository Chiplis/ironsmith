//! Game rule restriction abilities.
//!
//! These abilities modify game rules like preventing life gain,
//! preventing searching, etc.

use super::{StaticAbility, StaticAbilityId, StaticAbilityKind};
use crate::effect::Restriction;
use crate::effect::RestrictionExt as _;
use crate::filter::ObjectFilterExt as _;
use crate::game_state::{CantEffectTracker, GameState};
use crate::ids::{ObjectId, PlayerId};
use crate::object::CounterType;
use crate::target::{ObjectFilter, PlayerFilter};

#[derive(Debug, Clone, PartialEq)]
pub struct BlockingAsThoughNoLandwalk {
    pub spec: ironsmith_core::static_ability_model::BlockingAsThoughNoLandwalkSpec,
}

impl StaticAbilityKind for BlockingAsThoughNoLandwalk {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::BlockingAsThoughNoLandwalk
    }

    fn display(&self) -> String {
        self.spec.display.clone()
    }

    fn activity_is_constant(&self) -> bool {

        false

    }


    fn is_active(&self, game: &GameState, source: ObjectId) -> bool {
        !game.is_phased_out(source)
    }

    fn apply_restrictions(&self, game: &mut GameState, source: ObjectId, controller: PlayerId) {
        game.effect_store
            .cant_effects
            .blocking_as_though_landwalk_overrides
            .push(crate::game_state::BlockingAsThoughLandwalkOverride {
                spec: self.spec.clone(),
                source,
                controller,
            });
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TargetingAsThoughNoAbility {
    pub spec: ironsmith_core::static_ability_model::TargetingAsThoughNoAbilitySpec,
}

impl StaticAbilityKind for TargetingAsThoughNoAbility {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::TargetingAsThoughNoAbility
    }

    fn display(&self) -> String {
        // An audit reads the typed spec, never its authored sentence.
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            return ironsmith_core::semantic_audit::audited_value(
                "TargetingAsThoughNoAbility",
                &self.spec,
                &self.spec,
            );
        }
        self.spec.display.clone()
    }

    fn apply_restrictions(&self, game: &mut GameState, source: ObjectId, controller: PlayerId) {
        let allowed_source_controller = match self.spec.sources_controlled_by {
            PlayerFilter::Any => None,
            PlayerFilter::You | PlayerFilter::EffectController => Some(controller),
            PlayerFilter::Specific(player) => Some(player),
            _ => return,
        };
        game.effect_store
            .cant_effects
            .targeting_as_though_overrides
            .push(crate::game_state::TargetingAsThoughOverride {
                objects: self.spec.objects.clone(),
                players: self.spec.players.clone(),
                allowed_source_controller,
                ignored_ability: self.spec.ignored_ability,
                controller,
                source,
            });
    }

    fn materialize_resolution_values(
        &self,
        game: &GameState,
        ctx: &mut crate::effects::ExecutionContext<'_>,
    ) -> Result<Option<StaticAbility>, crate::effects::ExecutionError> {
        if !matches!(
            self.spec.sources_controlled_by,
            PlayerFilter::Target(_) | PlayerFilter::AliasedTarget(_)
        ) {
            return Ok(None);
        }
        let player = crate::effects::helpers::resolve_player_filter(
            game,
            &self.spec.sources_controlled_by,
            ctx,
        )?;
        let mut spec = self.spec.clone();
        spec.sources_controlled_by = PlayerFilter::Specific(player);
        Ok(Some(StaticAbility::targeting_as_though_no_ability(spec)))
    }
}

/// "Players can't gain life"
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlayersCantGainLife;

impl StaticAbilityKind for PlayersCantGainLife {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PlayersCantGainLife
    }

    fn display(&self) -> String {
        "Players can't gain life".to_string()
    }

    fn apply_restrictions(&self, game: &mut GameState, _source: ObjectId, _controller: PlayerId) {
        let mut tracker = CantEffectTracker::default();
        Restriction::gain_life(PlayerFilter::Any).apply(
            game,
            &mut tracker,
            _controller,
            None,
            None,
        );
        game.effect_store.cant_effects.merge(tracker);
    }
}

/// "Players can't search libraries"
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlayersCantSearch;

impl StaticAbilityKind for PlayersCantSearch {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PlayersCantSearch
    }

    fn display(&self) -> String {
        "Players can't search libraries".to_string()
    }

    fn apply_restrictions(&self, game: &mut GameState, source: ObjectId, controller: PlayerId) {
        let mut tracker = CantEffectTracker::default();
        for player in game.players.iter().filter(|player| player.is_in_game()) {
            if game.player_is_within_source_range(controller, player.id, Some(source))
                && !game.player_ignores_source_static_effect_this_turn(source, player.id) {
                tracker.cant_search.insert(player.id);
            }
        }
        game.effect_store.cant_effects.merge(tracker);
    }
}

/// "Damage can't be prevented"
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DamageCantBePrevented;

impl StaticAbilityKind for DamageCantBePrevented {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::DamageCantBePrevented
    }

    fn display(&self) -> String {
        "Damage can't be prevented".to_string()
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        StaticAbility::restriction(Restriction::prevent_damage(), self.display())
            .with_condition(condition)
    }

    fn apply_restrictions(&self, game: &mut GameState, _source: ObjectId, _controller: PlayerId) {
        let mut tracker = CantEffectTracker::default();
        Restriction::prevent_damage().apply(game, &mut tracker, _controller, None, None);
        game.effect_store.cant_effects.merge(tracker);
    }
}

/// "You can't lose the game" (Platinum Angel)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct YouCantLoseGame;

impl StaticAbilityKind for YouCantLoseGame {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::YouCantLoseGame
    }

    fn display(&self) -> String {
        "You can't lose the game".to_string()
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        // A command-zone emblem changes game rules directly. A conditional
        // self-granted ability would be confined to battlefield layer six.
        StaticAbility::restriction(Restriction::lose_game(PlayerFilter::You), self.display())
            .with_condition(condition)
    }

    fn apply_restrictions(&self, game: &mut GameState, _source: ObjectId, controller: PlayerId) {
        let mut tracker = CantEffectTracker::default();
        Restriction::lose_game(PlayerFilter::You).apply(game, &mut tracker, controller, None, None);
        game.effect_store.cant_effects.merge(tracker);
    }
}

/// "Your opponents can't win the game" (Platinum Angel)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OpponentsCantWinGame;

impl StaticAbilityKind for OpponentsCantWinGame {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::OpponentsCantWinGame
    }

    fn display(&self) -> String {
        "Your opponents can't win the game".to_string()
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        // A command-zone emblem changes game rules directly. A conditional
        // self-granted ability would be confined to battlefield layer six.
        StaticAbility::restriction(
            Restriction::win_game(PlayerFilter::Opponent),
            self.display(),
        )
        .with_condition(condition)
    }

    fn apply_restrictions(&self, game: &mut GameState, _source: ObjectId, controller: PlayerId) {
        let mut tracker = CantEffectTracker::default();
        Restriction::win_game(PlayerFilter::Opponent).apply(
            game,
            &mut tracker,
            controller,
            None,
            None,
        );
        game.effect_store.cant_effects.merge(tracker);
    }
}

/// "Your life total can't change" (Platinum Emperion)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct YourLifeTotalCantChange;

impl StaticAbilityKind for YourLifeTotalCantChange {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::YourLifeTotalCantChange
    }

    fn display(&self) -> String {
        "Your life total can't change".to_string()
    }

    fn apply_restrictions(&self, game: &mut GameState, _source: ObjectId, controller: PlayerId) {
        let mut tracker = CantEffectTracker::default();
        Restriction::change_life_total(PlayerFilter::You).apply(
            game,
            &mut tracker,
            controller,
            None,
            None,
        );
        game.effect_store.cant_effects.merge(tracker);
    }
}

/// "Permanents you control can't be sacrificed"
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PermanentsCantBeSacrificed;

impl StaticAbilityKind for PermanentsCantBeSacrificed {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::PermanentsCantBeSacrificed
    }

    fn display(&self) -> String {
        "Permanents you control can't be sacrificed".to_string()
    }

    fn apply_restrictions(&self, game: &mut GameState, _source: ObjectId, controller: PlayerId) {
        let mut tracker = CantEffectTracker::default();
        Restriction::be_sacrificed(ObjectFilter::permanent().you_control()).apply(
            game,
            &mut tracker,
            controller,
            None,
            None,
        );
        game.effect_store.cant_effects.merge(tracker);
    }
}

/// "Your opponents can't cast spells"
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OpponentsCantCastSpells;

impl StaticAbilityKind for OpponentsCantCastSpells {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::OpponentsCantCastSpells
    }

    fn display(&self) -> String {
        "Your opponents can't cast spells".to_string()
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        StaticAbility::restriction(
            Restriction::cast_spells(PlayerFilter::Opponent),
            self.display(),
        )
        .with_condition(condition)
    }

    fn apply_restrictions(&self, game: &mut GameState, _source: ObjectId, controller: PlayerId) {
        let mut tracker = CantEffectTracker::default();
        Restriction::cast_spells(PlayerFilter::Opponent).apply(
            game,
            &mut tracker,
            controller,
            None,
            None,
        );
        game.effect_store.cant_effects.merge(tracker);
    }
}

/// "Split second" (while this spell is on the stack).
///
/// As long as this spell is on the stack, players can't cast spells or activate abilities
/// that aren't mana abilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SplitSecond;

impl StaticAbilityKind for SplitSecond {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::SplitSecond
    }

    fn display(&self) -> String {
        "Split second".to_string()
    }

    fn is_keyword(&self) -> bool {
        true
    }

    fn apply_restrictions(&self, game: &mut GameState, source: ObjectId, controller: PlayerId) {
        let mut tracker = CantEffectTracker::default();
        // Record the spell as the restriction's source. CR 601.2e revalidates a
        // completed proposal while the spell is already on the stack, so the
        // announcement has to be able to tell this prohibition apart from one
        // that some other object imposes.
        Restriction::cast_spells(PlayerFilter::Any).apply(
            game,
            &mut tracker,
            controller,
            Some(source),
            None,
        );
        Restriction::activate_non_mana_abilities(PlayerFilter::Any).apply(
            game,
            &mut tracker,
            controller,
            None,
            None,
        );
        game.effect_store.cant_effects.merge(tracker);
    }
}

/// "Rebound" spell keyword.
///
/// Runtime handling is performed during spell resolution in `game_loop.rs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rebound;

impl StaticAbilityKind for Rebound {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::Rebound
    }

    fn display(&self) -> String {
        "Rebound".to_string()
    }

    fn is_keyword(&self) -> bool {
        true
    }
}

/// "Cascade" spell keyword.
///
/// Runtime handling is performed as a synthetic cast trigger in `triggers/check.rs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Cascade;

impl StaticAbilityKind for Cascade {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::Cascade
    }

    // A marker read where spells are cast and countered; it emits no effect.
    fn may_generate_continuous_effects(&self) -> bool {
        false
    }

    fn display(&self) -> String {
        "Cascade".to_string()
    }

    fn is_keyword(&self) -> bool {
        true
    }
}

/// "Storied" on a permanent: if its controller controls three or more
/// artifacts, legendaries, and/or Sagas, they have an enduring story for the
/// rest of the game. Checked during continuous-state refresh like Ascend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Storied;

impl StaticAbilityKind for Storied {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::Storied
    }

    fn display(&self) -> String {
        "Storied".to_string()
    }

    fn is_keyword(&self) -> bool {
        true
    }
}

/// "Ascend" on a permanent.
///
/// The designation check is performed during continuous-state refresh after
/// continuous effects have been reapplied, as required by rule 702.131b.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ascend;

impl StaticAbilityKind for Ascend {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::Ascend
    }

    fn display(&self) -> String {
        "Ascend".to_string()
    }

    fn is_keyword(&self) -> bool {
        true
    }
}

/// "As you cascade, you may put a land card from among the exiled cards onto the battlefield tapped."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CascadeLandDrop;

impl StaticAbilityKind for CascadeLandDrop {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CascadeLandDrop
    }

    fn display(&self) -> String {
        "As you cascade, you may put a land card from among the exiled cards onto the battlefield tapped".to_string()
    }
}

/// "For each {B} in a cost, you may pay 2 life rather than pay that mana."
/// (K'rrik, Son of Yawgmoth), for any one colored or colorless symbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManaMayBePaidWithLife {
    symbol: crate::mana::ManaSymbol,
    life: u8,
}

impl ManaMayBePaidWithLife {
    pub fn new(symbol: crate::mana::ManaSymbol, life: u8) -> Self {
        Self { symbol, life }
    }
}

impl StaticAbilityKind for ManaMayBePaidWithLife {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::ManaMayBePaidWithLife
    }

    fn display(&self) -> String {
        format!(
            "For each {} in a cost, you may pay {} life rather than pay that mana",
            crate::mana::ManaCost::from_symbols(vec![self.symbol]).to_oracle(),
            self.life
        )
    }

    fn mana_life_payment(&self) -> Option<(crate::mana::ManaSymbol, u8)> {
        Some((self.symbol, self.life))
    }
}

/// "As long as ~ is untapped, each spell that would cost less than N mana to cast costs N mana to cast."
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MinimumSpellTotalMana {
    minimum: u32,
}

impl MinimumSpellTotalMana {
    pub fn new(minimum: u32) -> Self {
        Self { minimum }
    }
}

impl StaticAbilityKind for MinimumSpellTotalMana {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::MinimumSpellTotalMana
    }

    fn display(&self) -> String {
        format!(
            "As long as {this_perm} is untapped, each spell that would cost less than {} mana to cast costs {} mana to cast",
            self.minimum, self.minimum
        , this_perm = ironsmith_core::filter_model::this_perm())
    }

    fn activity_is_constant(&self) -> bool {

        false

    }


    fn is_active(&self, game: &GameState, source: ObjectId) -> bool {
        game.object(source).is_some_and(|object| {
            object.zone == crate::zone::Zone::Battlefield && !game.is_tapped(source)
        })
    }

    fn minimum_total_spell_mana(&self) -> Option<u32> {
        Some(self.minimum)
    }
}

/// "Players can't pay life or sacrifice nonland permanents to cast spells or activate abilities."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CantPayLifeOrSacrificeNonlandForCastOrActivate;

impl StaticAbilityKind for CantPayLifeOrSacrificeNonlandForCastOrActivate {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CantPayLifeOrSacrificeNonlandForCastOrActivate
    }

    fn display(&self) -> String {
        "Players can't pay life or sacrifice nonland permanents to cast spells or activate abilities".to_string()
    }

    fn forbids_paying_life_for_cast_or_activate(&self) -> bool {
        true
    }

    fn forbids_sacrificing_nonland_for_cast_or_activate(&self) -> bool {
        true
    }
}

/// "Unleash" static restriction.
///
/// A creature with unleash can't block as long as it has a +1/+1 counter on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Unleash;

impl StaticAbilityKind for Unleash {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::Unleash
    }

    fn display(&self) -> String {
        "This creature can't block as long as it has a +1/+1 counter on it".to_string()
    }

    fn is_keyword(&self) -> bool {
        true
    }

    fn apply_restrictions(&self, game: &mut GameState, source: ObjectId, controller: PlayerId) {
        let mut tracker = CantEffectTracker::default();
        Restriction::block(
            ObjectFilter::specific(source).with_counter_type(CounterType::PlusOnePlusOne),
        )
        .apply(game, &mut tracker, controller, Some(source), None);
        game.effect_store.cant_effects.merge(tracker);
    }
}

/// "Your opponents can't draw more than one card each turn"
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OpponentsCantDrawExtraCards;

impl StaticAbilityKind for OpponentsCantDrawExtraCards {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::OpponentsCantDrawExtraCards
    }

    fn display(&self) -> String {
        "Your opponents can't draw more than one card each turn".to_string()
    }

    fn apply_restrictions(&self, game: &mut GameState, _source: ObjectId, controller: PlayerId) {
        let mut tracker = CantEffectTracker::default();
        Restriction::draw_extra_cards(PlayerFilter::Opponent).apply(
            game,
            &mut tracker,
            controller,
            None,
            None,
        );
        game.effect_store.cant_effects.merge(tracker);
    }
}

/// "Counters can't be put on this permanent"
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CantHaveCountersPlaced;

impl StaticAbilityKind for CantHaveCountersPlaced {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CantHaveCountersPlaced
    }

    fn display(&self) -> String {
        // The audit reading names the permanent as the subject of its own
        // rule: "This creature can't have counters put on it."
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            return format!(
                "{} can't have counters put on it",
                ironsmith_core::filter_model::cap_this_perm()
            );
        }
        format!("Counters can't be put on {this_perm}", this_perm = ironsmith_core::filter_model::this_perm()).to_string()
    }

    fn apply_restrictions(&self, game: &mut GameState, source: ObjectId, _controller: PlayerId) {
        let mut tracker = CantEffectTracker::default();
        Restriction::have_counters_placed(ObjectFilter::specific(source)).apply(
            game,
            &mut tracker,
            _controller,
            Some(source),
            None,
        );
        game.effect_store.cant_effects.merge(tracker);
    }
}

/// A permanent "can't have more than N [kind] counters on it" (CR 704.5r).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CounterLimit {
    pub counter_type: CounterType,
    pub maximum: u32,
    pub display: String,
}

impl CounterLimit {
    pub fn new(counter_type: CounterType, maximum: u32, display: impl Into<String>) -> Self {
        Self {
            counter_type,
            maximum,
            display: display.into(),
        }
    }
}

impl StaticAbilityKind for CounterLimit {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CounterLimit
    }

    fn display(&self) -> String {
        ironsmith_core::semantic_audit::retained("CounterLimit", &self.display, self)
    }

    fn counter_limit(&self) -> Option<(CounterType, u32)> {
        Some((self.counter_type, self.maximum))
    }
}

/// A restriction on copying this spell, not abilities of its source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CantBeCopied;
impl StaticAbilityKind for CantBeCopied {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CantBeCopied
    }
    fn display(&self) -> String {
        "This spell can't be copied".into()
    }
}

/// "This spell can't be countered"
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CantBeCountered;

impl StaticAbilityKind for CantBeCountered {
    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::CantBeCountered
    }

    // A marker read where spells are cast and countered; it emits no effect.
    fn may_generate_continuous_effects(&self) -> bool {
        false
    }

    fn display(&self) -> String {
        "This spell can't be countered".to_string()
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        StaticAbility::restriction(
            Restriction::be_countered(ObjectFilter::source()),
            self.display(),
        )
        .with_condition(condition)
    }

    fn apply_restrictions(&self, game: &mut GameState, source: ObjectId, controller: PlayerId) {
        let mut tracker = CantEffectTracker::default();
        Restriction::be_countered(ObjectFilter::source()).apply(
            game,
            &mut tracker,
            controller,
            Some(source),
            None,
        );
        game.effect_store.cant_effects.merge(tracker);
    }

    fn cant_be_countered(&self) -> bool {
        true
    }
}

/// A request to the installed audit reader
/// ([`ironsmith_core::semantic_audit::described_value`]): restrictions on
/// their own source, read as one sentence about the object that has them,
/// named `recipient` in the given number. `subject_led` asks for the sentence
/// that opens with the recipient ("Enchanted creature can't attack or
/// block"); otherwise for one that names it elsewhere ("All creatures able
/// to block enchanted creature do so"). Unanswered for restrictions on
/// anything else.
pub struct SourceRuleReading {
    pub restrictions: Vec<Restriction>,
    pub recipient: String,
    pub singular: bool,
    pub subject_led: bool,
}

/// Generic static restriction ability with custom display text.
#[derive(Debug, Clone, PartialEq)]
pub struct RuleRestriction {
    pub restriction: Restriction,
    pub additional_restrictions: Vec<Restriction>,
    pub display: String,
    pub condition: Option<crate::ConditionExpr>,
}

impl RuleRestriction {
    fn conditional_be_blocked_parts(&self) -> Option<(&ObjectFilter, &crate::ConditionExpr)> {
        if !self.additional_restrictions.is_empty() {
            return None;
        }
        let Restriction::BeBlocked(attackers) = &self.restriction else {
            return None;
        };
        Some((attackers, self.condition.as_ref()?))
    }

    fn conditional_be_blocked_tracker(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<CantEffectTracker> {
        let (attackers, condition) = self.conditional_be_blocked_parts()?;
        let filter_ctx = game.filter_context_for_combat(controller, Some(source), None, None);
        let players = game
            .players
            .iter()
            .filter(|player| player.is_in_game())
            .map(|player| player.id)
            .collect::<Vec<_>>();
        // A condition that holds whichever player defends (for example "if you
        // control an artifact") is an ordinary can't-be-blocked restriction, so
        // it is visible outside combat as well.
        let holds_for_every_defender = !players.is_empty()
            && players.iter().all(|&defending_player| {
                crate::condition_eval::evaluate_condition_external(
                    game,
                    condition,
                    &crate::condition_eval::ExternalEvaluationContext {
                        controller,
                        source,
                        defending_player: Some(defending_player),
                        attacking_player: Some(controller),
                        filter_source: Some(source),
                        iterated_player: None,
                        triggering_event: None,
                        trigger_identity: None,
                        ability_index: None,
                        options: Default::default(),
                    },
                )
            });
        let mut tracker = CantEffectTracker::default();
        for &attacker in &game.battlefield {
            if let Some(object) = game.object(attacker)
                && attackers.matches(object, &filter_ctx, game)
            {
                if holds_for_every_defender {
                    tracker.cant_be_blocked.insert(attacker);
                    continue;
                }
                tracker.conditional_cant_be_blocked.push(
                    crate::game_state::ConditionalBeBlockedRestriction {
                        attacker,
                        source,
                        controller,
                        condition: condition.clone(),
                    },
                );
            }
        }
        Some(tracker)
    }

    fn conditional_block_parts(&self) -> Option<(&ObjectFilter, &crate::ConditionExpr)> {
        if !self.additional_restrictions.is_empty() {
            return None;
        }
        let Restriction::Block(blockers) = &self.restriction else {
            return None;
        };
        Some((blockers, self.condition.as_ref()?))
    }

    fn conditional_block_tracker(
        &self,
        game: &GameState,
        source: ObjectId,
        controller: PlayerId,
    ) -> Option<CantEffectTracker> {
        let (blockers, condition) = self.conditional_block_parts()?;
        let filter_ctx = game.filter_context_for_combat(controller, Some(source), None, None);
        let players = game
            .players
            .iter()
            .filter(|player| player.is_in_game())
            .map(|player| player.id)
            .collect::<Vec<_>>();
        let mut tracker = CantEffectTracker::default();
        for &blocker in &game.battlefield {
            let Some(object) = game.object(blocker) else {
                continue;
            };
            if !blockers.matches(object, &filter_ctx, game) {
                continue;
            }
            let defending_player = game.controller_of(object);
            let prohibited = players
                .iter()
                .copied()
                .filter(|&attacking_player| {
                    crate::condition_eval::evaluate_condition_external(
                        game,
                        condition,
                        &crate::condition_eval::ExternalEvaluationContext {
                            controller,
                            source,
                            defending_player: Some(defending_player),
                            attacking_player: Some(attacking_player),
                            filter_source: Some(source),
                            iterated_player: None,
                            triggering_event: None,
                            trigger_identity: None,
                            ability_index: None,
                            options: Default::default(),
                        },
                    )
                })
                .collect::<std::collections::HashSet<_>>();
            // Conditions independent of the opposing player still produce a
            // global block prohibition, including when no attackers exist.
            if !players.is_empty() && prohibited.len() == players.len() {
                tracker.cant_block.insert(blocker);
            } else {
                for &attacker in &game.battlefield {
                    if game
                        .object(attacker)
                        .is_some_and(|object| prohibited.contains(&game.controller_of(object)))
                    {
                        tracker
                            .cant_block_specific_attackers
                            .entry(blocker)
                            .or_default()
                            .insert(attacker);
                    }
                }
            }
        }
        Some(tracker)
    }

    pub fn new(restriction: Restriction, display: String) -> Self {
        Self {
            restriction,
            additional_restrictions: Vec::new(),
            display,
            condition: None,
        }
    }

    pub fn new_many(restrictions: Vec<Restriction>, display: String) -> Self {
        let mut restrictions = restrictions.into_iter();
        let restriction = restrictions
            .next()
            .expect("a rule-restriction ability requires at least one restriction");
        Self {
            restriction,
            additional_restrictions: restrictions.collect(),
            display,
            condition: None,
        }
    }

    pub fn with_condition(mut self, condition: crate::ConditionExpr) -> Self {
        self.condition = Some(match self.condition.take() {
            Some(existing) => crate::ConditionExpr::And(Box::new(existing), Box::new(condition)),
            None => condition,
        });
        self
    }
}

fn display_rule_restriction_condition(condition: &crate::ConditionExpr) -> Option<String> {
    match condition {
        crate::ConditionExpr::Not(inner) if is_you_have_max_speed_condition(inner) => {
            Some("unless you have max speed".to_string())
        }
        crate::ConditionExpr::ActivationTiming(
            crate::ability::ActivationTiming::DuringYourTurn,
        ) => Some("During your turn".to_string()),
        crate::ConditionExpr::ActivationTiming(crate::ability::ActivationTiming::DuringCombat) => {
            Some("During combat".to_string())
        }
        crate::ConditionExpr::XValueAtLeast(amount) => Some(format!("if X is {amount} or more")),
        _ => {
            let described = super::describe_static_condition(condition);
            if described.contains("ConditionExpr") || described.contains("ValueComparison") {
                None
            } else {
                Some(described)
            }
        }
    }
}

fn is_you_have_max_speed_condition(condition: &crate::ConditionExpr) -> bool {
    matches!(
        condition,
        crate::ConditionExpr::ValueComparison {
            left: crate::effect::Value::Speed(crate::target::PlayerFilter::You),
            operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
            right: crate::effect::Value::Fixed(4),
        }
    )
}

fn is_equipment_attached_to_creature_during_your_turn(condition: &crate::ConditionExpr) -> bool {
    let crate::ConditionExpr::And(left, right) = condition else {
        return false;
    };
    let attached = |condition: &crate::ConditionExpr| {
        matches!(
            condition,
            crate::ConditionExpr::AttachedToSourceMatches(filter)
                if *filter == ObjectFilter::creature()
        )
    };
    let during_your_turn = |condition: &crate::ConditionExpr| {
        matches!(
            condition,
            crate::ConditionExpr::ActivationTiming(
                crate::ability::ActivationTiming::DuringYourTurn
            )
        )
    };
    (attached(left) && during_your_turn(right)) || (during_your_turn(left) && attached(right))
}

fn lowercase_first_ascii(text: &str) -> String {
    let mut bytes = text.as_bytes().to_vec();
    if let Some(first) = bytes.first_mut() {
        first.make_ascii_lowercase();
    }
    String::from_utf8(bytes).unwrap_or_else(|_| text.to_string())
}

impl StaticAbilityKind for RuleRestriction {
    fn canonical_model(&self) -> Option<super::CompiledStaticAbility> {
        // Native materializers also construct this ordinary runtime leaf. Its
        // typed payload must remain available to source-context rebinding.
        if self.condition.is_some(){return None}
        Some(super::CompiledStaticAbility {
            id:Some(StaticAbilityId::RuleRestriction),label:self.display.clone(),
            payload:ironsmith_core::StaticAbilityPayload::RuleRestriction {
                restriction:self.restriction.clone(),additional_restrictions:self.additional_restrictions.clone(),display:self.display.clone(),
            },
        })
    }
    fn may_generate_continuous_effects(&self) -> bool {
        // Keep unreviewed and conditional restrictions conservative for the
        // mana dependency classifier. These unconditional derived limits do
        // not change characteristics or mana-source eligibility.
        self.condition.is_some()
            || !std::iter::once(&self.restriction)
                .chain(&self.additional_restrictions)
                .all(|restriction| {
                    matches!(
                        restriction,
                        Restriction::AdditionalLandPlays(_, _)
                            | Restriction::NoMaximumHandSize(_)
                            | Restriction::ReduceMaximumHandSize(_, _)
                            // "Damage can't be prevented" touches no
                            // characteristic and no mana source.
                            | Restriction::PreventDamage
                    )
                })
    }

    fn id(&self) -> StaticAbilityId {
        StaticAbilityId::RuleRestriction
    }

    fn recipient_reading(&self, recipient: &str, singular: bool) -> Option<super::RecipientReading> {
        // Worded by the installed audit reader from the typed restrictions,
        // for ungated restrictions on the ability's own source.
        if !ironsmith_core::semantic_audit::semantic_audit_active() || self.condition.is_some() {
            return None;
        }
        let read = |subject_led| {
            ironsmith_core::semantic_audit::described_value(&SourceRuleReading {
                restrictions: std::iter::once(&self.restriction)
                    .chain(&self.additional_restrictions)
                    .cloned()
                    .collect(),
                recipient: recipient.to_string(),
                singular,
                subject_led,
            })
            .map(|sentence| super::RecipientReading { sentence, subject_led })
        };
        read(true).or_else(|| read(false))
    }

    fn display(&self) -> String {
        if ironsmith_core::semantic_audit::semantic_audit_active() {
            use ironsmith_core::semantic_audit::{audited_condition, audited_value};
            let mut text = std::iter::once(&self.restriction)
                .chain(&self.additional_restrictions)
                .map(|restriction| audited_value("Restriction", restriction, restriction))
                .collect::<Vec<_>>()
                .join(" and ");
            if let Some(condition) = &self.condition {
                text.push_str(" as long as ");
                text.push_str(&audited_condition("RuleRestriction", condition));
            }
            return text;
        }
        let Some(condition) = &self.condition else {
            return self.display.clone();
        };
        if is_equipment_attached_to_creature_during_your_turn(condition) {
            return format!(
                "As long as this Equipment is attached to a creature, {} during your turn",
                lowercase_first_ascii(self.display.trim())
            );
        }
        // An untap rule whose authored sentence already carries its gate
        // ("... doesn't untap during its controller's untap step if it has a
        // sleep counter on it", Venarian Gold).
        if matches!(self.restriction, Restriction::Untap(_))
            && self.additional_restrictions.is_empty()
            && (self.display.contains(" untap step if ")
                || self.display.contains(" untap step unless "))
        {
            return self.display.clone();
        }
        let Some(condition_text) = display_rule_restriction_condition(condition) else {
            return self.display.clone();
        };
        let body = self.display.trim();
        let body_lower = body.to_ascii_lowercase();
        // The authored restriction can already carry its gate as an "if"
        // clause ("You can't play lands if this creature was cast this
        // turn", Rock Jockey).
        let gate_as_if = condition_text
            .strip_prefix("as long as ")
            .map(|gate| format!(" if {}", gate.to_ascii_lowercase()));
        if body_lower.contains(&condition_text.to_ascii_lowercase())
            || gate_as_if
                .as_ref()
                .is_some_and(|gate| body_lower.trim_end_matches('.').ends_with(gate.as_str()))
            || (body_lower.contains(" unless ")
                && matches!(condition, crate::ConditionExpr::Not(_)))
        {
            body.to_string()
        } else if matches!(
            condition,
            crate::ConditionExpr::ActivationTiming(
                crate::ability::ActivationTiming::DuringYourTurn
                    | crate::ability::ActivationTiming::DuringCombat
            )
        ) {
            format!("{condition_text}, {body}")
        } else {
            format!("{body} {condition_text}")
        }
    }

    fn with_static_condition(&self, condition: crate::ConditionExpr) -> Option<StaticAbility> {
        Some(StaticAbility::new(self.clone().with_condition(condition)))
    }

    fn rule_restriction_parts(
        &self,
    ) -> Option<(
        &crate::effect::Restriction,
        &str,
        Option<&crate::ConditionExpr>,
    )> {
        Some((&self.restriction, &self.display, self.condition.as_ref()))
    }

    fn activity_is_constant(&self) -> bool {

        false

    }


    fn is_active(&self, game: &GameState, source: ObjectId) -> bool {
        let Some(condition) = &self.condition else {
            return true;
        };
        // Blocking conditions are evaluated with the actual opposing player
        // while building the pair restrictions, rather than in a global context.
        if self.conditional_block_parts().is_some()
            || self.conditional_be_blocked_parts().is_some()
        {
            return true;
        }
        let controller = match game.object(source) {
            Some(object) => game.controller_of(object),
            None => return false,
        };
        let eval_ctx = crate::condition_eval::ExternalEvaluationContext {
            controller,
            source,
            defending_player: None,
            attacking_player: None,
            filter_source: Some(source),
            iterated_player: None,
            triggering_event: None,
            trigger_identity: None,
            ability_index: None,
            options: Default::default(),
        };
        crate::condition_eval::evaluate_condition_external(game, condition, &eval_ctx)
    }

    fn apply_restrictions(&self, game: &mut GameState, source: ObjectId, controller: PlayerId) {
        if let Some(tracker) = self.conditional_be_blocked_tracker(game, source, controller) {
            game.effect_store.cant_effects.merge(tracker);
            return;
        }
        if let Some(tracker) = self.conditional_block_tracker(game, source, controller) {
            game.effect_store.cant_effects.merge(tracker);
            return;
        }
        let mut tracker = CantEffectTracker::default();
        // "Enchanted creature's controller can't ..." names the object this
        // Aura/Equipment is attached to through the "enchanted"/"equipped"
        // tags, which only resolution binds. Bind them here from the source's
        // attachment.
        let mut tagged_objects = std::collections::HashMap::new();
        if let Some(attached) = game
            .object(source)
            .and_then(|object| object.attached_to.as_ref())
            .and_then(|target| target.object_id())
            .and_then(|attached| game.object(attached))
        {
            let mut snapshot = crate::snapshot::ObjectSnapshot::from_object(attached, game);
            snapshot.controller = game.controller_of(attached);
            for tag in ["enchanted", "equipped", "fortified"] {
                tagged_objects.insert(crate::tag::TagKey::from(tag), vec![snapshot.clone()]);
            }
        }
        self.restriction.apply_with_tagged_objects(
            game,
            &mut tracker,
            controller,
            Some(source),
            None,
            &tagged_objects,
        );
        for restriction in &self.additional_restrictions {
            restriction.apply_with_tagged_objects(
                game,
                &mut tracker,
                controller,
                Some(source),
                None,
                &tagged_objects,
            );
        }
        // "for that player to ignore this effect until end of turn" (Damping
        // Engine): a player who took this source's ignore special action is
        // not bound by its player restrictions this turn.
        let ignoring = game
            .players
            .iter()
            .map(|player| player.id)
            .filter(|player| game.player_ignores_source_static_effect_this_turn(source, *player))
            .collect::<Vec<_>>();
        for player in ignoring {
            tracker.cant_gain_life.remove(&player);
            tracker.cant_search.remove(&player);
            tracker.cant_cast_filters.remove(&player);
            tracker.cant_play_land_filters.remove(&player);
            tracker.cast_spells_only_as_sorcery.remove(&player);
            tracker.cant_activate_non_mana_abilities.remove(&player);
            tracker.cant_activate_non_mana_non_loyalty_abilities.remove(&player);
            tracker.cant_cast_limit_filters.remove(&player);
            tracker.cant_cast_more_than.remove(&player);
            tracker.cant_activate_abilities.remove(&player);
            tracker.cant_draw.remove(&player);
            tracker.cant_draw_extra_cards.remove(&player);
        }
        game.effect_store.cant_effects.merge(tracker);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zero_life_loss_restriction_preserves_other_loss_causes() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let source = ObjectId::from_raw(42);
        game.add_restriction_effect(
            Restriction::LoseGameForZeroLife(PlayerFilter::You),
            crate::effect::Until::EndOfTurn,
            source,
            alice,
            None,
        );
        game.update_cant_effects();
        game.player_mut(alice).unwrap().life = 0;
        assert!(game.can_lose_game(alice));
        assert!(!crate::rules::state_based::check_state_based_actions(&game).iter().any(|action|
            matches!(action, crate::rules::state_based::StateBasedAction::PlayerLoses { player, reason: crate::rules::state_based::LoseReason::ZeroLife } if *player == alice)));
        game.player_mut(alice).unwrap().poison_counters = 10;
        assert!(crate::rules::state_based::check_state_based_actions(&game).iter().any(|action|
            matches!(action, crate::rules::state_based::StateBasedAction::PlayerLoses { player, reason: crate::rules::state_based::LoseReason::Poison } if *player == alice)));
        let mut ctx = crate::effects::ExecutionContext::new_default(source, alice);
        crate::effects::execute_effect(
            &mut game,
            &crate::effect::Effect::lose_the_game(),
            &mut ctx,
        )
        .unwrap();
        assert!(!game.player(alice).unwrap().is_in_game());
    }

    use crate::effect::{Value, ValueComparisonOperator};
    use crate::zone::Zone;

    #[test]
    fn rule_restriction_display_does_not_duplicate_embedded_unless_condition() {
        let condition =
            crate::ConditionExpr::Not(Box::new(crate::ConditionExpr::ValueComparison {
                left: Value::Count(ObjectFilter::default().in_zone(Zone::Exile).nontoken()),
                operator: ValueComparisonOperator::GreaterThanOrEqual,
                right: Value::Fixed(7),
            }));
        let ability = RuleRestriction::new(
            Restriction::attack_or_block(ObjectFilter::source()),
            "This creature can't attack or block unless there are seven or more cards in exile."
                .to_string(),
        )
        .with_condition(condition);

        let rendered = ability.display();
        assert_eq!(
            rendered,
            "This creature can't attack or block unless there are seven or more cards in exile."
        );
        assert!(!rendered.contains("as long as not"), "{rendered}");
    }
}
