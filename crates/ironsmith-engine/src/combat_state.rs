//! Combat state management for MTG.
//!
//! This module handles combat declaration and state tracking including:
//! - Attacker declarations
//! - Blocker declarations
//! - Damage assignment order
//! - Combat queries

use std::collections::{HashMap, HashSet};

use crate::filter::{FilterContext, ObjectFilterExt as _};
use crate::game_state::GameState;
use crate::ids::{ObjectId, PlayerId};
use crate::rules::combat::{
    can_attack_target, can_block, maximum_blockers, minimum_blockers_with_game,
};
use crate::static_abilities::StaticAbility;
use crate::zone::Zone;

/// Exact attacking tenure, retained in the native copy-on-write combat owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AttackingRoleId(pub(crate) usize);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DefendingPlayersId(pub(crate) usize);

/// Current-or-last combat actor. None on an envelope means no inherited role;
/// Missing is an explicit lack of required evidence, not an empty player set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefendingPlayerReference {
    Selected(PlayerId),
    KnownAbsent,
    Attacker { attacker: ObjectId, role: AttackingRoleId },
    CombatOpponents { attacking_player: PlayerId, defenders: DefendingPlayersId },
    LegacyAttack { attacker: ObjectId, player: PlayerId },
    Missing,
}
#[derive(Debug, Clone)]
pub(crate) struct RetainedAttackingRole {
    pub attacker: ObjectId,
    pub last_defender: Option<PlayerId>,
}

/// Combat state tracking.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CombatState {
    /// Direct-player declarations from the latest begun declare attackers
    /// step in this combat. None is absent/uncommitted, Some(empty) is a
    /// completed declaration with no directly attacked player. Retained after
    /// that step ends; a "this step" consumer must require DeclareAttackers.
    /// Reset at every new declaration-step entry, even in the same combat.
    pub last_attack_declaration_step_players: Option<std::collections::BTreeSet<PlayerId>>,
    /// CR 509.1h: attackers are neither blocked nor unblocked until the whole
    /// declaration (including its costs) completes, even when no blockers exist.
    pub block_declaration_complete: bool,
    /// All declared attackers with their targets.
    pub attackers: Vec<AttackerInfo>,
    /// Mapping from attacker to their blockers.
    /// Ordered so every iteration (damage, triggers, sync) is peer-stable.
    pub blockers: std::collections::BTreeMap<ObjectId, Vec<ObjectId>>,
    /// Creatures still blocking after their attacker was removed from combat (CR 509.1g).
    pub retained_blockers: std::collections::BTreeSet<ObjectId>,
    /// CR 509.1h: becoming blocked persists when the last blocker leaves.
    pub blocked_attackers: HashSet<ObjectId>,
    /// Damage assignment order: attacker -> ordered list of blockers.
    pub damage_assignment_order: std::collections::BTreeMap<ObjectId, Vec<ObjectId>>,
    /// Attacking bands declared for the current combat.
    pub attacking_bands: Vec<Vec<ObjectId>>,
    /// Creatures that were required to attack when they were declared this combat.
    pub had_to_attack_this_combat: HashSet<ObjectId>,
    /// CR 506.4 / 506.4e: the card types each attacked planeswalker or battle
    /// had when it began being attacked this combat.
    pub attacked_permanent_types: HashMap<ObjectId, AttackedPermanentTypes>,
}

/// Whether an attacked permanent was a planeswalker and/or a battle when it
/// began being attacked. It stays attacked only while it keeps a type it was
/// attacked as; CR 506.4e's both-types rules apply only if it was both.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AttackedPermanentTypes {
    pub planeswalker: bool,
    pub battle: bool,
}

impl CombatState {
    pub(crate) fn blocking_creatures(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.blockers
            .values()
            .flatten()
            .copied()
            .chain(self.retained_blockers.iter().copied())
    }

    pub(crate) fn remove_combatant(&mut self, id: ObjectId) -> bool {
        let was_participating = self
            .attackers
            .iter()
            .any(|attacker| attacker.creature == id)
            || is_blocking(self, id);
        self.remember_blocked_attackers();
        self.attackers.retain(|attacker| attacker.creature != id);
        if let Some(blockers) = self.blockers.remove(&id) {
            self.retained_blockers.extend(blockers);
        }
        self.retained_blockers.remove(&id);
        self.blocked_attackers.remove(&id);
        self.damage_assignment_order.remove(&id);
        self
            .attacking_bands
            .iter_mut()
            .for_each(|band| band.retain(|member| *member != id));
        self.attacking_bands.retain(|band| !band.is_empty());
        self.had_to_attack_this_combat.remove(&id);
        for blockers in self.blockers.values_mut() {
            blockers.retain(|blocker| *blocker != id);
        }
        for order in self.damage_assignment_order.values_mut() {
            order.retain(|object| *object != id);
        }
        was_participating
    }
    pub(crate) fn remove_attacked_permanent(&mut self, permanent: ObjectId,
        planeswalker_defender: Option<PlayerId>, battle_defender: Option<PlayerId>) -> bool
    {
        if !self.attackers.iter().any(|info| info.target.attacked_permanent() == Some(permanent)) { return false; }
        self.attacked_permanent_types.remove(&permanent);
        for info in &mut self.attackers {
            info.target = match info.target {
                crate::combat_state::AttackTarget::Planeswalker(id) if id == permanent => {
                    crate::combat_state::AttackTarget::Nothing {
                        defending_player: planeswalker_defender,
                        was_planeswalker: true,
                    }
                }
                crate::combat_state::AttackTarget::Battle(id) if id == permanent => {
                    crate::combat_state::AttackTarget::Nothing {
                        defending_player: battle_defender,
                        was_planeswalker: false,
                    }
                }
                ref other => other.clone(),
            };
        }
        true
    }

    /// Record, for each planeswalker or battle that just began being
    /// attacked, the card types it has now (CR 506.4e). Already-recorded
    /// permanents keep their declaration-time types.
    pub fn record_attacked_permanent_types(&mut self, game: &GameState) {
        for info in &self.attackers {
            let Some(permanent) = info.target.attacked_permanent() else {
                continue;
            };
            self.attacked_permanent_types
                .entry(permanent)
                .or_insert_with(|| info.target.permanent_types(game, permanent));
        }
    }

    pub fn remember_blocked_attackers(&mut self) {
        self.blocked_attackers.extend(
            self.blockers
                .iter()
                .filter(|(_, blockers)| !blockers.is_empty())
                .map(|(attacker, _)| *attacker),
        );
    }
    pub fn creature_had_to_attack_this_combat(&self, creature: ObjectId) -> bool {
        self.had_to_attack_this_combat.contains(&creature)
    }
}

/// Information about an attacking creature.
#[derive(Debug, Clone, PartialEq)]
pub struct AttackerInfo {
    /// The attacking creature's ObjectId.
    pub creature: ObjectId,
    /// What the creature is attacking.
    pub target: AttackTarget,
}

/// The target of an attack.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize, serde::Deserialize))]
pub enum AttackTarget {
    /// Attacking a player.
    Player(PlayerId),
    /// Attacking a planeswalker.
    Planeswalker(ObjectId),
    /// Attacking a battle.
    Battle(ObjectId),
    /// CR 506.4c: the planeswalker or battle this creature was attacking was
    /// removed from combat. The creature is still an attacking creature (it
    /// can be blocked), but it isn't attacking any player, planeswalker, or
    /// battle, so it assigns no combat damage if unblocked (CR 510.1b).
    /// `defending_player` keeps the player it was attacking at declaration
    /// (CR 508.5). Never a legal target to declare an attack against.
    Nothing {
        defending_player: Option<PlayerId>,
        /// Whether it was attacking a planeswalker (not a battle) before, so
        /// trample over planeswalkers can still reach the defending player
        /// (CR 702.19e).
        was_planeswalker: bool,
    },
}

impl AttackTarget {
    pub(crate) fn permanent_types(
        &self,
        game: &GameState,
        permanent: ObjectId,
    ) -> AttackedPermanentTypes {
        let as_battle = matches!(self, Self::Battle(_));
        AttackedPermanentTypes {
            planeswalker: !as_battle
                || game.object_has_card_type(permanent, crate::types::CardType::Planeswalker),
            battle: as_battle
                || game.object_has_card_type(permanent, crate::types::CardType::Battle),
        }
    }

    /// The planeswalker or battle being attacked, if any.
    pub fn attacked_permanent(&self) -> Option<ObjectId> {
        match self {
            AttackTarget::Planeswalker(id) | AttackTarget::Battle(id) => Some(*id),
            AttackTarget::Player(_) | AttackTarget::Nothing { .. } => None,
        }
    }

    /// Whether this creature is attacking nothing (CR 506.4c).
    pub fn is_nothing(&self) -> bool {
        matches!(self, AttackTarget::Nothing { .. })
    }
}

impl From<&AttackTarget> for crate::triggers::AttackEventTarget {
    fn from(target: &AttackTarget) -> Self {
        match *target {
            AttackTarget::Player(player) => Self::Player(player),
            AttackTarget::Planeswalker(object) => Self::Planeswalker(object),
            AttackTarget::Battle(object) => Self::Battle(object),
            AttackTarget::Nothing { .. } => Self::Nothing,
        }
    }
}

impl From<crate::triggers::AttackEventTarget> for AttackTarget {
    fn from(target: crate::triggers::AttackEventTarget) -> Self {
        use crate::triggers::AttackEventTarget;
        match target {
            AttackEventTarget::Player(player) => Self::Player(player),
            AttackEventTarget::Planeswalker(object) => Self::Planeswalker(object),
            AttackEventTarget::Battle(object) => Self::Battle(object),
            AttackEventTarget::Nothing => Self::Nothing {
                defending_player: None,
                was_planeswalker: false,
            },
        }
    }
}

impl std::fmt::Display for AttackTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AttackTarget::Player(id) => write!(f, "player {}", id.0),
            AttackTarget::Planeswalker(id) => write!(f, "planeswalker #{}", id.0),
            AttackTarget::Battle(id) => write!(f, "battle #{}", id.0),
            AttackTarget::Nothing { .. } => write!(f, "nothing"),
        }
    }
}

/// Errors that can occur during combat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CombatError {
    /// The creature cannot attack (defender, summoning sickness without haste, etc.).
    CreatureCannotAttack(ObjectId),
    /// The creature cannot block the specified attacker (evasion, protection, etc.).
    CreatureCannotBlock {
        blocker: ObjectId,
        attacker: ObjectId,
    },
    /// Not enough blockers were assigned to an attacker with menace.
    NotEnoughBlockers {
        attacker: ObjectId,
        required: usize,
        provided: usize,
    },
    /// Too many blockers were assigned to an attacker with a max-blockers restriction.
    TooManyBlockers {
        attacker: ObjectId,
        maximum: usize,
        provided: usize,
    },
    /// Too many creatures were declared as attackers this combat.
    TooManyAttackers { maximum: usize, provided: usize },
    /// Too many creatures were declared as blockers this combat.
    TooManyBlockingCreatures { maximum: usize, provided: usize },
    /// The attack target is invalid (player not in game, planeswalker doesn't exist, etc.).
    InvalidAttackTarget(AttackTarget),
    /// The creature is tapped and cannot attack or block.
    CreatureTapped(ObjectId),
    /// The creature is not in combat.
    NotInCombat(ObjectId),
    /// The creature is not on the battlefield.
    NotOnBattlefield(ObjectId),
    /// The creature is not a creature.
    NotACreature(ObjectId),
    /// The creature is not controlled by the specified player.
    NotControlledBy {
        creature: ObjectId,
        expected: PlayerId,
    },
    /// The blocker order doesn't match the assigned blockers.
    InvalidBlockerOrder {
        attacker: ObjectId,
        expected_blockers: Vec<ObjectId>,
        provided_blockers: Vec<ObjectId>,
    },
    /// A creature was declared multiple times as an attacker.
    DuplicateAttacker(ObjectId),
    /// A creature was declared as blocking multiple attackers.
    DuplicateBlocker(ObjectId),
    /// The attacker doesn't exist.
    AttackerNotFound(ObjectId),
    /// A creature with "must attack if able" was not declared as an attacker.
    MustAttackNotDeclared(ObjectId),
    /// A creature that must block a specific attacker if able was not declared as doing so.
    MustBlockRequirementNotMet {
        blocker: ObjectId,
        attacker: ObjectId,
    },
    /// The shared declaration procedure rejected the whole declaration.
    InvalidDeclaration(String),
    /// Checked cost evaluation failed; this is not an illegal declaration.
    ExecutionFailed(crate::effects::ExecutionError),
}

