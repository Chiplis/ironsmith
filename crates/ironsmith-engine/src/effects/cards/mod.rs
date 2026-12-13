//! Card-related effects.
//!
//! This module contains effects that manipulate cards in zones,
//! such as milling, shuffling libraries, drawing cards, discarding, etc.

mod clash;
mod connive;
mod consult_top_of_library;
mod discard;
mod discard_hand;
mod draw_cards;
mod draw_for_each_tagged_matching;
mod exile_top;
mod exile_until_match;
mod imprint;
mod learn;
mod look_at_hand;
mod look_at_objects;
mod look_at_top;
mod mill;
pub(crate) mod miracle_draw;
mod put_tagged_remainder_on_library_bottom;
mod rearrange_looked_cards_in_library;
mod reorder_top_planar_deck;
mod reveal;
mod reveal_action_offer;
mod reveal_from_hand;
mod reveal_tagged;
mod reveal_top;
mod scry;
mod search_library;
pub(crate) mod search_library_slots;
pub(crate) mod search_group;
pub(crate) mod search_overrides;
pub(crate) mod controller_search;
pub(crate) mod simultaneous_search;
mod shuffle_graveyard_into_library;
mod shuffle_hand_and_graveyard_into_library;
mod shuffle_library;
mod surveil;

pub use clash::{ClashEffect, ClashOpponentMode};
pub use connive::ConniveEffect;
pub use consult_top_of_library::{ConsultTopOfLibraryEffect, ConsultTopOfLibraryStopRule};
pub use discard::DiscardEffect;
pub use discard_hand::DiscardHandEffect;
pub use draw_cards::DrawCardsEffect;
pub use draw_for_each_tagged_matching::DrawForEachTaggedMatchingEffect;
pub use exile_top::ExileTopOfLibraryEffect;
pub use exile_until_match::ExileUntilMatchEffect;
pub use imprint::ImprintFromHandEffect;
pub use learn::LearnEffect;
pub use look_at_hand::LookAtHandEffect;
pub use look_at_objects::LookAtObjectsEffect;
pub use look_at_top::LookAtTopCardsEffect;
pub use mill::MillEffect;
pub(crate) use miracle_draw::{draw_cards_with_miracle_window, miracle_reveal_event, choose_deferred_miracle_as_drawn};
pub use put_tagged_remainder_on_library_bottom::PutTaggedRemainderOnLibraryBottomEffect;
pub use rearrange_looked_cards_in_library::RearrangeLookedCardsInLibraryEffect;
pub use reorder_top_planar_deck::ReorderTopPlanarDeckEffect;
pub use reveal_from_hand::{RevealFromHandEffect, RevealSourceFromHandEffect};
pub(crate) use reveal_from_hand::{is_exact_reveal_selection, legal_reveal_from_hand_cards};
pub use reveal_tagged::RevealTaggedEffect;
pub use reveal_top::RevealTopEffect;
pub use scry::{EachPlayerScryEffect, FatesealEffect, ScryEffect};
pub use search_library::SearchLibraryEffect;
pub use search_library_slots::{SearchLibrarySlot, SearchLibrarySlotsEffect};
pub use shuffle_graveyard_into_library::ShuffleGraveyardIntoLibraryEffect;
pub use shuffle_hand_and_graveyard_into_library::ShuffleHandAndGraveyardIntoLibraryEffect;
pub use shuffle_library::ShuffleLibraryEffect;
pub use surveil::SurveilEffect;

pub(crate) use draw_cards::{
    AutomaticDrawRevealCandidate, HiddenDrawRevealMode, automatic_draw_reveal_boolean_context,
    automatic_draw_reveal_candidate_for_pending, automatic_reveal_events_for_draw,
    collect_automatic_draw_reveal_candidates, draw_observation, emit_automatic_draw_reveal_event, emit_automatic_draw_reveal_event_without_offers,
    execute_scoped_draw_replacement_effects, hidden_automatic_draw_reveal_description,
    pending_hidden_automatic_draw_reveal,
};

// Internal receipt consumers share the same discard observation/commit boundary.
pub(crate) use discard::{
    CleanupDiscardSelection, apply_shared_cleanup_discards, commit_selected_discard_batch,
    prepare_selected_discard_batch,
};
pub(crate) use discard_hand::discard_hand_cards;

pub(crate) use draw_cards::execute_turn_draw_proposal;

pub(crate) use reveal::{
    public_reveal_observation, public_reveal_view,  reveal_objects_with_outputs,
};

mod library_arrangement;
pub(crate) use library_arrangement::{
    LibraryCardPosition, arrange_library_cards, position_library_card,
};

mod look;
pub(crate) use library_arrangement::{
     order_library_cards_top_to_bottom, order_library_cards_with_hidden_labels,
};
pub(crate) use look::{look_at_cards_with_outputs};

pub(crate) use shuffle_library::{commit_library_shuffle_with_outputs, shuffle_library_with_outputs};

pub(crate) use draw_cards::{
    PreparedDrawInstruction, execute_prepared_draw_instruction, prepare_draw_instruction,
};

mod search_result_program;

pub(crate) use library_arrangement::{capture_retained_library_set, normalize_order_response};

pub(crate) use library_arrangement::choose_library_bottom_partition;

pub(crate) use reveal_action_offer::{RevealedCardActionOffer, reveal_action_offers_for_event,
    reveal_action_offer_boolean_context, reveal_action_offer_is_available, complete_reveal_action_offer,
    finish_public_reveal_offer_boundary, process_public_reveal_action_offers};
mod replacement_definitions;
pub(crate) use replacement_definitions::{capture_replacement_definitions,CapturedReplacementDefinitions};
mod create_cards;
pub use create_cards::CreateCardsEffect;

mod create_cards_entry;
pub(crate) use create_cards_entry::execute_real_card_battlefield_creation;

mod definition_scope;
pub use definition_scope::{CardDefinitionScopeEffect,bind_card_creation_scope_runtime};
pub(crate) use definition_scope::CardDefinitionScope;

pub(crate) use create_cards::CardCreationDefinitionGraphExt;

pub(crate) use definition_scope::replacement_template_definition;

mod note_object_names;
pub use note_object_names::NoteObjectNamesEffect;

mod native_creation_graph;
mod native_definition_equivalence;
pub(crate) use native_definition_equivalence::{effect_equal, effects_equal, hash_scalar, scalar_mentions_player, trusted_native_scalar_effect};
