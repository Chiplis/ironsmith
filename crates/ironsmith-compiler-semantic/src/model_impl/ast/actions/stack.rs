//! The stack actions of `SubjectVerbActionAst`.

use super::*;
use ironsmith_compiler_ast::TagRef;

#[derive(Clone, PartialEq, TagKeyWalk)]
pub enum StackActionAst {
    CopySpell {
        target: TargetAst,
        /// Authored kind of a stack-object back-reference. Tagged targets
        /// retain identity but not whether the source text named a spell,
        /// ability, or their union.
        target_reference_kind: Option<crate::filter::StackObjectKind>,
        /// The authored target back-reference was the pronoun `it`.
        ///
        /// This survives reference resolution independently of the semantic
        /// target tag so compiled text can reproduce the original pronoun.
        target_reference_pronoun: bool,
        /// Copy every matching stack object instead of choosing one match.
        ///
        /// This is intentionally part of the typed action rather than inferred
        /// from the target filter: `copy target spell` and `copy all spells`
        /// may otherwise lower to the same `ObjectFilter` and lose the printed
        /// set quantifier before runtime execution.
        all_matches: bool,
        count: Value,
        count_surface: Option<ironsmith_core::effect::CopyCountSurface>,
        player: PlayerAst,
        may_choose_new_targets: bool,
        choose_new_target_singular: bool,
        removed_supertypes: Vec<crate::types::Supertype>,
        /// Colors set by an explicit copy exception, such as
        /// "except that the copy is red."
        set_colors: Option<crate::color::ColorSet>,
        /// Card types added by an explicit copy exception, such as
        /// "except the copy is an artifact in addition to its other types."
        added_card_types: Vec<CardType>,
        /// Subtypes added by an explicit copy exception while retaining the
        /// copied spell's other types.
        added_subtypes: Vec<Subtype>,
        /// Base power and toughness set by an explicit copy exception.
        set_base_power_toughness: Option<(i32, i32)>,
    },
    CopySpellForEachTarget {
        target: TargetAst,
        object_filter: Option<ObjectFilter>,
        player_filter: Option<PlayerFilter>,
        player: PlayerAst,
        exclude_current_targets: bool,
        removed_supertypes: Vec<crate::types::Supertype>,
        /// Authored kind of the copied stack-object reference ("that
        /// ability", "that spell or ability").
        target_reference_kind: Option<crate::filter::StackObjectKind>,
    },
    ScaleXValue {
        target: TargetAst,
        multiplier: u32,
        /// "have the value of X become 5" (Glava, Five-Advents Mage): the X
        /// value is replaced by this number instead of being multiplied.
        set_to: Option<u32>,
    },
    CastTagged {
        tag: TagRef,
        player: PlayerAst,
        allow_land: bool,
        as_copy: bool,
        copy_cast_reminder_surface: bool,
        copy_instruction_surface: Option<ironsmith_core::effect::CopyInstructionSurface>,
        without_paying_mana_cost: bool,
        additional_mana_cost: Option<ManaCost>,
        cost_reduction: Option<ManaCost>,
        mana_spend_mode: ironsmith_core::value_model::ManaSpendMode,
        alternative_payment: Option<ironsmith_core::CastTaggedAlternativePayment>,
        alternative_cost: Option<ironsmith_core::TotalCost<crate::model::CompilerCost>>,
        /// "While doing so, the player can activate mana abilities only if
        /// they're from lands that player controls ..." (Word of Command).
        caster_land_mana_abilities_only: bool,
        /// "If the chosen card is cast as a spell, you control the player
        /// while that spell is resolving." (CR 722).
        control_caster_while_spell_resolves: bool,
        /// "you may cast it from your graveyard" (Oskar, Rubbish Reclaimer):
        /// the cast happens only while the card is still in that zone.
        required_zone: Option<crate::zone::Zone>,
        /// CR 601.3e: the proposed spell must have these characteristics.
        required_spell: Option<ObjectFilter>,
    },
    RetargetStackObject {
        target: TargetAst,
        mode: RetargetModeAst,
        require_change: bool,
        /// Preserve authored "the copies" independently of the copied
        /// stack-object tag and the per-event copy count.
        copy_reference_plural: bool,
        /// "choose a new target for ...": singular authored noun.
        singular_new_target: bool,
        /// "The new target must be a player." (Rebound, Silver Wyvern).
        new_target_restriction: Option<ironsmith_core::NewTargetRestriction>,
    },
    Counter {
        target: TargetAst,
        /// Counter destination and its durable, exact-exile-object free price
        /// have one owner; neither is a separately rebound tagged follow-up.
        exile_permission: Option<ironsmith_core::CounterExilePermission>,
    },
    CounterUnlessPays {
        target: TargetAst,
        cost: ironsmith_core::TotalCost<crate::model::CompilerCost>,
        /// The payer was authored as "that player" rather than "its
        /// controller"; the payer is the countered spell's controller either
        /// way.
        payer_that_player_surface: bool,
        /// The countered object was authored as "that spell" rather than
        /// "it". Presentation only.
        countered_that_spell_surface: bool,
    },
    ReduceNextSpellCostThisTurn {
        filter: ObjectFilter,
        reduction: ManaCost,
        starts_during_next_turn: bool,
    },
    /// "The next <filter> spell you cast this turn can be cast without paying
    /// its mana cost."
    FreeCastNextSpellThisTurn {
        filter: ObjectFilter,
        /// "Rather than pay the mana cost of the next spell you cast this
        /// turn, you may pay life equal to that spell's mana value."
        /// (Marshland Bloodcaster): the alternative cost is that life.
        pay_life_equal_to_mana_value: bool,
    },
    ReduceMatchingSpellCostThisTurn {
        filter: ObjectFilter,
        reduction: Value,
        duration: Until,
        next_only: bool,
        /// "... cost {N} more to cast": `reduction` is an increase instead.
        increase: bool,
    },
}