impl std::fmt::Display for CombatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        fn object_label(id: &ObjectId) -> String {
            format!("#{}", id.0)
        }

        fn object_list(ids: &[ObjectId]) -> String {
            ids.iter().map(object_label).collect::<Vec<_>>().join(", ")
        }

        match self {
            CombatError::InvalidDeclaration(message) => write!(f, "Invalid declaration: {message}"),
            CombatError::ExecutionFailed(error) => write!(f, "Combat cost execution failed: {error}"),
            CombatError::CreatureCannotAttack(id) => {
                write!(f, "Creature {} cannot attack", object_label(id))
            }
            CombatError::CreatureCannotBlock { blocker, attacker } => {
                write!(
                    f,
                    "Creature {} cannot block {}",
                    object_label(blocker),
                    object_label(attacker)
                )
            }
            CombatError::NotEnoughBlockers {
                attacker,
                required,
                provided,
            } => {
                write!(
                    f,
                    "Attacker {} requires {} blockers but only {} were declared",
                    object_label(attacker),
                    required,
                    provided
                )
            }
            CombatError::TooManyBlockers {
                attacker,
                maximum,
                provided,
            } => {
                write!(
                    f,
                    "Attacker {} allows at most {} blockers but {} were declared",
                    object_label(attacker),
                    maximum,
                    provided
                )
            }
            CombatError::TooManyAttackers { maximum, provided } => {
                write!(
                    f,
                    "At most {} creatures can attack this combat but {} were declared",
                    maximum, provided
                )
            }
            CombatError::TooManyBlockingCreatures { maximum, provided } => {
                write!(
                    f,
                    "At most {} creatures can block this combat but {} were declared",
                    maximum, provided
                )
            }
            CombatError::InvalidAttackTarget(target) => {
                write!(f, "Invalid attack target: {target}")
            }
            CombatError::CreatureTapped(id) => {
                write!(f, "Creature {} is tapped", object_label(id))
            }
            CombatError::NotInCombat(id) => {
                write!(f, "Creature {} is not in combat", object_label(id))
            }
            CombatError::NotOnBattlefield(id) => {
                write!(f, "Creature {} is not on the battlefield", object_label(id))
            }
            CombatError::NotACreature(id) => {
                write!(f, "Object {} is not a creature", object_label(id))
            }
            CombatError::NotControlledBy { creature, expected } => {
                write!(
                    f,
                    "Creature {} is not controlled by player {}",
                    object_label(creature),
                    expected.0
                )
            }
            CombatError::InvalidBlockerOrder {
                attacker,
                expected_blockers,
                provided_blockers,
            } => {
                write!(
                    f,
                    "Invalid blocker order for attacker {}: expected [{}], got [{}]",
                    object_label(attacker),
                    object_list(expected_blockers),
                    object_list(provided_blockers)
                )
            }
            CombatError::DuplicateAttacker(id) => {
                write!(
                    f,
                    "Creature {} was declared as an attacker multiple times",
                    object_label(id)
                )
            }
            CombatError::DuplicateBlocker(id) => {
                write!(
                    f,
                    "Creature {} was declared as blocking multiple attackers",
                    object_label(id)
                )
            }
            CombatError::AttackerNotFound(id) => {
                write!(f, "Attacker {} not found", object_label(id))
            }
            CombatError::MustAttackNotDeclared(id) => {
                write!(
                    f,
                    "Creature {} must attack this combat if able but was not declared",
                    object_label(id)
                )
            }
            CombatError::MustBlockRequirementNotMet { blocker, attacker } => {
                write!(
                    f,
                    "Creature {} must block {} this combat if able but was not declared",
                    object_label(blocker),
                    object_label(attacker)
                )
            }
        }
    }
}

impl std::error::Error for CombatError {}

/// Creates a new, empty combat state.
pub fn new_combat() -> CombatState {
    CombatState::default()
}

/// Clears all combat state at end of combat.
pub fn end_combat(combat: &mut CombatState) {
    combat.last_attack_declaration_step_players = None;
    combat.block_declaration_complete = false;
    combat.attackers.clear();
    combat.blockers.clear();
    combat.retained_blockers.clear();
    combat.blocked_attackers.clear();
    combat.damage_assignment_order.clear();
    combat.attacking_bands.clear();
    combat.had_to_attack_this_combat.clear();
    combat.attacked_permanent_types.clear();
}

