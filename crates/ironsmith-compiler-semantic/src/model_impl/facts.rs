use std::ops::{Deref, DerefMut};

use crate::effect::EffectId;
use crate::filter::{ObjectFilter, PlayerFilter};
use crate::tag::TagKey;
use crate::zone::Zone;

use super::ast::PredicateAst;
use super::reference_state::{ReferenceEnv, SnapshotBindings};

#[derive(Debug, Clone)]
pub enum MetadataLine {
    ManaCost(String),
    TypeLine(String),
    ColorIndicator(String),
    FirstPrintedSet(String),
    AttractionLights(String),
    PowerToughness(String),
    Loyalty(String),
    Defense(String),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LineSemanticFacts {
    /// Parsed source-level ability-group names, not inferred from runtime text.
    pub ability_designations: Vec<String>,
    /// A complete instruction about this ability on the stack (CR 603.1a).
    pub ability_cant_be_countered: bool,
    /// Exact standalone parenthesized CR 305.6 reminder, recognized from the
    /// authored token stream. Its types must agree with the card metadata.
    /// This supplies no printed ability; current types own intrinsic mana.
    pub intrinsic_basic_land_mana_reminder: Option<Vec<crate::types::Subtype>>,
    /// Extracted before reminder text is removed from authored rules tokens.
    pub station_creature_threshold: Option<i32>,
    pub supported_sneak_form: bool,
    /// "Create a Black Lotus token. (It's a {0} artifact with "...")": the
    /// named token's characteristics come only from the reminder after its
    /// creating instruction, so none of them is authored by the instruction.
    pub named_token_definition_reminder: bool,
    /// "When this Aura enters attached to a <type>, ... that <type>": the
    /// preprocess read the host anaphor as the Aura's attached object; this
    /// is the authored host card type.
    pub enters_attached_host_trigger: Option<crate::types::CardType>,
    /// The official keyword ability this line prints ("Equip {2}",
    /// "Cumulative upkeep {1}", "Max speed — …"). Every ability the line
    /// lowers to carries it as identity.
    pub keyword_identity: Option<&'static str>,
    /// The ticket cost (CR 107.17a) of a sticker-sheet row, read from its
    /// "{TK}{TK} —" prefix; the row's body is this line's text. The line's
    /// abilities are the row's sticker (CR 123.7), not the sheet's own.
    pub sticker_ticket_cost: Option<u32>,
    /// The self-noun a sticker row's body names the permanent it is put on
    /// with ("this creature gets +4/+0", "this permanent"); a sticker sheet
    /// has no card type of its own to supply it.
    pub sticker_self_noun: Option<String>,
    /// "It gains this card's other abilities." (Symbiote Spider-Man): the
    /// preprocess quoted the card's other printed abilities into this line's
    /// grant; the authored grant named them by reference.
    pub source_card_other_abilities_grant: bool,
    pub static_ability: StaticLineSemanticFacts,
    pub statement: StatementLineSemanticFacts,
    pub triggered_ability: TriggeredLineSemanticFacts,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct StatementLineSemanticFacts {
    pub instead_followup: InsteadFollowupFacts,
    pub trailing_instead_if_predicate: Option<Box<PredicateAst>>,
    pub replacement_surfaces: Vec<StatementReplacementSurfaceKind>,
    pub as_enters_effect_program: Option<AsEntersEffectProgramFacts>,
    pub as_transforms_effect_program: Option<AsTransformsEffectProgramFacts>,
    /// A contextual replacement merged from a separate authored line.
    pub replacement_starts_new_source_line: bool,
    pub presentation_label: Option<crate::ability::PresentationLabel>,
    pub creature_type_choice_buff: bool,
    pub leading_condition_intro: Option<StatementConditionIntro>,
    pub repeatable_instant_timing_payment_until_end_of_turn: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AsEntersEffectProgramFacts {
    pub subject: String,
    pub also_turns_face_up: bool,
    pub turns_face_up_only: bool,
    pub uses_enters_with_counter_surface: bool,
    /// The program contains an entry-counter follow-up referring to `it` or
    /// the explicit noun used for the enclosing source.
    /// This distinguishes the entering source from an object selected by an
    /// earlier optional cost in the same replacement program.
    pub source_reference_enters_with_counter_surface: bool,
    /// Authored as "If this <permanent> would enter, instead <program>, then
    /// put this <permanent> onto the battlefield" (a self entry replacement,
    /// CR 614.1c) and normalized to the "As this <permanent> enters" form.
    pub entry_instead_surface: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AsTransformsEffectProgramFacts {
    pub subject: String,
    pub destination: String,
}

impl StatementLineSemanticFacts {
    pub fn has_replacement_surface(&self, expected: StatementReplacementSurfaceKind) -> bool {
        self.replacement_surfaces.contains(&expected)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InsteadFollowupFacts {
    pub semantics: crate::cards::builders::InsteadSemantics,
    pub conditional_intro: bool,
    pub leading_instead_surface: bool,
    /// The replacement repeats "until end of turn" before "instead".
    pub repeated_duration_surface: bool,
    /// A damage replacement explicitly refers to the earlier mixed set of
    /// permanent and player recipients, rather than just its object subset.
    pub previous_mixed_damage_recipients: bool,
}

impl Default for InsteadFollowupFacts {
    fn default() -> Self {
        Self {
            semantics: crate::cards::builders::InsteadSemantics::NonReplacement,
            conditional_intro: false,
            leading_instead_surface: false,
            repeated_duration_surface: false,
            previous_mixed_damage_recipients: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatementConditionIntro {
    If,
    Unless,
    AsLongAs,
    ForAsLongAs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatementReplacementSurfaceKind {
    BargainedReturnToBattlefield,
    KickedCountOverride,
    KickedMultiZoneToBattlefield,
    ClashWinTopOfLibrary,
    MorbidSearchToBattlefield,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StaticLineSemanticFacts {
    pub leading_as_long_as_your_turn: bool,
    pub explicit_functional_zones: Option<Vec<Zone>>,
    pub references_this_ability_cost: bool,
    pub this_spell_cost: Option<ThisSpellCostFacts>,
    pub presentation_label: Option<crate::ability::PresentationLabel>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThisSpellCostFacts {
    pub reduction_cap: Option<i32>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TriggeredLineSemanticFacts {
    pub champion: Option<ironsmith_core::resolution_model::ChampionRole>,
    pub compiler_ability: Option<Box<super::CompilerTriggeredAbilityAst>>,
    pub intro_surface: Option<super::ast::TriggerIntroSurfaceAst>,
    pub presentation_label: Option<crate::ability::PresentationLabel>,
    pub functional_zones: TriggerFunctionalZoneFacts,
    pub becomes_tapped_during_your_turn: bool,
    pub frequency: TriggerFrequencyFacts,
    pub leading_unless_surface: bool,
    /// "This ability triggers only if C": the line's intervening condition
    /// gates only the trigger event and is not rechecked on resolution.
    pub intervening_if_checked_only_on_trigger: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TriggerFunctionalZoneFacts {
    pub excluded_zones: Vec<Zone>,
    pub explicit_zone: Option<Zone>,
    /// CR 113.6b: "if this is in the command zone or on the battlefield"
    /// (eminence) makes the ability function in both zones.
    pub explicit_zone_or_battlefield: bool,
    pub returns_self_from_graveyard: bool,
    pub discards_this_card: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TriggerFrequencyFacts {
    pub first_time_each_or_this_turn: bool,
    pub first_time_during_each_of_your_turns: bool,
    /// "for the first time during each of their turns": the triggering
    /// player's own turn (Valgavoth, Harrower of Souls).
    pub first_time_during_each_of_their_turns: bool,
    pub becomes_crewed: bool,
    pub do_this_limit_each_turn: Option<u32>,
    pub max_triggers_per_object: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct LineInfo {
    pub line_index: usize,
    pub display_line_index: usize,
    pub provenance: Option<crate::model::provenance::ProvenanceId>,
}

#[derive(Debug, Clone, Default)]
pub struct IdGenContext {
    pub next_effect_id: u32,
    pub next_tag_id: u32,
}

#[derive(Debug, Clone, Default)]
pub struct LoweringFrame {
    /// Concrete ordinary card-name choice producer; never an arbitrary object alias.
    /// Exported and joined independently of general object/pronoun references.
    pub last_card_name_choice_tag: Option<TagKey>,
    /// Exact authored declarations referenced again by a later instruction.
    pub declared_target_references: Vec<crate::TargetAst>,
    pub last_effect_id: Option<EffectId>,
    pub last_library_search_effect_id: Option<EffectId>,
    pub counter_removal_cost: Option<super::reference_state::CounterRemovalCostReference>,
    pub last_object_tag: Option<TagKey>,
    pub last_value_comparison: Option<(crate::effect::Value, crate::effect::Value)>,
    pub last_it_choice_is_set: bool,
    /// Parse-time tag aliases bound by `SnapshotLastObjectTag`, mapping a
    /// stable parse-time placeholder tag to the concrete runtime tag that was
    /// in `last_object_tag` at snapshot time. Consulted during tag/filter
    /// resolution so composed effects can reference an earlier looked-at pool
    /// even after a later `ChooseObjects` clobbers `last_object_tag`.
    pub snapshot_bindings: SnapshotBindings,
    /// `(created, source)`: the result tag of an unmodified token-copy
    /// creation and the tag of the object it copied. A later "create a token
    /// that's a copy of that creature" names the copied object, not the token
    /// (Tempt with Reflections), and an unmodified copy's copiable values are
    /// the source's anyway (CR 707.2).
    pub token_copy_sources: Vec<(TagKey, TagKey)>,
    /// `(name, created)`: the result tag of a single named token created
    /// earlier in this instruction list. A later "... attached to <that
    /// name>" (Stangg, Echo Warrior: "attached to Stangg Twin") names that
    /// token, not any permanent that happens to share its name.
    pub created_token_names: Vec<(String, TagKey)>,
    pub last_revealed_tag: Option<TagKey>,
    pub last_revealed_zone: Option<Zone>,
    pub last_revealed_player_filter: Option<PlayerFilter>,
    pub last_exiled_collection_tag: Option<TagKey>,
    /// True when the most recent exile/choose that bound an exiled-collection
    /// tag set aside more than one card (a dynamic or fixed >1 count). Drives
    /// "those exiled cards" (plural) vs "that card" cast-permission wording.
    pub last_exiled_collection_is_plural: bool,
    pub last_player_filter: Option<PlayerFilter>,
    pub source_object_antecedent: bool,
    pub recent_player_choice_tags: Vec<TagKey>,
    pub iterated_player: bool,
    /// True while lowering the body of an object iteration. Kept separate from
    /// `iterated_player` so `__it__` can lower to `ChooseSpec::Iterated`
    /// without rebinding an outer "that player" antecedent.
    pub iterated_object: bool,
    pub auto_tag_object_targets: bool,
    pub force_auto_tag_object_targets: bool,
    pub allow_life_event_value: bool,
    pub allow_excess_damage_event_value: bool,
    pub milling_event_filter: Option<std::sync::Arc<ObjectFilter>>,
    pub dice_event_grouped: Option<bool>,
    pub cast_event_quantity: Option<ironsmith_core::CastEventQuantity>,
    pub life_event_binding: Option<std::sync::Arc<crate::trigger_references::LifeEventBinding>>,
    pub life_amount_producers: std::sync::Arc<Vec<crate::trigger_references::LifeAmountProducer>>,
    pub die_result_producers: std::sync::Arc<Vec<Option<EffectId>>>,
    pub coin_result_producers: std::sync::Arc<Vec<Option<EffectId>>>,
    pub number_result_producers: std::sync::Arc<Vec<Option<EffectId>>>,
    pub color_result_producers: std::sync::Arc<Vec<Option<EffectId>>>,
    pub reveal_result_producers: std::sync::Arc<Vec<Option<EffectId>>>,
    pub bind_unbound_x_to_last_effect: bool,
    pub has_announced_x: bool,
}

#[derive(Debug, Clone)]
pub struct CompileContext {
    pub next_effect_id: u32,
    pub next_tag_id: u32,
}

impl Default for CompileContext {
    fn default() -> Self {
        Self::new()
    }
}

impl CompileContext {
    pub fn new() -> Self {
        Self::from_id_gen(IdGenContext::default())
    }

    pub fn from_id_gen(id_gen: IdGenContext) -> Self {
        Self {
            next_effect_id: id_gen.next_effect_id,
            next_tag_id: id_gen.next_tag_id,
        }
    }

    pub fn id_gen_context(&self) -> IdGenContext {
        IdGenContext {
            next_effect_id: self.next_effect_id,
            next_tag_id: self.next_tag_id,
        }
    }

    pub fn apply_id_gen_context(&mut self, id_gen: IdGenContext) {
        self.next_effect_id = id_gen.next_effect_id;
        self.next_tag_id = id_gen.next_tag_id;
    }

    pub fn next_effect_id(&mut self) -> EffectId {
        let id = EffectId(self.next_effect_id);
        self.next_effect_id += 1;
        id
    }

    pub fn next_tag(&mut self, prefix: &str) -> TagKey {
        let tag = crate::tag::generated_result_tag(prefix, self.next_tag_id);
        self.next_tag_id += 1;
        tag.key.clone()
    }
}

#[derive(Debug, Clone)]
pub struct EffectLoweringContext {
    ids: CompileContext,
    frame: LoweringFrame,
    reserved_object_result_tag: Option<TagKey>,
    /// While compiling one annotated effect: the object-result tag reference
    /// annotation predicted it leaves behind (`Some(None)` = no object).
    annotated_result_prediction: Option<Option<TagKey>>,
    /// Result tags this context minted from its own counter. A reservation
    /// whose name is already among them belongs to another producer.
    minted_result_tags: Vec<TagKey>,
}

impl Default for EffectLoweringContext {
    fn default() -> Self {
        Self::new()
    }
}

impl Deref for EffectLoweringContext {
    type Target = LoweringFrame;

    fn deref(&self) -> &Self::Target {
        &self.frame
    }
}

impl DerefMut for EffectLoweringContext {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.frame
    }
}

impl EffectLoweringContext {
    pub fn new() -> Self {
        Self {
            ids: CompileContext::new(),
            frame: LoweringFrame::default(),
            reserved_object_result_tag: None,
            annotated_result_prediction: None,
            minted_result_tags: Vec::new(),
        }
    }

    pub fn from_parts(id_gen: IdGenContext, frame: LoweringFrame) -> Self {
        Self {
            ids: CompileContext::from_id_gen(id_gen),
            frame,
            reserved_object_result_tag: None,
            annotated_result_prediction: None,
            minted_result_tags: Vec::new(),
        }
    }

    pub fn id_gen_context(&self) -> IdGenContext {
        self.ids.id_gen_context()
    }

    pub fn apply_id_gen_context(&mut self, id_gen: IdGenContext) {
        let minted_from = self.ids.id_gen_context().next_tag_id;
        let minted_until = id_gen.next_tag_id;
        self.ids.apply_id_gen_context(id_gen);
        // A nested lowering context that minted the reserved ordinal already
        // used its name; adopting the reservation afterwards would give two
        // producers the same result tag.
        if self
            .reserved_object_result_tag
            .as_ref()
            .and_then(trailing_ordinal)
            .is_some_and(|ordinal| (minted_from..minted_until).contains(&ordinal))
        {
            self.reserved_object_result_tag = None;
        }
    }

    pub fn lowering_frame(&self) -> LoweringFrame {
        self.frame.clone()
    }

    pub fn reference_env(&self) -> ReferenceEnv {
        ReferenceEnv::from_lowering_frame(&self.frame)
    }

    pub fn apply_reference_env(&mut self, env: &ReferenceEnv) {
        self.apply_reference_frame(env.to_lowering_frame(false, false));
    }

    pub fn apply_reference_frame(&mut self, frame: LoweringFrame) {
        self.last_value_comparison = frame.last_value_comparison;
        self.last_effect_id = frame.last_effect_id;
        self.last_library_search_effect_id = frame.last_library_search_effect_id;
        self.counter_removal_cost = frame.counter_removal_cost;
        self.last_object_tag = frame.last_object_tag;
        self.last_card_name_choice_tag = frame.last_card_name_choice_tag;
        self.snapshot_bindings = frame.snapshot_bindings;
        self.last_it_choice_is_set = frame.last_it_choice_is_set;
        // ReferenceEnv does not model the concrete exile collection. Preserve
        // this lowering-only memory, like its plural flag, across annotations.
        // Full lexical-scope restoration still uses apply_lowering_frame.
        self.last_player_filter = frame.last_player_filter;
        self.source_object_antecedent = frame.source_object_antecedent;
        self.iterated_player = frame.iterated_player;
        self.iterated_object = frame.iterated_object;
        self.allow_life_event_value = frame.allow_life_event_value;
        self.allow_excess_damage_event_value = frame.allow_excess_damage_event_value;
        self.milling_event_filter = frame.milling_event_filter.clone();
        self.dice_event_grouped = frame.dice_event_grouped;
        self.cast_event_quantity = frame.cast_event_quantity;
        self.life_event_binding = frame.life_event_binding.clone();
        self.life_amount_producers = frame.life_amount_producers.clone();
        self.die_result_producers = frame.die_result_producers.clone();
        self.coin_result_producers = frame.coin_result_producers.clone();
        self.number_result_producers = frame.number_result_producers.clone();
        self.color_result_producers = frame.color_result_producers.clone();
        self.reveal_result_producers = frame.reveal_result_producers.clone();
        self.bind_unbound_x_to_last_effect = frame.bind_unbound_x_to_last_effect;
        self.has_announced_x = frame.has_announced_x;
    }

    pub fn apply_lowering_frame(&mut self, frame: LoweringFrame) {
        self.frame = frame;
    }

    pub fn next_effect_id(&mut self) -> EffectId {
        self.ids.next_effect_id()
    }

    /// Mint the result tag for a producer of `prefix` objects. Reference
    /// annotation already chose the key that later clauses of the same
    /// sequence read ("return that card", "those tokens"); a producer of the
    /// same kind adopts that reservation instead of minting an independent
    /// ordinal that can drift from it.
    pub fn next_tag(&mut self, prefix: &str) -> TagKey {
        // When annotation predicted that this effect leaves the incoming
        // antecedent in place, the reservation is that existing tag, not a
        // result name for a new producer.
        if !self.annotation_predicts_no_new_object_result()
            && let Some(tag) = self.take_reserved_object_result_tag(prefix)
        {
            return tag;
        }
        let tag = self.ids.next_tag(prefix);
        self.minted_result_tags.push(tag.clone());
        tag
    }

    pub fn reserve_object_result_tag(&mut self, tag: Option<TagKey>) {
        self.reserved_object_result_tag = tag;
    }

    pub fn set_annotated_result_prediction(&mut self, prediction: Option<Option<TagKey>>) {
        self.annotated_result_prediction = prediction;
    }

    /// Whether reference annotation predicted that the effect being compiled
    /// exposes no new object result: either no object reference at all, or
    /// the incoming one unchanged.
    pub fn annotation_predicts_no_new_object_result(&self) -> bool {
        self.annotated_result_prediction
            .as_ref()
            .is_some_and(|predicted| {
                predicted.is_none() || predicted.as_ref() == self.frame.last_object_tag.as_ref()
            })
    }

    pub fn take_reserved_object_result_tag(&mut self, prefix: &str) -> Option<TagKey> {
        let prefix_with_sep = format!("{prefix}_");
        // Annotation mints helper-shaped keys for some producers (`exiled`,
        // `looked`, `chosen`, `revealed`; see `generated_result_tag`). Match
        // those by purpose too, or lowering re-mints a different ordinal than
        // the one later references were annotated against.
        let tag = self
            .reserved_object_result_tag
            .as_ref()
            .is_some_and(|tag| {
                (tag.as_str().starts_with(&prefix_with_sep)
                    || crate::tag::is_sentence_helper_tag(tag, prefix))
                    && !self.minted_result_tags.contains(tag)
            })
            .then(|| self.reserved_object_result_tag.take())
            .flatten()?;
        self.minted_result_tags.push(tag.clone());
        // Annotation already spent this ordinal on the reserved tag. Keep the
        // lowering counter past it, so a nested re-annotation (a "may" body)
        // allocates the same later tags the outer annotation predicted
        // (Chain of Vapor's "they" names the sacrifice's result tag).
        if let Some(ordinal) = trailing_ordinal(&tag) {
            let mut id_gen = self.ids.id_gen_context();
            if id_gen.next_tag_id <= ordinal {
                id_gen.next_tag_id = ordinal + 1;
                self.ids.apply_id_gen_context(id_gen);
            }
        }
        Some(tag)
    }
}

/// The generated ordinal at the end of a result tag (`moved_2`,
/// `__sentence_helper_exiled_l0_s0_e1`).
fn trailing_ordinal(tag: &TagKey) -> Option<u32> {
    tag.as_str()
        .rsplit(|ch: char| !ch.is_ascii_digit())
        .next()
        .and_then(|digits| digits.parse::<u32>().ok())
}