pub(crate) fn static_abilities_for_object(
    game: &GameState,
    object_id: ObjectId,
    effects: &[crate::continuous::ContinuousEffect],
) -> Vec<StaticAbility> {
    if game.is_phased_out(object_id) {
        return Vec::new();
    }
    if let Some(calc) = game.calculated_characteristics_for_capture(object_id, effects) {
        return calc.static_abilities.to_vec();
    }
    game.object(object_id)
        .map(|object| {
            object
                .abilities
                .iter()
                .filter_map(|ability| match &ability.kind {
                    crate::ability::AbilityKind::Static(static_ability) => {
                        Some(static_ability.clone())
                    }
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// CR 801.10–11. Each restriction counts only creatures its source can affect.
struct CreatureLimit {
    source: ObjectId,
    controller: PlayerId,
    maximum: usize,
}

#[derive(Default)]
pub(crate) struct CombatLimits {
    attacks: Vec<(CreatureLimit, Option<AttackTarget>)>,
    blocks: Vec<CreatureLimit>,
}

impl CombatLimits {
    pub(crate) fn from_battlefield(game: &GameState) -> Self {
        let effects = game.all_continuous_effects_arc();
        let mut limits = Self::default();
        for &source in &game.battlefield {
            let Some(controller) = game.controller_of_id(source) else {
                continue;
            };
            let limit = |maximum| CreatureLimit {
                source,
                controller,
                maximum,
            };
            for ability in static_abilities_for_object(game, source, &effects) {
                if let Some(maximum) = ability.max_creatures_can_attack_each_combat() {
                    limits.attacks.push((limit(maximum), None));
                }
                if let Some(maximum) = ability.max_creatures_can_attack_you_each_combat() {
                    limits
                        .attacks
                        .push((limit(maximum), Some(AttackTarget::Player(controller))));
                }
                if let Some(maximum) = ability.max_creatures_can_attack_this_each_combat() {
                    limits
                        .attacks
                        .push((limit(maximum), Some(AttackTarget::Planeswalker(source))));
                }
                if let Some(maximum) = ability.max_creatures_can_block_each_combat() {
                    limits.blocks.push(limit(maximum));
                }
            }
        }
        limits
    }

    /// An unconditional upper bound for pruning the attack requirement search.
    pub(crate) fn maximum_attackers(&self, game: &GameState) -> usize {
        if game.limited_range_of_influence().is_some() {
            return usize::MAX;
        }
        self.attacks
            .iter()
            .filter(|(_, target)| target.is_none())
            .map(|(limit, _)| limit.maximum)
            .min()
            .unwrap_or(usize::MAX)
    }

    pub(crate) fn check_attacks<'a>(
        &self,
        game: &GameState,
        attacks: impl Iterator<Item = (ObjectId, &'a AttackTarget)> + Clone,
    ) -> Result<(), CombatError> {
        for (limit, restricted_target) in &self.attacks {
            let provided = attacks
                .clone()
                .filter(|(id, target)| {
                    restricted_target
                        .as_ref()
                        .is_none_or(|restricted| restricted == *target)
                        && game.object_is_within_range(limit.controller, *id, Some(limit.source))
                })
                .count();
            if provided > limit.maximum {
                return Err(CombatError::TooManyAttackers {
                    maximum: limit.maximum,
                    provided,
                });
            }
        }
        Ok(())
    }

    fn check_blocks(
        &self,
        game: &GameState,
        blockers: impl Iterator<Item = ObjectId> + Clone,
    ) -> Result<(), CombatError> {
        for limit in &self.blocks {
            let mut counts = HashMap::new();
            for blocker in blockers.clone() {
                if game.object_is_within_range(limit.controller, blocker, Some(limit.source))
                    && let Some(player) = game.controller_of_id(blocker)
                {
                    // Separate declarations under CR 802.4b, one team declaration under 805.10d.
                    *counts
                        .entry(game.team_turn_representative(player))
                        .or_insert(0usize) += 1;
                }
            }
            if let Some(provided) = counts.into_values().max().filter(|&n| n > limit.maximum) {
                return Err(CombatError::TooManyBlockingCreatures {
                    maximum: limit.maximum,
                    provided,
                });
            }
        }
        Ok(())
    }
}

/// Declares attackers for combat.
///
/// This function validates all attackers and taps those without vigilance.
/// The active player should be the attacker.
///
/// # Arguments
/// * `game` - Mutable reference to the game state (for tapping attackers)
/// * `combat` - The combat state to update
/// * `declarations` - List of (creature, target) pairs
///
/// # Returns
/// * `Ok(())` if all declarations are valid
/// * `Err(CombatError)` if any declaration is invalid
pub fn declare_attackers(
    game: &mut GameState,
    combat: &mut CombatState,
    declarations: Vec<(ObjectId, AttackTarget)>,
) -> Result<(), CombatError> {
    let active_player = game.turn.active_player;
    let declared_attackers: Vec<ObjectId> = declarations.iter().map(|(id, _)| *id).collect();
    let all_effects = game.all_continuous_effects_arc();

    // First pass: validate all declarations
    let mut seen_attackers = std::collections::HashSet::new();
    for (creature_id, target) in &declarations {
        // Check for duplicate attackers
        if !seen_attackers.insert(*creature_id) {
            return Err(CombatError::DuplicateAttacker(*creature_id));
        }

        let creature = game
            .object(*creature_id)
            .ok_or(CombatError::NotOnBattlefield(*creature_id))?;

        // Must be on battlefield
        if creature.zone != Zone::Battlefield {
            return Err(CombatError::NotOnBattlefield(*creature_id));
        }

        // Must be a creature
        if !game.object_has_card_type_with_effects(
            *creature_id,
            crate::types::CardType::Creature,
            &all_effects,
        ) {
            return Err(CombatError::NotACreature(*creature_id));
        }
        if game.object_has_card_type_with_effects(
            *creature_id,
            crate::types::CardType::Battle,
            &all_effects,
        ) {
            return Err(CombatError::CreatureCannotAttack(*creature_id));
        }

        // Must be controlled by active player
        let attacking_player = game.controller_of(creature);
        if !game.is_active_player(attacking_player) {
            return Err(CombatError::NotControlledBy {
                creature: *creature_id,
                expected: active_player,
            });
        }

        // Must be untapped
        if game.is_tapped(*creature_id) {
            return Err(CombatError::CreatureTapped(*creature_id));
        }

        // Validate attack target
        let defending_player = match target {
            AttackTarget::Player(player_id) => {
                let player = game
                    .player(*player_id)
                    .ok_or_else(|| CombatError::InvalidAttackTarget(target.clone()))?;
                if !player.is_in_game() {
                    return Err(CombatError::InvalidAttackTarget(target.clone()));
                }
                *player_id
            }
            AttackTarget::Planeswalker(pw_id) => {
                let pw = game
                    .object(*pw_id)
                    .ok_or_else(|| CombatError::InvalidAttackTarget(target.clone()))?;
                if pw.zone != Zone::Battlefield
                    || !game.object_has_card_type_with_effects(
                        *pw_id,
                        crate::types::CardType::Planeswalker,
                        &all_effects,
                    )
                {
                    return Err(CombatError::InvalidAttackTarget(target.clone()));
                }
                game.controller_of(pw)
            }
            AttackTarget::Battle(battle_id) => {
                let battle = game
                    .object(*battle_id)
                    .ok_or_else(|| CombatError::InvalidAttackTarget(target.clone()))?;
                if battle.zone != Zone::Battlefield
                    || !game.object_has_card_type_with_effects(
                        *battle_id,
                        crate::types::CardType::Battle,
                        &all_effects,
                    )
                {
                    return Err(CombatError::InvalidAttackTarget(target.clone()));
                }
                let protector = game
                    .battle_protector(*battle_id)
                    .ok_or_else(|| CombatError::InvalidAttackTarget(target.clone()))?;
                if !game.are_opponents(attacking_player, protector) {
                    return Err(CombatError::InvalidAttackTarget(target.clone()));
                }
                protector
            }
            AttackTarget::Nothing { .. } => {
                return Err(CombatError::InvalidAttackTarget(target.clone()));
            }
        };

        if !game.player_is_within_range(attacking_player, defending_player) {
            return Err(CombatError::InvalidAttackTarget(target.clone()));
        }
        if !game.attack_direction_allows_defender(attacking_player, defending_player) {
            return Err(CombatError::InvalidAttackTarget(target.clone()));
        }

        // Must be able to attack (no defender, no summoning sickness unless haste, etc.)
        // Check both rules-based restrictions and effect-based restrictions.
        if !can_attack_target(creature, defending_player, target, game)
            || !game.can_attack(*creature_id)
            || (matches!(target, AttackTarget::Player(_))
                && !game.can_attack_player_directly(*creature_id, defending_player))
        {
            return Err(CombatError::CreatureCannotAttack(*creature_id));
        }

        let abilities = static_abilities_for_object(game, creature.id, &all_effects);
        for ability in &abilities {
            if let Some(can_attack) = ability.can_attack_with_attacking_group(
                game,
                creature.id,
                game.controller_of(creature),
                &declared_attackers,
            ) && !can_attack
            {
                return Err(CombatError::CreatureCannotAttack(*creature_id));
            }
            if let Some(can_pay) =
                ability.can_pay_attack_cost(game, creature.id, game.controller_of(creature))
                && !can_pay
            {
                return Err(CombatError::CreatureCannotAttack(*creature_id));
            }
        }
    }

    CombatLimits::from_battlefield(game)
        .check_attacks(game, declarations.iter().map(|(id, target)| (*id, target)))?;

    // The game-loop declaration owner stages taps before costs, freezes
    // vigilance and attack requirements, restores failed payments, and owns
    // attack history plus trigger qualification. This API retains its typed
    // declaration diagnostics but must not own a second commit procedure.
    let declarations = declarations
        .into_iter()
        .map(|(creature, target)| crate::decision::AttackerDeclaration { creature, target })
        .collect::<Vec<_>>();
    let mut trigger_queue = crate::triggers::TriggerQueue::new();
    match crate::game_loop::apply_attacker_declarations(
        game,
        combat,
        &mut trigger_queue,
        &declarations,
    ) {
        Ok(()) => {
            trigger_queue.defer_into_game(game);
            Ok(())
        }
        Err(crate::game_loop::GameLoopError::CombatError(error)) => Err(error),
        Err(crate::game_loop::GameLoopError::ExecutionFailed(error)) => {
            Err(CombatError::ExecutionFailed(error))
        }
        Err(error) => Err(CombatError::InvalidDeclaration(error.to_string())),
    }
}

/// Declares blockers for combat.
///
/// This function validates all blockers and enforces blocking restrictions.
/// The defending player should declare blockers.
///
/// # Arguments
/// * `game` - Reference to the game state
/// * `combat` - The combat state to update
/// * `declarations` - List of (blocker, attacker) pairs
///
/// # Returns
/// * `Ok(())` if all declarations are valid
/// * `Err(CombatError)` if any declaration is invalid
pub fn declare_blockers(
    game: &GameState,
    combat: &mut CombatState,
    declarations: Vec<(ObjectId, ObjectId)>,
) -> Result<(), CombatError> {
    declare_blockers_internal(game, combat, declarations, true, None)?;
    combat.block_declaration_complete = true;
    // Blocking changes continuous conditions even when no object is tapped.
    // The caller installs this combat state before refreshing characteristics.
    game.mark_continuous_state_dirty();
    Ok(())
}

/// Validate one defending player's declaration while retaining declarations
/// already completed by earlier defenders in APNAP order.
pub(crate) fn declare_blockers_for_defending_player(
    game: &GameState,
    combat: &mut CombatState,
    declarations: Vec<(ObjectId, ObjectId)>,
    defending_player: PlayerId,
) -> Result<(), CombatError> {
    declare_blockers_internal(game, combat, declarations, true, Some(defending_player))
}

/// Standalone declaration callers can supply their combat separately from the
/// game. Conditional abilities and landwalk must see those same attack targets.
pub(crate) fn blocking_query_state<'a>(
    game: &'a GameState,
    combat: &CombatState,
) -> Result<std::borrow::Cow<'a, GameState>, crate::static_ability_processor::StaticEffectDiscoveryError> {
    let same_attackers = game.combat.as_ref().is_some_and(|live| live.attackers == combat.attackers);
    if same_attackers && game.continuous_state_is_clean() {
        return Ok(std::borrow::Cow::Borrowed(game));
    }
    let mut query = game.clone();
    if !same_attackers {
        query.combat = Some(combat.clone());
        query.mark_continuous_state_dirty();
    }
    query.refresh_continuous_state()?;
    Ok(std::borrow::Cow::Owned(query))
}

fn declare_blockers_internal(
    game: &GameState,
    combat: &mut CombatState,
    declarations: Vec<(ObjectId, ObjectId)>,
    enforce_requirements: bool,
    requirement_player: Option<PlayerId>,
) -> Result<(), CombatError> {
    let query = blocking_query_state(game, combat).map_err(|error|
        CombatError::InvalidDeclaration(format!("continuous effects could not be refreshed: {error:?}")))?;
    let game = query.as_ref();
    // Blocks forced by a random pile division (Camouflage) replace the
    // declaration; blocking requirements don't choose them (CR 509.1c).
    let enforce_requirements =
        enforce_requirements && !game.blockers_declared_by_random_piles_this_turn();
    let all_effects = game.all_continuous_effects_arc();

    // Group blockers by attacker for menace validation
    let mut blockers_by_attacker: HashMap<ObjectId, Vec<ObjectId>> = HashMap::new();
    let mut attackers_by_blocker: HashMap<ObjectId, Vec<ObjectId>> = HashMap::new();
    let mut blocker_counts: HashMap<ObjectId, usize> = HashMap::new();

    // First pass: validate all blockers
    let mut declared_pairs: HashSet<(ObjectId, ObjectId)> = HashSet::new();
    for (blocker_id, attacker_id) in &declarations {
        // Validate blocker exists and is on battlefield
        let blocker = game
            .object(*blocker_id)
            .ok_or(CombatError::NotOnBattlefield(*blocker_id))?;

        // A creature blocks a given attacker at most once; repeating the pair
        // must not count as a second blocker for menace (CR 509.1b, 702.111b).
        if !declared_pairs.insert((*blocker_id, *attacker_id)) {
            return Err(CombatError::DuplicateBlocker(*blocker_id));
        }

        // Check for blockers declared against too many attackers.
        let max_attackers = max_attackers_this_blocker_can_block(game, *blocker_id, &all_effects);
        let entry = blocker_counts.entry(*blocker_id).or_insert(0);
        *entry += 1;
        if *entry > max_attackers {
            return Err(CombatError::DuplicateBlocker(*blocker_id));
        }

        if blocker.zone != Zone::Battlefield {
            return Err(CombatError::NotOnBattlefield(*blocker_id));
        }

        // Must be a creature
        if !game.object_has_card_type_with_effects(
            *blocker_id,
            crate::types::CardType::Creature,
            &all_effects,
        ) {
            return Err(CombatError::NotACreature(*blocker_id));
        }
        if game.object_has_card_type_with_effects(
            *blocker_id,
            crate::types::CardType::Battle,
            &all_effects,
        ) {
            return Err(CombatError::CreatureCannotBlock {
                blocker: *blocker_id,
                attacker: *attacker_id,
            });
        }

        // Must be untapped, unless it can block as though it were untapped
        // (CR 509.1a).
        if game.is_tapped(*blocker_id)
            && !blocker_ignores_tapping_against(game, *blocker_id, *attacker_id, &all_effects)
        {
            return Err(CombatError::CreatureTapped(*blocker_id));
        }

        // Validate attacker exists and is attacking
        if !is_attacking(combat, *attacker_id) {
            return Err(CombatError::AttackerNotFound(*attacker_id));
        }

        let attacker = game
            .object(*attacker_id)
            .ok_or(CombatError::NotOnBattlefield(*attacker_id))?;

        if !controller_can_block_in_combat(game, combat, *attacker_id, game.controller_of(blocker)) {
            return Err(CombatError::CreatureCannotBlock {
                blocker: *blocker_id,
                attacker: *attacker_id,
            });
        }

        // Check if blocker can legally block the attacker (evasion, protection, etc.)
        if !can_block(attacker, blocker, game) {
            return Err(CombatError::CreatureCannotBlock {
                blocker: *blocker_id,
                attacker: *attacker_id,
            });
        }

        // Check if blocker has "can't block" from abilities or effects
        if game.object_has_ability_with_effects(
            *blocker_id,
            &StaticAbility::cant_block(),
            &all_effects,
        ) || !game.can_block(*blocker_id)
        {
            return Err(CombatError::CreatureCannotBlock {
                blocker: *blocker_id,
                attacker: *attacker_id,
            });
        }

        // Check if attacker can't be blocked (from CantEffectTracker)
        if !game.can_be_blocked(*attacker_id) {
            return Err(CombatError::CreatureCannotBlock {
                blocker: *blocker_id,
                attacker: *attacker_id,
            });
        }

        blockers_by_attacker
            .entry(*attacker_id)
            .or_default()
            .push(*blocker_id);
        attackers_by_blocker
            .entry(*blocker_id)
            .or_default()
            .push(*attacker_id);
    }

    // CR 802.4b: a defending player's blocks are judged ignoring blocking
    // creatures controlled by other players (the declaration being validated
    // also carries earlier defenders' blocks so the combat state stays whole).
    // So "can't block alone" (CR 506.5) and "no more than N creatures can
    // block" count only this defending player's blockers.
    let own_blockers = blocker_counts
        .keys()
        .copied()
        .filter(|blocker| {
            requirement_player.is_none_or(|player| {
                game.object(*blocker)
                    .is_some_and(|object| game.controller_of(object) == player)
            })
        })
        .collect::<Vec<_>>();
    let mut groups = HashMap::<PlayerId, Vec<ObjectId>>::new();
    for &blocker in &own_blockers {
        if let Some(controller) = game.controller_of_id(blocker) {
            groups.entry(game.team_turn_representative(controller)).or_default().push(blocker);
        }
    }
    for group in groups.values() {
        for &blocker in group {
            let blocked_alone = group.len() == 1 && !game.can_block_alone(blocker);
            let violates_group_restriction = static_abilities_for_object(game, blocker, &all_effects)
                .iter().any(|ability| {
                    ability.can_block_with_blocking_group(game, blocker, group) == Some(false)
                });
            if blocked_alone || violates_group_restriction {
                return Err(CombatError::CreatureCannotBlock {
                    blocker,
                    attacker: attackers_by_blocker[&blocker][0],
                });
            }
        }
    }
    if !own_blockers.is_empty() {
        CombatLimits::from_battlefield(game).check_blocks(game, own_blockers.iter().copied())?;
    }
    // "[player] can't block with more than N creatures" (Mirri, Weatherlight
    // Duelist) caps that player's own blocking creatures (CR 509.1c).
    if !own_blockers.is_empty() {
        let mut by_controller = std::collections::HashMap::<PlayerId, usize>::new();
        for &blocker in &own_blockers {
            if let Some(object) = game.object(blocker) {
                *by_controller.entry(game.controller_of(object)).or_default() += 1;
            }
        }
        for (player, provided) in by_controller {
            if let Some(maximum) = game.max_blocking_creatures_for_player(player)
                && provided > maximum
            {
                return Err(CombatError::TooManyBlockingCreatures { maximum, provided });
            }
        }
    }

    // Second pass: validate minimum/maximum blockers.
    for (attacker_id, blocker_list) in &blockers_by_attacker {
        let attacker = game.object(*attacker_id).unwrap();
        let min_blockers = minimum_blockers_with_game(attacker, game);

        // If any blockers were assigned, must meet minimum
        if !blocker_list.is_empty() && blocker_list.len() < min_blockers {
            return Err(CombatError::NotEnoughBlockers {
                attacker: *attacker_id,
                required: min_blockers,
                provided: blocker_list.len(),
            });
        }

        if game.current_has_static_ability_id(
            *attacker_id, crate::static_abilities::StaticAbilityId::CantBeBlockedUnlessAllDefendingCreaturesBlock,
        ) && let Some(defender) = defending_player_for_attacker(game, combat, *attacker_id) {
            let view = crate::derived_view::DerivedGameView::new(game);
            let required = crate::rules::combat::defending_creatures_for_block_restriction(
                attacker, defender, &view,
            );
            let provided = required.iter().filter(|id| blocker_list.contains(id)).count();
            if provided < required.len() {
                return Err(CombatError::NotEnoughBlockers {
                    attacker: *attacker_id, required: required.len(), provided,
                });
            }
        }

        if let Some(max_blockers) = maximum_blockers(attacker, game)
            && blocker_list.len() > max_blockers
        {
            return Err(CombatError::TooManyBlockers {
                attacker: *attacker_id,
                maximum: max_blockers,
                provided: blocker_list.len(),
            });
        }
    }

    // CR 702.22h: band members become blocked after the declared blocks are legal.
    propagate_banding_blocks(combat, &mut blockers_by_attacker);

    if enforce_requirements {
        let requirements = blocking_requirements(game, combat, &all_effects, &blockers_by_attacker)
            .into_iter()
            .filter(|requirement| {
                requirement_player.is_none_or(|player| {
                    blocking_requirement_defending_player(game, combat, *requirement)
                        == Some(player)
                })
            })
            .collect::<Vec<_>>();
        let requirements_obeyed = blocking_requirement_score(
            combat,
            &requirements,
            &blockers_by_attacker,
            &attackers_by_blocker,
        );
        if block_declaration_obeying_more_requirements_exists(
            game,
            combat,
            &all_effects,
            &requirements,
            requirements_obeyed,
        ) {
            return Err(first_unsatisfied_block_requirement_error(
                game,
                combat,
                &all_effects,
                &requirements,
                &blockers_by_attacker,
                &attackers_by_blocker,
            ));
        }
    }

    // Third pass: apply declarations
    for (attacker_id, blocker_list) in blockers_by_attacker {
        if !blocker_list.is_empty() {
            combat.blocked_attackers.insert(attacker_id);
        }
        combat.blockers.insert(attacker_id, blocker_list);
    }

    Ok(())
}

/// How many attackers `blocker_id` may block at once (CR 509.1a): one, plus
/// each "can block an additional creature", or any number.
pub(crate) fn max_attackers_blocker_can_block(
    game: &GameState,
    blocker_id: ObjectId,
    effects: &[crate::continuous::ContinuousEffect],
) -> usize {
    max_attackers_this_blocker_can_block(game, blocker_id, effects)
}

fn max_attackers_this_blocker_can_block(
    game: &GameState,
    blocker_id: ObjectId,
    effects: &[crate::continuous::ContinuousEffect],
) -> usize {
    let abilities = static_abilities_for_object(game, blocker_id, effects);
    if abilities.iter().any(|ability| ability.id() == crate::static_abilities::StaticAbilityId::CanBlockAnyNumber) {
        // Capacity is unbounded by this rule; duplicate pairs, evasion, costs,
        // controller scope and global blocker restrictions are still checked.
        return usize::MAX;
    }
    let extra = abilities
        .iter()
        .filter_map(|ability| ability.additional_blockable_attackers_for_source(game, blocker_id))
        .fold(0usize, usize::saturating_add);
    // "It ... can block an additional creature this turn" (Act of Heroism)
    // from a resolved spell is an effect on that creature, not an ability it
    // gains, so a later "loses all abilities" (Overwhelming Splendor) leaves
    // it in place. Such grants are a subset of `abilities` unless removed, so
    // the larger count is the creature's capacity.
    let resolved_extra = effects
        .iter()
        .filter(|effect| {
            effect.originating_static_ability.is_none()
                && matches!(&effect.source_type,
                    crate::continuous::EffectSourceType::Resolution { locked_targets }
                        if locked_targets.contains(&blocker_id)
                            || matches!(effect.applies_to,
                                crate::continuous::EffectTarget::Specific(id) if id == blocker_id))
        })
        .filter_map(|effect| match &effect.modification {
            crate::continuous::Modification::AddAbility(ability) => {
                ability.additional_blockable_attackers_for_source(game, blocker_id)
            }
            _ => None,
        })
        .fold(0usize, usize::saturating_add);
    1usize.saturating_add(extra.max(resolved_extra))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BlockingRequirement<'a> {
    AttackerMustBeBlocked(ObjectId, bool),
    AttackerMustBeBlockedBy(ObjectId, &'a HashSet<ObjectId>),
    /// "must be blocked by two or more creatures if able" (Gorm the Great):
    /// obeyed only when at least this many creatures block the attacker.
    AttackerMustBeBlockedByAtLeast(ObjectId, usize),
    BlockerMustBlock(ObjectId),
    BlockerMustBlockAttacker {
        blocker: ObjectId,
        attacker: ObjectId,
    },
}

fn game_may_have_must_block_requirements(
    game: &GameState,
    effects: &[crate::continuous::ContinuousEffect],
) -> bool {
    use crate::static_abilities::StaticAbilityId;

    let raw_ability_can_require_or_grant_blocking = game.battlefield.iter().copied().any(|id| {
        game.object(id).is_some_and(|object| {
            object.abilities.iter().any(|ability| {
                let crate::ability::AbilityKind::Static(ability) = &ability.kind else {
                    return false;
                };
                matches!(
                    ability.id(),
                    StaticAbilityId::MustBlock
                        | StaticAbilityId::GrantAbility
                        | StaticAbilityId::AttachedAbilityGrant
                        | StaticAbilityId::GrantObjectAbilityForFilter
                )
            })
        })
    });

    !game.effect_store.cant_effects.must_block.is_empty()
        || raw_ability_can_require_or_grant_blocking
        || effects
            .iter()
            .any(|effect| effect.modification.layer() == crate::continuous::Layer::Ability)
}

fn blocking_requirements<'a>(
    game: &'a GameState,
    combat: &CombatState,
    effects: &[crate::continuous::ContinuousEffect],
    proposed: &HashMap<ObjectId,Vec<ObjectId>>,
) -> Vec<BlockingRequirement<'a>> {
    let mut requirements = Vec::new();
    let defending_players = combat
        .attackers
        .iter()
        .filter_map(|attacker| defending_player_for_attack_target(game, &attacker.target))
        .collect::<HashSet<_>>();

    for attacker in &combat.attackers {
        if let Some(groups) = game.effect_store.cant_effects.must_be_blocked_by.get(&attacker.creature) {
            requirements.extend(groups.iter().map(|group| BlockingRequirement::AttackerMustBeBlockedBy(attacker.creature, group)));
        }
        if game.must_be_blocked(attacker.creature) {
            // CR 509.1c: independent requirements each count.
            let count = game
                .effect_store
                .cant_effects
                .must_be_blocked_requirement_counts
                .get(&attacker.creature)
                .copied()
                .unwrap_or(1)
                .max(1);
            let exact = game.current_abilities(attacker.creature).into_iter().flatten()
                .filter_map(|ability| match &ability.kind {
                    crate::ability::AbilityKind::Static(value) => Some(value.clone()),
                    _ => None,
                }).collect::<Vec<_>>().windows(3)
                .filter(|group| crate::rules::combat::exactly_one_blocker_group(group)).count();
            requirements.extend((0..count).map(|i| {
                BlockingRequirement::AttackerMustBeBlocked(attacker.creature, (i as usize) < exact)
            }));
        }
        if let Some(minimums) = game
            .effect_store
            .cant_effects
            .must_be_blocked_by_at_least
            .get(&attacker.creature)
        {
            requirements.extend(minimums.iter().map(|&minimum| {
                BlockingRequirement::AttackerMustBeBlockedByAtLeast(attacker.creature, minimum)
            }));
        }
    }

    if game_may_have_must_block_requirements(game, effects) {
        for &blocker in &game.battlefield {
            let Some(object) = game.object(blocker) else {
                continue;
            };
            if defending_players.contains(&game.controller_of(object)) {
                let requirement_count = static_abilities_for_object(game, blocker, effects)
                    .iter()
                    .filter(|ability| {
                        ability.id() == crate::static_abilities::StaticAbilityId::MustBlock
                    })
                    .count()
                    + game.effect_store.cant_effects.must_block.get(&blocker).copied().unwrap_or(0);
                requirements.extend(std::iter::repeat_n(
                    BlockingRequirement::BlockerMustBlock(blocker),
                    requirement_count,
                ));
            }
        }
    }

    for (&blocker, attackers) in &game.effect_store.cant_effects.must_block_specific_attackers {
        for &attacker in attackers {
            if is_attacking(combat, attacker) {
                let count = game
                    .effect_store
                    .cant_effects
                    .must_block_specific_attacker_counts
                    .get(&(blocker, attacker))
                    .copied()
                    .unwrap_or(1)
                    .max(1);
                requirements.extend(std::iter::repeat_n(
                    BlockingRequirement::BlockerMustBlockAttacker { blocker, attacker },
                    count,
                ));
            }
        }
    }

    for (actors,members) in game.coordinated_combat_groups(){
        if !proposed.values().flatten().any(|blocker|actors.contains(blocker)){continue}
        for blocker in members {if game.object(blocker).is_some_and(|object|defending_players.contains(&game.controller_of(object))){requirements.push(BlockingRequirement::BlockerMustBlock(blocker));}}
    }
    requirements
}

fn propagated_block_maps(
    combat: &CombatState,
    blockers_by_attacker: &HashMap<ObjectId, Vec<ObjectId>>,
) -> (
    HashMap<ObjectId, Vec<ObjectId>>,
    HashMap<ObjectId, Vec<ObjectId>>,
) {
    let mut propagated = blockers_by_attacker.clone();
    propagate_banding_blocks(combat, &mut propagated);
    let mut attackers_by_blocker: HashMap<ObjectId, Vec<ObjectId>> = HashMap::new();
    for (&attacker, blockers) in &propagated {
        for &blocker in blockers {
            let attackers = attackers_by_blocker.entry(blocker).or_default();
            if !attackers.contains(&attacker) {
                attackers.push(attacker);
            }
        }
    }
    (propagated, attackers_by_blocker)
}

fn block_requirement_is_obeyed(
    requirement: BlockingRequirement,
    blockers_by_attacker: &HashMap<ObjectId, Vec<ObjectId>>,
    attackers_by_blocker: &HashMap<ObjectId, Vec<ObjectId>>,
) -> bool {
    match requirement {
        BlockingRequirement::AttackerMustBeBlockedBy(attacker, matching) => blockers_by_attacker
            .get(&attacker)
            .is_some_and(|blockers| blockers.iter().any(|id| matching.contains(id))),
        BlockingRequirement::AttackerMustBeBlocked(attacker, exact) => blockers_by_attacker
            .get(&attacker)
            .is_some_and(|blockers| if exact { blockers.len() == 1 } else { !blockers.is_empty() }),
        BlockingRequirement::AttackerMustBeBlockedByAtLeast(attacker, minimum) => {
            blockers_by_attacker
                .get(&attacker)
                .is_some_and(|blockers| blockers.len() >= minimum)
        }
        BlockingRequirement::BlockerMustBlock(blocker) => attackers_by_blocker
            .get(&blocker)
            .is_some_and(|attackers| !attackers.is_empty()),
        BlockingRequirement::BlockerMustBlockAttacker { blocker, attacker } => attackers_by_blocker
            .get(&blocker)
            .is_some_and(|attackers| attackers.contains(&attacker)),
    }
}

fn blocking_requirement_score(
    combat: &CombatState,
    requirements: &[BlockingRequirement],
    blockers_by_attacker: &HashMap<ObjectId, Vec<ObjectId>>,
    _attackers_by_blocker: &HashMap<ObjectId, Vec<ObjectId>>,
) -> usize {
    let (blockers_by_attacker, attackers_by_blocker) =
        propagated_block_maps(combat, blockers_by_attacker);
    requirements
        .iter()
        .filter(|&&requirement| {
            block_requirement_is_obeyed(requirement, &blockers_by_attacker, &attackers_by_blocker)
        })
        .count()
}

fn blocking_requirement_defending_player(
    game: &GameState,
    combat: &CombatState,
    requirement: BlockingRequirement,
) -> Option<PlayerId> {
    match requirement {
        BlockingRequirement::AttackerMustBeBlocked(attacker, _)
        | BlockingRequirement::AttackerMustBeBlockedBy(attacker, _)
        | BlockingRequirement::AttackerMustBeBlockedByAtLeast(attacker, _) => {
            defending_player_for_attacker(game, combat, attacker)
        }
        BlockingRequirement::BlockerMustBlock(blocker)
        | BlockingRequirement::BlockerMustBlockAttacker { blocker, .. } => game
            .object(blocker)
            .map(|object| game.controller_of(object)),
    }
}

fn legal_block_edge(
    game: &GameState,
    combat: &CombatState,
    effects: &[crate::continuous::ContinuousEffect],
    blocker_id: ObjectId,
    attacker_id: ObjectId,
) -> bool {
    let (Some(blocker), Some(attacker)) = (game.object(blocker_id), game.object(attacker_id))
    else {
        return false;
    };
    blocker.zone == Zone::Battlefield
        && attacker.zone == Zone::Battlefield
        && is_attacking(combat, attacker_id)
        && controller_can_block_in_combat(game, combat, attacker_id, game.controller_of(blocker))
        && game.object_has_card_type_with_effects(
            blocker_id,
            crate::types::CardType::Creature,
            effects,
        )
        && !game.object_has_card_type_with_effects(
            blocker_id,
            crate::types::CardType::Battle,
            effects,
        )
        && (!game.is_tapped(blocker_id)
            || blocker_ignores_tapping_against(game, blocker_id, attacker_id, effects))
        && !game.object_has_ability_with_effects(blocker_id, &StaticAbility::cant_block(), effects)
        && game.can_block_attacker(blocker_id, attacker_id)
        && game.can_be_blocked(attacker_id)
        && can_block(attacker, blocker, game)
}

fn attackers_share_band(combat: &CombatState, first: ObjectId, second: ObjectId) -> bool {
    first == second
        || combat
            .attacking_bands
            .iter()
            .any(|band| band.contains(&first) && band.contains(&second))
}

fn block_edge_can_obey_requirement(
    combat: &CombatState,
    edge: (ObjectId, ObjectId),
    requirement: BlockingRequirement,
) -> bool {
    let (blocker, attacker) = edge;
    match requirement {
        BlockingRequirement::AttackerMustBeBlockedBy(required_attacker, matching) => {
            matching.contains(&blocker) && attackers_share_band(combat, attacker, required_attacker)
        }
        BlockingRequirement::AttackerMustBeBlocked(required_attacker, _)
        | BlockingRequirement::AttackerMustBeBlockedByAtLeast(required_attacker, _) => {
            attackers_share_band(combat, attacker, required_attacker)
        }
        BlockingRequirement::BlockerMustBlock(required_blocker) => blocker == required_blocker,
        BlockingRequirement::BlockerMustBlockAttacker {
            blocker: required_blocker,
            attacker: required_attacker,
        } => {
            blocker == required_blocker && attackers_share_band(combat, attacker, required_attacker)
        }
    }
}

/// Static abilities on the battlefield that impose a blocking cost
/// (CR 509.1d), with their source and controller.
fn block_cost_abilities(
    game: &GameState,
    effects: &[crate::continuous::ContinuousEffect],
) -> Vec<(ObjectId, PlayerId, StaticAbility)> {
    let mut abilities = Vec::new();
    for &source in &game.battlefield {
        let Some(object) = game.object(source) else {
            continue;
        };
        let controller = game.controller_of(object);
        let statics = static_abilities_for_object(game, source, effects);
        abilities.extend(
            statics
                .into_iter()
                .filter(|ability| {
                    ability.id() == crate::static_abilities::StaticAbilityId::BlockCost
                        || ability.block_cost_model().is_some()
                })
                .map(|ability| (source, controller, ability)),
        );
    }
    abilities
}

fn block_declaration_obeying_more_requirements_exists(
    game: &GameState,
    combat: &CombatState,
    effects: &[crate::continuous::ContinuousEffect],
    requirements: &[BlockingRequirement],
    baseline: usize,
) -> bool {
    if baseline >= requirements.len() {
        return false;
    }

    let mut legal_edges = Vec::new();
    for &blocker in &game.battlefield {
        for attacker in &combat.attackers {
            let edge = (blocker, attacker.creature);
            if legal_block_edge(game, combat, effects, blocker, attacker.creature) {
                legal_edges.push(edge);
            }
        }
    }
    let requirement_relevant_attackers = legal_edges
        .iter()
        .filter(|&&edge| {
            requirements
                .iter()
                .any(|&requirement| block_edge_can_obey_requirement(combat, edge, requirement))
        })
        .map(|&(_, attacker)| attacker)
        .collect::<HashSet<_>>();
    let mut candidates = legal_edges
        .into_iter()
        .filter(|&(blocker, attacker)| {
            requirements.iter().any(|&requirement| {
                block_edge_can_obey_requirement(combat, (blocker, attacker), requirement)
            }) || requirement_relevant_attackers
                .iter()
                .any(|&relevant| attackers_share_band(combat, attacker, relevant))
        })
        .collect::<Vec<_>>();
    // CR 509.1c: a player is never required to pay a cost to block, so an
    // edge that would impose a blocking cost (CR 509.1d) can't be used to
    // show that more requirements could have been obeyed.
    if !candidates.is_empty() {
        let cost_abilities = block_cost_abilities(game, effects);
        if !cost_abilities.is_empty() {
            candidates.retain(|&(blocker, attacker)| {
                !cost_abilities.iter().any(|(source, controller, ability)| {
                    ability
                        .block_cost_for_declaration(game, *source, *controller, blocker, attacker)
                        .is_some_and(|cost| {
                            crate::static_abilities::combat_cost_requires_payment(&cost)
                        })
                })
            });
        }
    }
    candidates.sort_by_key(|&(blocker, attacker)| {
        let covered = requirements
            .iter()
            .filter(|&&requirement| {
                block_edge_can_obey_requirement(combat, (blocker, attacker), requirement)
            })
            .count();
        (std::cmp::Reverse(covered), blocker.0, attacker.0)
    });

    fn maps_for_declarations(
        declarations: &[(ObjectId, ObjectId)],
    ) -> (
        HashMap<ObjectId, Vec<ObjectId>>,
        HashMap<ObjectId, Vec<ObjectId>>,
    ) {
        let mut blockers_by_attacker: HashMap<ObjectId, Vec<ObjectId>> = HashMap::new();
        let mut attackers_by_blocker: HashMap<ObjectId, Vec<ObjectId>> = HashMap::new();
        for &(blocker, attacker) in declarations {
            blockers_by_attacker
                .entry(attacker)
                .or_default()
                .push(blocker);
            attackers_by_blocker
                .entry(blocker)
                .or_default()
                .push(attacker);
        }
        (blockers_by_attacker, attackers_by_blocker)
    }

    fn search(
        game: &GameState,
        combat: &CombatState,
        effects: &[crate::continuous::ContinuousEffect],
        requirements: &[BlockingRequirement],
        limits: &CombatLimits,
        candidates: &[(ObjectId, ObjectId)],
        index: usize,
        declarations: &mut Vec<(ObjectId, ObjectId)>,
        baseline: usize,
    ) -> bool {
        let (blockers_by_attacker, attackers_by_blocker) = maps_for_declarations(declarations);
        let score = blocking_requirement_score(
            combat,
            requirements,
            &blockers_by_attacker,
            &attackers_by_blocker,
        );
        if score > baseline {
            let mut candidate_combat = combat.clone();
            if declare_blockers_internal(
                game,
                &mut candidate_combat,
                declarations.clone(),
                false,
                None,
            )
            .is_ok()
            {
                return true;
            }
        }
        if index == candidates.len() {
            return false;
        }

        let (propagated_blockers, propagated_attackers) =
            propagated_block_maps(combat, &blockers_by_attacker);
        let optimistic_score = requirements
            .iter()
            .filter(|&&requirement| {
                block_requirement_is_obeyed(
                    requirement,
                    &propagated_blockers,
                    &propagated_attackers,
                ) || candidates[index..]
                    .iter()
                    .any(|&edge| block_edge_can_obey_requirement(combat, edge, requirement))
            })
            .count();
        if optimistic_score <= baseline {
            return false;
        }

        let (blocker, attacker) = candidates[index];
        let blocker_count = attackers_by_blocker.get(&blocker).map_or(0, Vec::len);
        let attacker_count = blockers_by_attacker.get(&attacker).map_or(0, Vec::len);
        let introduces_blocker = !attackers_by_blocker.contains_key(&blocker);
        let within_global_cap = !introduces_blocker || (
            limits.check_blocks(game, attackers_by_blocker.keys().copied().chain(std::iter::once(blocker))).is_ok()
            && game.controller_of_id(blocker).is_none_or(|controller| {
                game.max_blocking_creatures_for_player(controller).is_none_or(|maximum| {
                    attackers_by_blocker.keys().filter(|id| game.controller_of_id(**id) == Some(controller)).count() < maximum
                })
            })
        );
        let within_blocker_capacity =
            blocker_count < max_attackers_this_blocker_can_block(game, blocker, effects);
        let within_attacker_capacity = game
            .object(attacker)
            .and_then(|object| maximum_blockers(object, game))
            .is_none_or(|maximum| attacker_count < maximum);

        if within_global_cap && within_blocker_capacity && within_attacker_capacity {
            declarations.push((blocker, attacker));
            if search(
                game,
                combat,
                effects,
                requirements,
                limits,
                candidates,
                index + 1,
                declarations,
                baseline,
            ) {
                return true;
            }
            declarations.pop();
        }

        search(
            game,
            combat,
            effects,
            requirements,
            limits,
            candidates,
            index + 1,
            declarations,
            baseline,
        )
    }

    search(
        game,
        combat,
        effects,
        requirements,
        &CombatLimits::from_battlefield(game),
        &candidates,
        0,
        &mut Vec::new(),
        baseline,
    )
}

fn first_unsatisfied_block_requirement_error(
    game: &GameState,
    combat: &CombatState,
    effects: &[crate::continuous::ContinuousEffect],
    requirements: &[BlockingRequirement],
    blockers_by_attacker: &HashMap<ObjectId, Vec<ObjectId>>,
    _attackers_by_blocker: &HashMap<ObjectId, Vec<ObjectId>>,
) -> CombatError {
    let (blockers_by_attacker, attackers_by_blocker) =
        propagated_block_maps(combat, blockers_by_attacker);
    for &requirement in requirements {
        if block_requirement_is_obeyed(requirement, &blockers_by_attacker, &attackers_by_blocker) {
            continue;
        }
        match requirement {
            BlockingRequirement::AttackerMustBeBlocked(attacker, _)
            | BlockingRequirement::AttackerMustBeBlockedBy(attacker, _) => {
                let can_obey = game.battlefield.iter().copied().any(|blocker| {
                    if let BlockingRequirement::AttackerMustBeBlockedBy(_, matching) = requirement
                        && !matching.contains(&blocker) { return false; }
                    combat.attackers.iter().any(|candidate| {
                        attackers_share_band(combat, candidate.creature, attacker)
                            && legal_block_edge(game, combat, effects, blocker, candidate.creature)
                    })
                });
                if !can_obey {
                    continue;
                }
                let required = game
                    .object(attacker)
                    .map(|object| minimum_blockers_with_game(object, game))
                    .unwrap_or(1);
                return CombatError::NotEnoughBlockers {
                    attacker,
                    required,
                    provided: 0,
                };
            }
            BlockingRequirement::AttackerMustBeBlockedByAtLeast(attacker, minimum) => {
                let able = game
                    .battlefield
                    .iter()
                    .copied()
                    .filter(|&blocker| {
                        combat.attackers.iter().any(|candidate| {
                            attackers_share_band(combat, candidate.creature, attacker)
                                && legal_block_edge(
                                    game,
                                    combat,
                                    effects,
                                    blocker,
                                    candidate.creature,
                                )
                        })
                    })
                    .count();
                if able < minimum {
                    continue;
                }
                return CombatError::NotEnoughBlockers {
                    attacker,
                    required: minimum,
                    provided: blockers_by_attacker.get(&attacker).map_or(0, Vec::len),
                };
            }
            BlockingRequirement::BlockerMustBlockAttacker { blocker, attacker } => {
                let can_obey = combat.attackers.iter().any(|candidate| {
                    attackers_share_band(combat, candidate.creature, attacker)
                        && legal_block_edge(game, combat, effects, blocker, candidate.creature)
                });
                if !can_obey {
                    continue;
                }
                return CombatError::MustBlockRequirementNotMet { blocker, attacker };
            }
            BlockingRequirement::BlockerMustBlock(blocker) => {
                if let Some(attacker) = combat.attackers.iter().find_map(|attacker| {
                    legal_block_edge(game, combat, effects, blocker, attacker.creature)
                        .then_some(attacker.creature)
                }) {
                    return CombatError::MustBlockRequirementNotMet { blocker, attacker };
                }
            }
        }
    }
    unreachable!("a better blocking declaration requires an unsatisfied requirement")
}

/// Records an attacking band for the current combat.
///
/// This covers both forms in rule 702.22c: ordinary banding and a shared
/// "bands with other [quality]" quality.
pub fn set_attacking_band(
    game: &GameState,
    combat: &mut CombatState,
    members: Vec<ObjectId>,
) -> Result<(), CombatError> {
    if members.len() < 2 {
        return Ok(());
    }

    let mut deduped = Vec::new();
    for member in members {
        if !deduped.contains(&member) {
            deduped.push(member);
        }
    }

    for member in &deduped {
        if !is_attacking(combat, *member) {
            return Err(CombatError::NotInCombat(*member));
        }
        if combat
            .attacking_bands
            .iter()
            .any(|band| band.contains(member))
        {
            return Err(CombatError::DuplicateAttacker(*member));
        }
    }

    let banding_count = deduped
        .iter()
        .filter(|&&member| creature_has_banding(game, member))
        .count();
    let ordinary_band = banding_count > 0 && deduped.len().saturating_sub(banding_count) <= 1;
    if !ordinary_band && !group_shares_bands_with_other_quality(game, &deduped) {
        return Err(CombatError::CreatureCannotAttack(deduped[0]));
    }

    let Some(first_target) = get_attack_target(combat, deduped[0]).cloned() else {
        return Err(CombatError::NotInCombat(deduped[0]));
    };
    if deduped
        .iter()
        .skip(1)
        .any(|member| get_attack_target(combat, *member) != Some(&first_target))
    {
        return Err(CombatError::InvalidAttackTarget(first_target));
    }

    combat.attacking_bands.push(deduped);
    Ok(())
}

/// The tapped-blocker exception is scoped to the attacking object whose
/// structured permission is being read. It never changes the blocker's state.
pub(crate) fn blocker_ignores_tapping_against(
    game: &GameState, blocker: ObjectId, attacker: ObjectId,
    effects: &[crate::continuous::ContinuousEffect],
) -> bool {
    if game.object_has_ability_with_effects(blocker, &StaticAbility::can_block_as_though_untapped(), effects) {
        return true;
    }
    let Some(object) = game.object(blocker) else { return false; };
    let Some(controller) = game.controller_of_id(attacker) else { return false; };
    let context = FilterContext::new(controller).with_source(attacker).with_active_player(game.turn.active_player);
    static_abilities_for_object(game, attacker, effects).iter().any(|ability| {
        match ability.compiled_model().map(|model| &model.payload) {
            Some(ironsmith_core::StaticAbilityPayload::CanBeBlockedAsThoughBlockersWereUntapped(filter)) => filter.matches(object, &context, game),
            _ => false,
        }
    })
}

fn creature_has_banding(game: &GameState, creature: ObjectId) -> bool {
    let all_effects = game.all_continuous_effects_arc();
    static_abilities_for_object(game, creature, &all_effects)
        .iter()
        .any(|ability| ability.id() == crate::static_abilities::StaticAbilityId::Banding
            || ability.keyword_marker_mechanic() == Some(ironsmith_core::KeywordMarkerMechanic::CombatBandsAndDamageChoice))
}

fn bands_with_other_filter_matches_group(
    game: &GameState,
    source: ObjectId,
    filter: &crate::target::ObjectFilter,
    members: &[ObjectId],
) -> bool {
    let Some(controller) = game.controller_of_id(source) else {
        return false;
    };
    let context = FilterContext::new(controller)
        .with_source(source)
        .with_active_player(game.turn.active_player);
    members.iter().all(|member| {
        game.object(*member)
            .is_some_and(|object| filter.matches(object, &context, game))
    })
}

fn group_shares_bands_with_other_quality(game: &GameState, members: &[ObjectId]) -> bool {
    if members.len() < 2 {
        return false;
    }
    let all_effects = game.all_continuous_effects_arc();
    members.iter().any(|source| {
        static_abilities_for_object(game, *source, &all_effects)
            .iter()
            .filter_map(StaticAbility::bands_with_other_filter)
            .any(|filter| bands_with_other_filter_matches_group(game, *source, filter, members))
    })
}

// CR 702.22j-k requires a matching pair, not a matching entire group.
// Extra blockers/attackers of other qualities do not undo that permission.
fn group_contains_bands_with_other_pair(game: &GameState, members: &[ObjectId]) -> bool {
    let all_effects = game.all_continuous_effects_arc();
    members.iter().any(|source| {
        static_abilities_for_object(game, *source, &all_effects)
            .iter()
            .filter_map(StaticAbility::bands_with_other_filter)
            .any(|filter| {
                members.iter().any(|other| {
                    other != source
                        && bands_with_other_filter_matches_group(
                            game,
                            *source,
                            filter,
                            &[*source, *other],
                        )
                })
            })
    })
}

fn player_assigns_combat_damage_of_creatures_attacking_them(
    game: &GameState,
    player: PlayerId,
    attacker: ObjectId,
) -> bool {
    let all_effects = game.all_continuous_effects_arc();
    for &source_id in &game.battlefield {
        let Some(source) = game.object(source_id) else {
            continue;
        };
        if game.controller_of(source) != player
            || !game.object_is_within_range(player, attacker, Some(source_id))
        {
            continue;
        }
        for ability in static_abilities_for_object(game, source_id, &all_effects) {
            if ability.id()
                == crate::static_abilities::StaticAbilityId::YouAssignCombatDamageOfCreaturesAttackingYou
            {
                return true;
            }
        }
    }
    false
}

/// Return the player who chooses a combat-damage division for `source`.
///
/// Rules 702.22j-k reverse the normal chooser when the recipients include a
/// creature with banding, or a qualifying pair for "bands with other."
pub fn combat_damage_assignment_player(
    game: &GameState,
    combat: &CombatState,
    source: ObjectId,
) -> Option<PlayerId> {
    if is_attacking(combat, source) {
        if let Some(AttackTarget::Player(defender)) = get_attack_target(combat, source)
            && player_assigns_combat_damage_of_creatures_attacking_them(game, *defender, source)
        {
            return Some(*defender);
        }
        let blockers = combat.blockers.get(&source).cloned().unwrap_or_default();
        if blockers
            .iter()
            .any(|blocker| creature_has_banding(game, *blocker))
            || group_contains_bands_with_other_pair(game, &blockers)
        {
            return defending_player_for_attacker(game, combat, source);
        }
        return game.controller_of_id(source);
    }

    let attackers = combat
        .blockers
        .iter()
        .filter_map(|(attacker, blockers)| blockers.contains(&source).then_some(*attacker))
        .collect::<Vec<_>>();
    if attackers.is_empty() {
        return None;
    }
    if attackers
        .iter()
        .any(|attacker| creature_has_banding(game, *attacker))
        || group_contains_bands_with_other_pair(game, &attackers)
    {
        return Some(game.turn.active_player);
    }
    game.controller_of_id(source)
}

fn propagate_banding_blocks(
    combat: &CombatState,
    blockers_by_attacker: &mut HashMap<ObjectId, Vec<ObjectId>>,
) {
    for band in &combat.attacking_bands {
        let mut shared_blockers = Vec::new();
        for attacker in band {
            if let Some(blockers) = blockers_by_attacker.get(attacker) {
                for blocker in blockers {
                    if !shared_blockers.contains(blocker) {
                        shared_blockers.push(*blocker);
                    }
                }
            }
        }
        if shared_blockers.is_empty() {
            continue;
        }
        for attacker in band {
            let blockers = blockers_by_attacker.entry(*attacker).or_default();
            for blocker in &shared_blockers {
                if !blockers.contains(blocker) {
                    blockers.push(*blocker);
                }
            }
        }
    }
}

/// Sets the damage assignment order for an attacker's blockers.
///
/// When an attacker is blocked by multiple creatures, the attacking player
/// chooses the order in which to assign damage.
///
/// # Arguments
/// * `combat` - The combat state to update
/// * `attacker` - The attacking creature
/// * `blocker_order` - The ordered list of blockers
///
/// # Returns
/// * `Ok(())` if the order is valid
/// * `Err(CombatError)` if the order is invalid
pub fn set_damage_assignment_order(
    combat: &mut CombatState,
    attacker: ObjectId,
    blocker_order: Vec<ObjectId>,
) -> Result<(), CombatError> {
    // Check that attacker is in combat
    if !is_attacking(combat, attacker) {
        return Err(CombatError::NotInCombat(attacker));
    }

    // Get the assigned blockers
    let assigned_blockers = combat
        .blockers
        .get(&attacker)
        .ok_or(CombatError::AttackerNotFound(attacker))?;

    // Verify that blocker_order contains exactly the same blockers
    let mut expected: Vec<ObjectId> = assigned_blockers.clone();
    let mut provided: Vec<ObjectId> = blocker_order.clone();
    expected.sort_by_key(|id| id.0);
    provided.sort_by_key(|id| id.0);

    if expected != provided {
        return Err(CombatError::InvalidBlockerOrder {
            attacker,
            expected_blockers: assigned_blockers.clone(),
            provided_blockers: blocker_order,
        });
    }

    // Set the damage assignment order
    combat
        .damage_assignment_order
        .insert(attacker, blocker_order);

    Ok(())
}

/// Returns true if the creature is attacking.
pub fn is_attacking(combat: &CombatState, creature: ObjectId) -> bool {
    combat
        .attackers
        .iter()
        .any(|info| info.creature == creature)
}

/// Returns true if the creature is blocking.
pub fn is_blocking(combat: &CombatState, creature: ObjectId) -> bool {
    combat.retained_blockers.contains(&creature)
        || combat
            .blockers
            .values()
            .any(|blockers| blockers.contains(&creature))
}

/// Live "attacking alone" counts the entire combined attack (CR 506.5, 805.10b).
pub fn is_attacking_alone(game: &crate::game_state::GameState, creature: ObjectId) -> bool {
    game.combat_lanes()
        .any(|combat| matches!(combat.attackers.as_slice(), [only] if only.creature == creature))
}

pub fn is_blocking_alone(game: &crate::game_state::GameState, creature: ObjectId) -> bool {
    game.combat_lanes().any(|combat| {
        is_blocking(combat, creature)
            && combat
                .blocking_creatures()
                .all(|blocker| blocker == creature)
    })
}

/// An attacker becomes either blocked or unblocked when blockers are declared.
/// A previously blocked attacker stays blocked even if all its blockers leave.
pub(crate) fn blocked_status(combat: &CombatState, creature: ObjectId) -> Option<bool> {
    if !is_attacking(combat, creature) {
        return None;
    }
    if is_blocked(combat, creature) {
        Some(true)
    } else {
        combat.block_declaration_complete.then_some(false)
    }
}

/// Returns the blockers assigned to an attacker.
pub fn get_blockers(combat: &CombatState, attacker: ObjectId) -> &[ObjectId] {
    combat
        .blockers
        .get(&attacker)
        .map(|v| v.as_slice())
        .unwrap_or(&[])
}

/// Returns the attacker that a blocker is blocking, if any.
///
/// When the blocker blocks several attackers, the lowest attacker id is
/// returned so the answer doesn't depend on hash-map iteration order.
pub fn get_blocked_attacker(combat: &CombatState, blocker: ObjectId) -> Option<ObjectId> {
    combat
        .blockers
        .iter()
        .filter(|(_, blockers)| blockers.contains(&blocker))
        .map(|(attacker_id, _)| *attacker_id)
        .min()
}

/// Blocked status lasts until the attacker leaves combat, even with no blockers left.
pub fn is_blocked(combat: &CombatState, attacker: ObjectId) -> bool {
    combat.blocked_attackers.contains(&attacker)
        || combat
            .blockers
            .get(&attacker)
            .is_some_and(|blockers| !blockers.is_empty())
}

/// Returns true if the attacker is unblocked (no blockers assigned and is attacking).
pub fn is_unblocked(combat: &CombatState, attacker: ObjectId) -> bool {
    combat.block_declaration_complete && is_attacking(combat, attacker) && !is_blocked(combat, attacker)
}

/// Returns the attack target for a creature, if it is attacking.
pub fn get_attack_target(combat: &CombatState, attacker: ObjectId) -> Option<&AttackTarget> {
    combat
        .attackers
        .iter()
        .find(|info| info.creature == attacker)
        .map(|info| &info.target)
}

/// Returns all attackers targeting a specific player.
pub fn attackers_targeting_player(combat: &CombatState, player: PlayerId) -> Vec<ObjectId> {
    combat
        .attackers
        .iter()
        .filter(|info| matches!(&info.target, AttackTarget::Player(p) if *p == player))
        .map(|info| info.creature)
        .collect()
}

/// Returns all attackers targeting a specific planeswalker.
pub fn attackers_targeting_planeswalker(
    combat: &CombatState,
    planeswalker: ObjectId,
) -> Vec<ObjectId> {
    combat
        .attackers
        .iter()
        .filter(
            |info| matches!(&info.target, AttackTarget::Planeswalker(pw) if *pw == planeswalker),
        )
        .map(|info| info.creature)
        .collect()
}

/// Returns the damage assignment order for an attacker, or the default blocker order.
pub fn get_damage_assignment_order(combat: &CombatState, attacker: ObjectId) -> Vec<ObjectId> {
    combat
        .damage_assignment_order
        .get(&attacker)
        .cloned()
        .unwrap_or_else(|| get_blockers(combat, attacker).to_vec())
}

/// Return the defending player associated with an attack target.
pub fn defending_player_for_attack_target(
    game: &GameState,
    target: &AttackTarget,
) -> Option<PlayerId> {
    match target {
        AttackTarget::Player(player) => Some(*player),
        AttackTarget::Planeswalker(planeswalker) => game.controller_of_id(*planeswalker),
        AttackTarget::Battle(battle) => game.battle_protector(*battle),
        AttackTarget::Nothing {
            defending_player, ..
        } => *defending_player,
    }
}

/// Return the defending player for an attack event's target. An attacker
/// that's attacking nothing keeps the defending player it had when declared
/// (CR 506.4c, 508.5), looked up from the current combat.
pub fn defending_player_for_attack_event(
    game: &GameState,
    target: crate::triggers::AttackEventTarget,
    attacker: ObjectId,
) -> Option<PlayerId> {
    use crate::triggers::AttackEventTarget;
    match target {
        AttackEventTarget::Player(player) => Some(player),
        AttackEventTarget::Planeswalker(planeswalker) => game.controller_of_id(planeswalker),
        AttackEventTarget::Battle(battle) => game.battle_protector(battle),
        AttackEventTarget::Nothing => game
            .current_attack_target_across_lanes(attacker)
            .and_then(|target| defending_player_for_attack_target(game, target)),
    }
}

/// Returns all attackers targeting a specific battle.
pub fn attackers_targeting_battle(combat: &CombatState, battle: ObjectId) -> Vec<ObjectId> {
    combat
        .attackers
        .iter()
        .filter(|info| matches!(&info.target, AttackTarget::Battle(id) if *id == battle))
        .map(|info| info.creature)
        .collect()
}

/// CR 802.4a and 805.10d. A blocker may defend a teammate in a shared team turn.
pub(crate) fn controller_can_block_in_combat(
    game: &GameState,
    combat: &CombatState,
    attacker: ObjectId,
    controller: PlayerId,
) -> bool {
    defending_player_for_attacker(game, combat, attacker).is_some_and(|defender| {
        defender == controller
            || (game.shared_team_turns_enabled() && game.are_teammates(defender, controller))
    })
}

/// Return the defending player associated with an attacking creature.
pub fn defending_player_for_attacker(
    game: &GameState,
    combat: &CombatState,
    attacker: ObjectId,
) -> Option<PlayerId> {
    defending_player_for_attack_target(game, get_attack_target(combat, attacker)?)
}

/// Returns all players being attacked (defending players).
///
/// In a 2-player game, this is typically just the opponent.
/// In multiplayer, creatures can attack different players.
pub fn defending_players(combat: &CombatState) -> Vec<PlayerId> {
    let mut players: Vec<PlayerId> = combat
        .attackers
        .iter()
        .filter_map(|info| {
            if let AttackTarget::Player(p) = &info.target {
                Some(*p)
            } else {
                None
            }
        })
        .collect();
    players.sort();
    players.dedup();
    players
}

/// Checks if a player is being attacked (is a defending player).
pub fn is_defending_player(combat: &CombatState, player: PlayerId) -> bool {
    combat
        .attackers
        .iter()
        .any(|info| matches!(&info.target, AttackTarget::Player(p) if *p == player))
}

/// Checks if a player is the attacking player (controls attacking creatures).
///
/// Note: In a typical 2-player game, the attacking player is the active player.
/// This function checks if any attacking creature is controlled by the given player.
pub fn is_attacking_player(combat: &CombatState, player: PlayerId, game: &GameState) -> bool {
    combat.attackers.iter().any(|info| {
        game.object(info.creature)
            .is_some_and(|obj| game.controller_of(obj) == player)
    })
}

/// Returns the attacking player (the player who controls attacking creatures).
///
/// Returns None if there are no attackers.
pub fn get_attacking_player(combat: &CombatState, game: &GameState) -> Option<PlayerId> {
    combat
        .attackers
        .first()
        .and_then(|info| game.object(info.creature))
        .map(|obj| game.controller_of(obj))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ability::Ability;
    use crate::card::{CardBuilder, PowerToughness, PtValue};
    use crate::ids::CardId;
    use crate::mana::ManaSymbol;
    use crate::object::CounterType;
    use crate::static_abilities::{CantAttackUnlessConditionSpec, StaticAbility};
    use crate::types::{CardType, Subtype};
    use crate::zone::Zone;

    fn creature_card(name: &str, power: i32, toughness: i32) -> crate::card::Card {
        CardBuilder::new(CardId::new(), name)
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::new(
                PtValue::Fixed(power),
                PtValue::Fixed(toughness),
            ))
            .build()
    }

    fn land_card(name: &str, subtype: Option<Subtype>) -> crate::card::Card {
        let mut builder = CardBuilder::new(CardId::new(), name).card_types(vec![CardType::Land]);
        if let Some(subtype) = subtype {
            builder = builder.subtypes(vec![subtype]);
        }
        builder.build()
    }

    fn enchantment_card(name: &str) -> crate::card::Card {
        CardBuilder::new(CardId::new(), name)
            .card_types(vec![CardType::Enchantment])
            .build()
    }

    #[test]
    fn zero_blocker_declaration_marks_unblocked_only_after_the_declaration() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0); let bob = PlayerId::from_index(1);
        let attacker = game.create_object_from_card(&creature_card("Boundary attacker", 2, 2), alice, Zone::Battlefield);
        game.remove_summoning_sickness(attacker);
        let mut combat = CombatState::default();
        declare_attackers(&mut game, &mut combat, vec![(attacker, AttackTarget::Player(bob))]).unwrap();
        assert!(!is_unblocked(&combat, attacker));
        declare_blockers(&game, &mut combat, vec![]).unwrap();
        assert!(is_unblocked(&combat, attacker));
        end_combat(&mut combat); game.untap(attacker);
        declare_attackers(&mut game, &mut combat, vec![(attacker, AttackTarget::Player(bob))]).unwrap();
        assert!(!is_unblocked(&combat, attacker), "an extra combat does not inherit the preceding declaration boundary");
    }

    #[test]
    fn filtered_block_requirement_conflicts_use_maximum_satisfiable_count() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let first = game.create_object_from_card(&creature_card("First", 2, 2), alice, Zone::Battlefield);
        let second = game.create_object_from_card(&creature_card("Second", 2, 2), alice, Zone::Battlefield);
        let blocker = game.create_object_from_card(&creature_card("Matching", 2, 2), bob, Zone::Battlefield);
        game.remove_summoning_sickness(first);
        game.remove_summoning_sickness(second);
        let mut combat = CombatState::default();
        declare_attackers(&mut game, &mut combat, vec![(first, AttackTarget::Player(bob)), (second, AttackTarget::Player(bob))]).unwrap();
        for attacker in [first, second] {
            game.effect_store.cant_effects.must_be_blocked_by.insert(attacker, vec![HashSet::from([blocker])]);
        }
        assert!(declare_blockers(&game, &mut combat.clone(), vec![]).is_err());
        // One blocker cannot satisfy both requirements. Either maximum is legal.
        declare_blockers(&game, &mut combat.clone(), vec![(blocker, first)]).unwrap();
        declare_blockers(&game, &mut combat.clone(), vec![(blocker, second)]).unwrap();
    }

    #[test]
    fn filtered_block_requirement_needs_one_matching_legal_blocker() {
        use crate::effect::{Restriction, RestrictionExt};
        use crate::target::ObjectFilter;
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let attacker = game.create_object_from_card(&creature_card("Attacker", 2, 2), alice, Zone::Battlefield);
        let other = game.create_object_from_card(&creature_card("Other", 2, 2), bob, Zone::Battlefield);
        let elf = CardBuilder::new(CardId::new(), "Matching blocker")
            .card_types(vec![CardType::Creature]).subtypes(vec![Subtype::Elf])
            .power_toughness(PowerToughness::new(PtValue::Fixed(2), PtValue::Fixed(2))).build();
        let first = game.create_object_from_card(&elf, bob, Zone::Battlefield);
        let second = game.create_object_from_card(&elf, bob, Zone::Battlefield);
        game.remove_summoning_sickness(attacker);
        let mut combat = CombatState::default();
        declare_attackers(&mut game, &mut combat, vec![(attacker, AttackTarget::Player(bob))]).unwrap();
        let mut tracker = crate::game_state::CantEffectTracker::default();
        Restriction::MustBeBlockedBy {
            attacker: ObjectFilter::source(),
            blockers: ObjectFilter::default().with_subtype(Subtype::Elf),
        }.apply(&mut game, &mut tracker, alice, Some(attacker), None);
        assert_eq!(tracker.must_be_blocked_by[&attacker][0], HashSet::from([first, second]));
        *game.effect_store.cant_effects = tracker;
        assert!(declare_blockers(&game, &mut combat.clone(), vec![]).is_err());
        assert!(declare_blockers(&game, &mut combat.clone(), vec![(other, attacker)]).is_err());
        // Either matching creature suffices; the requirement is not a lure.
        for matching in [first, second] {
            declare_blockers(&game, &mut combat.clone(), vec![(matching, attacker)]).unwrap();
        }
        declare_blockers(&game, &mut combat.clone(), vec![(first, attacker), (other, attacker)]).unwrap();
        game.tap(first);
        game.tap(second);
        // An impossible requirement does not prohibit another legal block.
        declare_blockers(&game, &mut combat.clone(), vec![]).unwrap();
        declare_blockers(&game, &mut combat.clone(), vec![(other, attacker)]).unwrap();
    }

    #[test]
    fn declare_blockers_enforces_must_be_blocked_if_able() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let attacker = creature_card("Must Be Blocked", 2, 2);
        let blocker = creature_card("Available Blocker", 2, 2);
        let attacker_id = game.create_object_from_card(&attacker, alice, Zone::Battlefield);
        let blocker_id = game.create_object_from_card(&blocker, bob, Zone::Battlefield);
        game.remove_summoning_sickness(attacker_id);

        let mut combat = CombatState::default();
        declare_attackers(
            &mut game,
            &mut combat,
            vec![(attacker_id, AttackTarget::Player(bob))],
        )
        .expect("attacker should be declared");

        // Declaration refreshes derived restrictions; install this blocker-phase fixture afterward.
        game.effect_store
            .cant_effects
            .must_be_blocked
            .insert(attacker_id);

        let missing_block = declare_blockers(&game, &mut combat.clone(), Vec::new());
        assert_eq!(
            missing_block,
            Err(CombatError::NotEnoughBlockers {
                attacker: attacker_id,
                required: 1,
                provided: 0,
            })
        );

        declare_blockers(&game, &mut combat, vec![(blocker_id, attacker_id)])
            .expect("blocking the required attacker should satisfy the requirement");
    }

    #[test]
    fn declare_blockers_ignores_must_be_blocked_when_no_blocker_can_block() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let attacker = creature_card("Must Be Blocked", 2, 2);
        let tapped_blocker = creature_card("Tapped Blocker", 2, 2);
        let attacker_id = game.create_object_from_card(&attacker, alice, Zone::Battlefield);
        let blocker_id = game.create_object_from_card(&tapped_blocker, bob, Zone::Battlefield);
        game.tap(blocker_id);
        game.remove_summoning_sickness(attacker_id);
        game.effect_store
            .cant_effects
            .must_be_blocked
            .insert(attacker_id);

        let mut combat = CombatState::default();
        declare_attackers(
            &mut game,
            &mut combat,
            vec![(attacker_id, AttackTarget::Player(bob))],
        )
        .expect("attacker should be declared");

        declare_blockers(&game, &mut combat, Vec::new())
            .expect("no block should be required when no creature can block");
    }

    #[test]
    fn conflicting_must_be_blocked_requirements_use_the_maximum_satisfiable_count() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let first = game.create_object_from_card(
            &creature_card("First Required Block", 2, 2),
            alice,
            Zone::Battlefield,
        );
        let second = game.create_object_from_card(
            &creature_card("Second Required Block", 2, 2),
            alice,
            Zone::Battlefield,
        );
        let blocker = game.create_object_from_card(
            &creature_card("Only Blocker", 2, 2),
            bob,
            Zone::Battlefield,
        );
        game.remove_summoning_sickness(first);
        game.remove_summoning_sickness(second);
        game.effect_store.cant_effects.must_be_blocked.insert(first);
        game.effect_store
            .cant_effects
            .must_be_blocked
            .insert(second);

        let mut combat = CombatState::default();
        declare_attackers(
            &mut game,
            &mut combat,
            vec![
                (first, AttackTarget::Player(bob)),
                (second, AttackTarget::Player(bob)),
            ],
        )
        .expect("both attackers should be declared");

        declare_blockers(&game, &mut combat, vec![(blocker, first)]).expect(
            "one blocker may obey either one of two mutually exclusive blocking requirements",
        );
    }

    #[test]
    fn conflicting_specific_must_block_requirements_respect_blocker_capacity() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let first = game.create_object_from_card(
            &creature_card("First Forced Target", 2, 2),
            alice,
            Zone::Battlefield,
        );
        let second = game.create_object_from_card(
            &creature_card("Second Forced Target", 2, 2),
            alice,
            Zone::Battlefield,
        );
        let blocker = game.create_object_from_card(
            &creature_card("One-Capacity Blocker", 2, 2),
            bob,
            Zone::Battlefield,
        );
        game.remove_summoning_sickness(first);
        game.remove_summoning_sickness(second);
        game.effect_store
            .cant_effects
            .must_block_specific_attackers
            .entry(blocker)
            .or_default()
            .extend([first, second]);

        let mut combat = CombatState::default();
        declare_attackers(
            &mut game,
            &mut combat,
            vec![
                (first, AttackTarget::Player(bob)),
                (second, AttackTarget::Player(bob)),
            ],
        )
        .expect("both attackers should be declared");

        declare_blockers(&game, &mut combat, vec![(blocker, first)]).expect(
            "a one-capacity blocker may obey either one of two conflicting specific requirements",
        );
    }

    #[test]
    fn must_block_can_require_an_optional_second_blocker_for_menace() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let attacker = game.create_object_from_card(
            &creature_card("Menacing Attacker", 2, 2),
            alice,
            Zone::Battlefield,
        );
        game.object_mut(attacker)
            .expect("attacker exists")
            .abilities_mut()
            .push(Ability::static_ability(StaticAbility::menace()));
        let required_blocker = game.create_object_from_card(
            &creature_card("Required Blocker", 2, 2),
            bob,
            Zone::Battlefield,
        );
        game.object_mut(required_blocker)
            .expect("blocker exists")
            .abilities_mut()
            .push(Ability::static_ability(StaticAbility::must_block()));
        let optional_blocker = game.create_object_from_card(
            &creature_card("Optional Blocker", 2, 2),
            bob,
            Zone::Battlefield,
        );
        game.remove_summoning_sickness(attacker);
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");

        let mut combat = CombatState::default();
        declare_attackers(
            &mut game,
            &mut combat,
            vec![(attacker, AttackTarget::Player(bob))],
        )
        .expect("attacker should be declared");

        assert!(
            declare_blockers(&game, &mut combat.clone(), Vec::new()).is_err(),
            "the must-block requirement can be obeyed by also declaring the optional blocker"
        );
        declare_blockers(
            &game,
            &mut combat,
            vec![(required_blocker, attacker), (optional_blocker, attacker)],
        )
        .expect("both blockers satisfy menace and the maximum blocking requirement count");
    }

    #[test]
    fn blocker_optimizer_counts_multiple_requirements_on_one_creature() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let attacker = game.create_object_from_card(
            &creature_card("Attacker", 2, 2),
            alice,
            Zone::Battlefield,
        );
        let two_requirements = game.create_object_from_card(
            &creature_card("Twice Required Blocker", 2, 2),
            bob,
            Zone::Battlefield,
        );
        let one_requirement = game.create_object_from_card(
            &creature_card("Once Required Blocker", 2, 2),
            bob,
            Zone::Battlefield,
        );
        for _ in 0..2 {
            game.object_mut(two_requirements)
                .expect("blocker exists")
                .abilities_mut()
                .push(Ability::static_ability(StaticAbility::must_block()));
        }
        game.object_mut(one_requirement)
            .expect("blocker exists")
            .abilities_mut()
            .push(Ability::static_ability(StaticAbility::must_block()));
        let limiter = game.create_object_from_card(
            &enchantment_card("One Blocker Limit"),
            bob,
            Zone::Battlefield,
        );
        game.object_mut(limiter)
            .expect("limiter exists")
            .abilities_mut()
            .push(Ability::static_ability(
                StaticAbility::max_blockers_each_combat(1),
            ));
        game.remove_summoning_sickness(attacker);
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");

        let mut combat = CombatState::default();
        declare_attackers(
            &mut game,
            &mut combat,
            vec![(attacker, AttackTarget::Player(bob))],
        )
        .expect("attacker should be declared");

        assert!(
            declare_blockers(
                &game,
                &mut combat.clone(),
                vec![(one_requirement, attacker)]
            )
            .is_err(),
            "one obeyed requirement is illegal when two can be obeyed"
        );
        declare_blockers(&game, &mut combat, vec![(two_requirements, attacker)])
            .expect("the blocker obeying two requirements should be the legal blocker");
    }

    #[test]
    fn empty_blocker_declaration_skips_global_blocker_limit_scan() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let creature = creature_card("Large Board Creature", 2, 2);
        let ids = (0..64)
            .map(|_| game.create_object_from_card(&creature, alice, Zone::Battlefield))
            .collect::<Vec<_>>();
        game.effect_store
            .continuous_effects
            .add_effect(crate::continuous::ContinuousEffect::new(
                ids[0],
                alice,
                crate::continuous::EffectTarget::AllCreatures,
                crate::continuous::Modification::ModifyPowerToughness {
                    power: 1,
                    toughness: 1,
                },
            ));
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");
        let before = game.work_counters();
        let mut combat = CombatState {
            attackers: vec![AttackerInfo {
                creature: ids[0],
                target: AttackTarget::Player(bob),
            }],
            ..CombatState::default()
        };

        declare_blockers(&game, &mut combat, Vec::new())
            .expect("an empty blocker declaration is always within an upper limit");

        let after = game.work_counters();
        assert_eq!(
            after.characteristics_full_recomputes, before.characteristics_full_recomputes,
            "zero blockers should not derive every battlefield object's abilities"
        );
        assert_eq!(
            after.dependency_sorts, before.dependency_sorts,
            "zero blockers should not run per-object dependency sorting"
        );
    }

    #[test]
    fn declare_attackers_rejects_at_least_two_other_creatures_attack_requirement() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let restricted = creature_card("Gang Source", 2, 2);
        let buddy_one = creature_card("Buddy One", 2, 2);
        let buddy_two = creature_card("Buddy Two", 2, 2);

        let restricted_id = game.create_object_from_card(&restricted, alice, Zone::Battlefield);
        let buddy_one_id = game.create_object_from_card(&buddy_one, alice, Zone::Battlefield);
        let buddy_two_id = game.create_object_from_card(&buddy_two, alice, Zone::Battlefield);
        game.object_mut(restricted_id)
            .expect("restricted creature should exist")
            .abilities_mut().push(Ability::static_ability(
                StaticAbility::cant_attack_unless_condition(
                    CantAttackUnlessConditionSpec::AttackingGroupCondition(
                        crate::static_abilities::AttackingGroupAttackCondition::AtLeastNOtherCreaturesAttack(
                            2,
                        ),
                    ),
                    "Can't attack unless at least two other creatures attack",
                ),
            ));

        game.remove_summoning_sickness(restricted_id);
        game.remove_summoning_sickness(buddy_one_id);
        game.remove_summoning_sickness(buddy_two_id);

        let mut combat = CombatState::default();
        let invalid = declare_attackers(
            &mut game,
            &mut combat,
            vec![
                (restricted_id, AttackTarget::Player(bob)),
                (buddy_one_id, AttackTarget::Player(bob)),
            ],
        );
        assert_eq!(
            invalid,
            Err(CombatError::CreatureCannotAttack(restricted_id))
        );

        let valid = declare_attackers(
            &mut game,
            &mut CombatState::default(),
            vec![
                (restricted_id, AttackTarget::Player(bob)),
                (buddy_one_id, AttackTarget::Player(bob)),
                (buddy_two_id, AttackTarget::Player(bob)),
            ],
        );
        assert!(valid.is_ok(), "expected valid three-creature attack");
    }

    #[test]
    fn declare_attackers_requires_and_pays_sacrifice_land_attack_cost() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let attacker = creature_card("Exalted Dragon Variant", 5, 5);
        let attacker_id = game.create_object_from_card(&attacker, alice, Zone::Battlefield);
        game.object_mut(attacker_id)
            .expect("attacker should exist")
            .abilities_mut()
            .push(Ability::static_ability(
                StaticAbility::cant_attack_unless_condition(
                    CantAttackUnlessConditionSpec::AttackCost(
                        crate::static_abilities::AttackCostCondition::SacrificePermanents {
                            filter: crate::filter::ObjectFilter::land(),
                            count: 1,
                        },
                    ),
                    "Can't attack unless you sacrifice a land",
                ),
            ));
        game.remove_summoning_sickness(attacker_id);

        let without_land = declare_attackers(
            &mut game,
            &mut CombatState::default(),
            vec![(attacker_id, AttackTarget::Player(bob))],
        );
        assert_eq!(
            without_land,
            Err(CombatError::CreatureCannotAttack(attacker_id))
        );

        let land = land_card("Forest", Some(Subtype::Forest));
        let _land_id = game.create_object_from_card(&land, alice, Zone::Battlefield);
        let with_land = declare_attackers(
            &mut game,
            &mut CombatState::default(),
            vec![(attacker_id, AttackTarget::Player(bob))],
        );
        assert!(
            with_land.is_ok(),
            "expected attack to succeed after paying cost"
        );
        let graveyard_count = game
            .player(alice)
            .expect("attacking player should exist")
            .graveyard
            .len();
        assert_eq!(
            graveyard_count, 1,
            "expected one land sacrificed as attack cost"
        );
    }

    #[test]
    fn declare_attackers_requires_and_pays_return_enchantment_attack_cost() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let attacker = creature_card("Floodtide Serpent Variant", 4, 4);
        let attacker_id = game.create_object_from_card(&attacker, alice, Zone::Battlefield);
        game.object_mut(attacker_id)
            .expect("attacker should exist")
            .abilities_mut().push(Ability::static_ability(
                StaticAbility::cant_attack_unless_condition(
                    CantAttackUnlessConditionSpec::AttackCost(
                        crate::static_abilities::AttackCostCondition::ReturnPermanentsToOwnersHand {
                            filter: crate::filter::ObjectFilter::enchantment(),
                            count: 1,
                        },
                    ),
                    "Can't attack unless you return an enchantment you control to its owner's hand",
                ),
            ));
        game.remove_summoning_sickness(attacker_id);

        let without_enchantment = declare_attackers(
            &mut game,
            &mut CombatState::default(),
            vec![(attacker_id, AttackTarget::Player(bob))],
        );
        assert_eq!(
            without_enchantment,
            Err(CombatError::CreatureCannotAttack(attacker_id))
        );

        let enchantment = enchantment_card("Seal of Return");
        let _enchantment_id = game.create_object_from_card(&enchantment, alice, Zone::Battlefield);
        let with_enchantment = declare_attackers(
            &mut game,
            &mut CombatState::default(),
            vec![(attacker_id, AttackTarget::Player(bob))],
        );
        assert!(
            with_enchantment.is_ok(),
            "expected attack to succeed after returning enchantment"
        );
        let hand_count = game
            .player(alice)
            .expect("attacking player should exist")
            .hand
            .len();
        assert_eq!(
            hand_count, 1,
            "expected returned enchantment to be in attacker's hand"
        );
    }

    #[test]
    fn declare_attackers_requires_generic_mana_for_plus_one_plus_one_counter_attack_cost() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let attacker = creature_card("Phyrexian Marauder Variant", 0, 0);
        let attacker_id = game.create_object_from_card(&attacker, alice, Zone::Battlefield);
        {
            let attacker_obj = game
                .object_mut(attacker_id)
                .expect("attacker should exist on battlefield");
            attacker_obj.add_counters(CounterType::PlusOnePlusOne, 2);
            attacker_obj.abilities_mut().push(Ability::static_ability(
                StaticAbility::cant_attack_unless_condition(
                    CantAttackUnlessConditionSpec::AttackCost(
                        crate::static_abilities::AttackCostCondition::PayGenericPerSourceCounter {
                            counter_type: CounterType::PlusOnePlusOne,
                            amount_per_counter: 1,
                        },
                    ),
                    "Can't attack unless you pay {1} for each +1/+1 counter on it",
                ),
            ));
        }
        game.remove_summoning_sickness(attacker_id);

        let without_mana = declare_attackers(
            &mut game,
            &mut CombatState::default(),
            vec![(attacker_id, AttackTarget::Player(bob))],
        );
        assert!(matches!(without_mana,
            Err(CombatError::InvalidDeclaration(message))
                if message.contains("Cannot pay required attack cost of {2}")
        ));

        game.player_mut(alice)
            .expect("attacking player should exist")
            .mana_pool
            .add(ManaSymbol::Colorless, 2);
        let with_mana = declare_attackers(
            &mut game,
            &mut CombatState::default(),
            vec![(attacker_id, AttackTarget::Player(bob))],
        );
        assert!(
            with_mana.is_ok(),
            "expected attack to succeed after paying per-counter mana"
        );
        let remaining = game
            .player(alice)
            .expect("attacking player should exist")
            .mana_pool
            .total();
        assert_eq!(remaining, 0, "expected mana attack cost to be paid");
    }

    #[test]
    fn declare_attackers_enforces_crawlspace_style_cap_against_its_controller() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let crawlspace_like = enchantment_card("Crawlspace");
        let crawlspace_id = game.create_object_from_card(&crawlspace_like, bob, Zone::Battlefield);
        game.object_mut(crawlspace_id)
            .expect("crawlspace object should exist")
            .abilities_mut()
            .push(Ability::static_ability(
                StaticAbility::max_attackers_can_attack_you_each_combat(2),
            ));

        let attacker_one = game.create_object_from_card(
            &creature_card("Attacker One", 2, 2),
            alice,
            Zone::Battlefield,
        );
        let attacker_two = game.create_object_from_card(
            &creature_card("Attacker Two", 2, 2),
            alice,
            Zone::Battlefield,
        );
        let attacker_three = game.create_object_from_card(
            &creature_card("Attacker Three", 2, 2),
            alice,
            Zone::Battlefield,
        );
        game.remove_summoning_sickness(attacker_one);
        game.remove_summoning_sickness(attacker_two);
        game.remove_summoning_sickness(attacker_three);

        let result = declare_attackers(
            &mut game,
            &mut CombatState::default(),
            vec![
                (attacker_one, AttackTarget::Player(bob)),
                (attacker_two, AttackTarget::Player(bob)),
                (attacker_three, AttackTarget::Player(bob)),
            ],
        );
        assert_eq!(
            result,
            Err(CombatError::TooManyAttackers {
                maximum: 2,
                provided: 3,
            })
        );
    }

    #[test]
    fn declare_attackers_crawlspace_style_cap_does_not_limit_other_defenders() {
        let mut game = GameState::new(
            vec!["Alice".to_string(), "Bob".to_string(), "Cara".to_string()],
            20,
        );
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let cara = PlayerId::from_index(2);

        let crawlspace_like = enchantment_card("Crawlspace");
        let crawlspace_id = game.create_object_from_card(&crawlspace_like, bob, Zone::Battlefield);
        game.object_mut(crawlspace_id)
            .expect("crawlspace object should exist")
            .abilities_mut()
            .push(Ability::static_ability(
                StaticAbility::max_attackers_can_attack_you_each_combat(2),
            ));

        let attacker_one = game.create_object_from_card(
            &creature_card("Attacker One", 2, 2),
            alice,
            Zone::Battlefield,
        );
        let attacker_two = game.create_object_from_card(
            &creature_card("Attacker Two", 2, 2),
            alice,
            Zone::Battlefield,
        );
        let attacker_three = game.create_object_from_card(
            &creature_card("Attacker Three", 2, 2),
            alice,
            Zone::Battlefield,
        );
        game.remove_summoning_sickness(attacker_one);
        game.remove_summoning_sickness(attacker_two);
        game.remove_summoning_sickness(attacker_three);

        let result = declare_attackers(
            &mut game,
            &mut CombatState::default(),
            vec![
                (attacker_one, AttackTarget::Player(cara)),
                (attacker_two, AttackTarget::Player(cara)),
                (attacker_three, AttackTarget::Player(cara)),
            ],
        );
        assert!(
            result.is_ok(),
            "expected three attackers against another defender to be legal"
        );
    }

    #[test]
    fn attacking_band_allows_one_nonbanding_creature() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let bander =
            game.create_object_from_card(&creature_card("Bander", 2, 2), alice, Zone::Battlefield);
        let companion = game.create_object_from_card(
            &creature_card("Companion", 2, 2),
            alice,
            Zone::Battlefield,
        );
        game.object_mut(bander)
            .unwrap()
            .abilities_mut()
            .push(Ability::static_ability(StaticAbility::banding()));
        let mut combat = CombatState {
            attackers: vec![
                AttackerInfo {
                    creature: bander,
                    target: AttackTarget::Player(bob),
                },
                AttackerInfo {
                    creature: companion,
                    target: AttackTarget::Player(bob),
                },
            ],
            ..Default::default()
        };

        set_attacking_band(&game, &mut combat, vec![bander, companion]).unwrap();
        assert_eq!(combat.attacking_bands, vec![vec![bander, companion]]);
    }

    #[test]
    fn bands_with_other_quality_can_form_an_attacking_band() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let leader = game.create_object_from_card(
            &creature_card("Pack Leader", 2, 2),
            alice,
            Zone::Battlefield,
        );
        let ally = game.create_object_from_card(
            &creature_card("Pack Ally", 2, 2),
            alice,
            Zone::Battlefield,
        );
        game.object_mut(leader)
            .unwrap()
            .abilities_mut()
            .push(Ability::static_ability(StaticAbility::bands_with_other(
                crate::target::ObjectFilter::creature(),
                "bands with other creatures",
            )));
        let mut combat = CombatState {
            attackers: vec![
                AttackerInfo {
                    creature: leader,
                    target: AttackTarget::Player(bob),
                },
                AttackerInfo {
                    creature: ally,
                    target: AttackTarget::Player(bob),
                },
            ],
            ..Default::default()
        };

        set_attacking_band(&game, &mut combat, vec![leader, ally]).unwrap();
        assert_eq!(combat.attacking_bands, vec![vec![leader, ally]]);
    }

    #[test]
    fn losing_banding_also_removes_bands_with_other() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let leader = game.create_object_from_card(
            &creature_card("Pack Leader", 2, 2),
            alice,
            Zone::Battlefield,
        );
        let ally = game.create_object_from_card(
            &creature_card("Pack Ally", 2, 2),
            alice,
            Zone::Battlefield,
        );
        game.object_mut(leader)
            .unwrap()
            .abilities_mut()
            .push(Ability::static_ability(StaticAbility::bands_with_other(
                crate::target::ObjectFilter::creature(),
                "bands with other creatures",
            )));
        let remover = game.create_object_from_card(
            &enchantment_card("Banding Remover"),
            bob,
            Zone::Battlefield,
        );
        game.object_mut(remover)
            .unwrap()
            .abilities_mut()
            .push(Ability::static_ability(StaticAbility::remove_ability(
                crate::target::ObjectFilter::specific(leader),
                StaticAbility::banding(),
            )));
        game.refresh_continuous_state().expect("test continuous state refresh succeeds");
        let mut combat = CombatState {
            attackers: vec![
                AttackerInfo {
                    creature: leader,
                    target: AttackTarget::Player(bob),
                },
                AttackerInfo {
                    creature: ally,
                    target: AttackTarget::Player(bob),
                },
            ],
            ..Default::default()
        };

        assert!(set_attacking_band(&game, &mut combat, vec![leader, ally]).is_err());
    }

    #[test]
    fn blocking_one_member_blocks_the_entire_attacking_band() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let bander =
            game.create_object_from_card(&creature_card("Bander", 2, 2), alice, Zone::Battlefield);
        let companion = game.create_object_from_card(
            &creature_card("Companion", 2, 2),
            alice,
            Zone::Battlefield,
        );
        let blocker =
            game.create_object_from_card(&creature_card("Blocker", 2, 2), bob, Zone::Battlefield);
        game.object_mut(bander)
            .unwrap()
            .abilities_mut()
            .push(Ability::static_ability(StaticAbility::banding()));
        game.remove_summoning_sickness(bander);
        game.remove_summoning_sickness(companion);
        let mut combat = CombatState::default();
        declare_attackers(
            &mut game,
            &mut combat,
            vec![
                (bander, AttackTarget::Player(bob)),
                (companion, AttackTarget::Player(bob)),
            ],
        )
        .unwrap();
        set_attacking_band(&game, &mut combat, vec![bander, companion]).unwrap();

        declare_blockers(&game, &mut combat, vec![(blocker, bander)]).unwrap();
        assert_eq!(combat.blockers.get(&bander), Some(&vec![blocker]));
        assert_eq!(combat.blockers.get(&companion), Some(&vec![blocker]));
    }

    #[test]
    fn banding_reverses_combat_damage_assignment_choosers() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let attacker = game.create_object_from_card(
            &creature_card("Attacking Bander", 3, 3),
            alice,
            Zone::Battlefield,
        );
        let blocker = game.create_object_from_card(
            &creature_card("Blocking Bander", 3, 3),
            bob,
            Zone::Battlefield,
        );
        for creature in [attacker, blocker] {
            game.object_mut(creature)
                .unwrap()
                .abilities_mut()
                .push(Ability::static_ability(StaticAbility::banding()));
        }
        let combat = CombatState {
            attackers: vec![AttackerInfo {
                creature: attacker,
                target: AttackTarget::Player(bob),
            }],
            blockers: std::collections::BTreeMap::from([(attacker, vec![blocker])]),
            ..Default::default()
        };

        assert_eq!(
            combat_damage_assignment_player(&game, &combat, attacker),
            Some(bob)
        );
        assert_eq!(
            combat_damage_assignment_player(&game, &combat, blocker),
            Some(alice)
        );
        game.combat = Some(combat);
        assert!(
            game.set_combat_damage_assignment_for_player(alice, attacker, blocker, 3)
                .is_err()
        );
        game.set_combat_damage_assignment_for_player(bob, attacker, blocker, 3)
            .expect("the defending player chooses the banded assignment");
    }

    #[test]
    fn bands_with_other_pair_reverses_attacker_damage_assignment_chooser() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let attacker = game.create_object_from_card(
            &creature_card("Attacker", 4, 4),
            alice,
            Zone::Battlefield,
        );
        let first = game.create_object_from_card(
            &creature_card("First Blocker", 2, 2),
            bob,
            Zone::Battlefield,
        );
        let second = game.create_object_from_card(
            &creature_card("Second Blocker", 2, 2),
            bob,
            Zone::Battlefield,
        );
        game.object_mut(first)
            .unwrap()
            .abilities_mut()
            .push(Ability::static_ability(StaticAbility::bands_with_other(
                crate::target::ObjectFilter::creature(),
                "bands with other creatures",
            )));
        let combat = CombatState {
            attackers: vec![AttackerInfo {
                creature: attacker,
                target: AttackTarget::Player(bob),
            }],
            blockers: std::collections::BTreeMap::from([(attacker, vec![first, second])]),
            ..Default::default()
        };

        assert_eq!(
            combat_damage_assignment_player(&game, &combat, attacker),
            Some(bob)
        );
    }

    fn siege_card(name: &str) -> crate::card::Card {
        CardBuilder::new(CardId::new(), name)
            .card_types(vec![CardType::Battle])
            .subtypes(vec![Subtype::Siege])
            .defense(3)
            .build()
    }

    #[test]
    fn siege_can_be_attacked_by_its_controller_but_not_its_protector() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let siege = game.create_object_from_card(&siege_card("Siege"), alice, Zone::Battlefield);
        assert_eq!(game.battle_protector(siege), Some(bob));

        let alice_attacker = game.create_object_from_card(
            &creature_card("Alice Attacker", 2, 2),
            alice,
            Zone::Battlefield,
        );
        game.remove_summoning_sickness(alice_attacker);
        let mut combat = CombatState::default();
        declare_attackers(
            &mut game,
            &mut combat,
            vec![(alice_attacker, AttackTarget::Battle(siege))],
        )
        .expect("the Siege controller may attack the protected battle");

        let bob_attacker = game.create_object_from_card(
            &creature_card("Bob Attacker", 2, 2),
            bob,
            Zone::Battlefield,
        );
        game.remove_summoning_sickness(bob_attacker);
        game.turn.active_player = bob;
        let mut bob_combat = CombatState::default();
        assert!(
            declare_attackers(
                &mut game,
                &mut bob_combat,
                vec![(bob_attacker, AttackTarget::Battle(siege))],
            )
            .is_err(),
            "a battle's protector cannot attack it"
        );
    }

    #[test]
    fn only_the_battle_protector_may_block_for_it() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into(), "Charlie".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let charlie = PlayerId::from_index(2);
        let siege = game.create_object_from_card(&siege_card("Siege"), alice, Zone::Battlefield);
        let attacker = game.create_object_from_card(
            &creature_card("Attacker", 2, 2),
            alice,
            Zone::Battlefield,
        );
        let protector_blocker = game.create_object_from_card(
            &creature_card("Protector Blocker", 2, 2),
            bob,
            Zone::Battlefield,
        );
        let outsider_blocker = game.create_object_from_card(
            &creature_card("Outsider Blocker", 2, 2),
            charlie,
            Zone::Battlefield,
        );
        game.remove_summoning_sickness(attacker);
        let mut combat = CombatState::default();
        declare_attackers(
            &mut game,
            &mut combat,
            vec![(attacker, AttackTarget::Battle(siege))],
        )
        .expect("battle attack");

        assert!(
            declare_blockers(
                &game,
                &mut combat.clone(),
                vec![(outsider_blocker, attacker)],
            )
            .is_err()
        );
        declare_blockers(&game, &mut combat, vec![(protector_blocker, attacker)])
            .expect("the protector may block for the battle");
    }

    #[test]
    fn creature_battles_can_neither_attack_nor_block() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let battle_creature = CardBuilder::new(CardId::new(), "Battle Creature")
            .card_types(vec![CardType::Battle, CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .defense(3)
            .build();
        let object = game.create_object_from_card(&battle_creature, alice, Zone::Battlefield);
        game.remove_summoning_sickness(object);
        let mut combat = CombatState::default();
        assert!(
            declare_attackers(
                &mut game,
                &mut combat,
                vec![(object, AttackTarget::Player(bob))],
            )
            .is_err()
        );
    }
}
