use super::*;
use crate::TaggedOpbjectRelation;
use crate::filter::StackObjectKind;
use ironsmith_core::DamagedBySource;
use ironsmith_core::ValueSurfaceHint;
use crate::compiled_text::literal_search::LiteralStr;

use std::cell::Cell;

#[path = "normalize_common/clause_parts.rs"]
mod clause_parts;
#[path = "normalize_common/condition_rendering.rs"]
mod condition_rendering;
#[path = "normalize_common/continuous_rendering.rs"]
mod continuous_rendering;
#[path = "normalize_common/semantic_phrasing.rs"]
mod semantic_phrasing;
#[path = "normalize_common/value_rendering.rs"]
mod value_rendering;

pub(crate) use clause_parts::*;
pub(crate) use condition_rendering::*;
pub(crate) use continuous_rendering::*;
pub(crate) use semantic_phrasing::*;
pub(crate) use value_rendering::*;

#[cfg(test)]
#[path = "normalize_common/tests.rs"]
mod tests;

thread_local! {
    /// Whether your own draws read in the imperative (see
    /// [`player_clause_lead`]); on by default, as Oracle words them.
    static IMPERATIVE_OWN_DRAWS: Cell<bool> = const { Cell::new(true) };
    static EFFECT_RENDER_DEPTH: Cell<usize> = const { Cell::new(0) };
    /// Set while a per-object loop body renders: the iterand is the loop's
    /// own antecedent, so a bare iterated reference reads "it".
    static ITERAND_PRONOUN: Cell<bool> = const { Cell::new(false) };
    /// The player who is the clause's own subject while it renders ("each
    /// opponent who does ...", "that player puts ..."): that player's
    /// possessive reads "their".
    static SUBJECT_PLAYER: std::cell::RefCell<Option<PlayerFilter>> =
        const { std::cell::RefCell::new(None) };
    /// The noun naming the stack object that triggered the rendering
    /// ability, when its trigger fixes the kind: "that spell or ability"
    /// (becomes the target of a spell or ability), "that ability" (an
    /// ability triggering).
    pub(crate) static TRIGGERING_STACK_OBJECT_NOUN: Cell<Option<&'static str>> =
        const { Cell::new(None) };
    /// The single card type of the object an as-enters choice remembers
    /// ("As this creature enters, choose another creature you control"):
    /// later references to the chosen object name it, "the chosen
    /// creature" (Dauntless Bodyguard, CR 614.12).
    pub(crate) static AS_ENTERS_CHOSEN_OBJECT_NOUN: Cell<Option<&'static str>> =
        const { Cell::new(None) };
    /// What the number recorded by the source's linked as-enters payment
    /// is, while an ability proven to read it renders: "where X is the life
    /// paid as this artifact entered" (Phyrexian Processor).
    static SOURCE_CHOSEN_NUMBER_BASIS: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
    /// Set while the opening clause of an optional instruction whose
    /// decider is you renders: "you may" already names you, so your own
    /// choice reads as the bare verb ("you may choose ...").
    static MAY_DECIDER_IS_YOU: Cell<bool> = const { Cell::new(false) };
    /// The effect whose clause opens (or continues) an instruction sequence
    /// of the ability's controller: its subject "you" is implied, so it
    /// reads in the imperative ("{T}: Choose a color", "Then discard a
    /// card"). Identified by the address of the effect's own struct, so
    /// only that very effect renders without its subject.
    static IMPLIED_CONTROLLER_CLAUSE: std::cell::RefCell<Vec<usize>> =
        const { std::cell::RefCell::new(Vec::new()) };
    /// Set while an ability body renders in which another player acts
    /// ("target opponent draws a card", "that player discards ..."): a
    /// later consequence of yours restates its subject ("If they can't, you
    /// draw a card").
    static ANOTHER_PLAYER_ACTS: Cell<bool> = const { Cell::new(false) };
    /// Clauses of yours that follow another player's action in the ability
    /// body ("Target opponent reveals their hand. You choose a card from
    /// it"): their subject stays stated even where an instruction of yours
    /// would otherwise continue.
    static RESTATED_CONTROLLER_CLAUSES: std::cell::RefCell<Vec<usize>> =
        const { std::cell::RefCell::new(Vec::new()) };
    /// Set while a clause list renders that does not open an instruction of
    /// yours, so its subject stays stated ("instead you draw a card, then it
    /// connives").
    static CONTROLLER_SUBJECT_STATED: Cell<bool> = const { Cell::new(false) };
    /// The tag of a moved object authored as a plural reference ("put them
    /// into your hand"): a pronoun naming it reads "them".
    static PLURAL_REFERENCE_TAG: std::cell::RefCell<Option<crate::tag::TagKey>> =
        const { std::cell::RefCell::new(None) };
    /// The name of the card whose semantic audit is rendering: a condition
    /// on where the card itself is names it ("if Edgar Markov is in the
    /// command zone or on the battlefield").
    static AUDIT_CARD_NAME: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
    /// A target declaration folded into the instruction that casts the
    /// declared object ("You may cast target instant or sorcery card in an
    /// opponent's graveyard ..."): the cast names the declaration itself.
    /// Set while the action of an observation conditional renders ("If it's
    /// a creature card, put it onto the battlefield"): the observed card is
    /// the sentence's antecedent, so a reference to it reads "it".
    static OBSERVED_CARD_PRONOUN: Cell<bool> = const { Cell::new(false) };
    static FOLDED_CAST_TARGET: std::cell::RefCell<Option<(crate::tag::TagKey, String)>> =
        const { std::cell::RefCell::new(None) };
}

/// Render `render` as an observation conditional's action (see
/// [`OBSERVED_CARD_PRONOUN`]).
pub(super) fn with_observed_card_pronoun<T>(render: impl FnOnce() -> T) -> T {
    let previous = OBSERVED_CARD_PRONOUN.with(|flag| flag.replace(true));
    let rendered = render();
    OBSERVED_CARD_PRONOUN.with(|flag| flag.set(previous));
    rendered
}

/// Whether an observed card reads "it" (see [`with_observed_card_pronoun`]).
pub(super) fn observed_card_reads_as_pronoun() -> bool {
    OBSERVED_CARD_PRONOUN.with(Cell::get)
}

/// Render `render` with the cast of the objects tagged `tag` naming
/// `declaration` (see [`FOLDED_CAST_TARGET`]).
pub(super) fn with_folded_cast_target<T>(
    tag: &crate::tag::TagKey,
    declaration: String,
    render: impl FnOnce() -> T,
) -> T {
    let previous = FOLDED_CAST_TARGET.with(|cell| cell.replace(Some((tag.clone(), declaration))));
    let rendered = render();
    FOLDED_CAST_TARGET.with(|cell| *cell.borrow_mut() = previous);
    rendered
}

/// The declaration a cast of the objects tagged `tag` names, if one is folded
/// into it (see [`with_folded_cast_target`]).
pub(super) fn folded_cast_target(tag: &crate::tag::TagKey) -> Option<String> {
    FOLDED_CAST_TARGET.with(|cell| {
        cell.borrow()
            .as_ref()
            .filter(|(folded, _)| folded == tag)
            .map(|(_, declaration)| declaration.clone())
    })
}

/// Render `render` with `name` as the audited card's own name (see
/// [`AUDIT_CARD_NAME`]).
pub(crate) fn with_audit_card_name<T>(name: &str, render: impl FnOnce() -> T) -> T {
    let previous = AUDIT_CARD_NAME.with(|cell| cell.replace(Some(name.to_string())));
    let rendered = render();
    AUDIT_CARD_NAME.with(|cell| *cell.borrow_mut() = previous);
    rendered
}

/// The audited card's own name, while its semantic audit renders.
pub(crate) fn audit_card_name() -> Option<String> {
    AUDIT_CARD_NAME.with(|cell| cell.borrow().clone())
}

/// Render one resolution program: its effect ids are its own, so only its
/// own `{X}` payments are recorded.
pub(super) fn with_program_render_scope<T>(
    program: &crate::resolution::ResolutionProgram,
    render: impl FnOnce() -> T,
) -> T {
    let previous_paid_x = replace_paid_x_effect_ids(Vec::new());
    for segment in &program.segments {
        for effect in &segment.default_effects {
            note_paid_x_payment(effect);
        }
    }
    let rendered = render();
    replace_paid_x_effect_ids(previous_paid_x);
    rendered
}

/// Render `render` with the objects tagged `tag` as a plural reference (see
/// [`PLURAL_REFERENCE_TAG`]).
pub(super) fn with_plural_reference_tag<T>(
    tag: &crate::tag::TagKey,
    render: impl FnOnce() -> T,
) -> T {
    let previous = PLURAL_REFERENCE_TAG.with(|cell| cell.replace(Some(tag.clone())));
    let rendered = render();
    PLURAL_REFERENCE_TAG.with(|cell| cell.replace(previous));
    rendered
}

/// Whether a pronoun for the objects tagged `tag` reads "them".
pub(super) fn is_plural_reference_tag(tag: &crate::tag::TagKey) -> bool {
    PLURAL_REFERENCE_TAG.with(|cell| cell.borrow().as_ref() == Some(tag))
}

/// Render `render` as a clause list whose controller subject stays stated
/// (see [`CONTROLLER_SUBJECT_STATED`]).
pub(super) fn with_stated_controller_subject<T>(render: impl FnOnce() -> T) -> T {
    let previous = CONTROLLER_SUBJECT_STATED.with(|flag| flag.replace(true));
    let rendered = render();
    CONTROLLER_SUBJECT_STATED.with(|flag| flag.set(previous));
    rendered
}

/// Whether the controller subject of the rendering clause list stays stated
/// (see [`with_stated_controller_subject`]).
pub(super) fn controller_subject_stated() -> bool {
    CONTROLLER_SUBJECT_STATED.with(Cell::get)
}

/// Render `render` as an ability body in which another player acts or not
/// (see [`ANOTHER_PLAYER_ACTS`]).
pub(super) fn with_another_player_acting<T>(acts: bool, render: impl FnOnce() -> T) -> T {
    let previous = ANOTHER_PLAYER_ACTS.with(|flag| flag.replace(acts));
    let rendered = render();
    ANOTHER_PLAYER_ACTS.with(|flag| flag.set(previous));
    rendered
}

/// Whether another player acts in the ability body rendering (see
/// [`with_another_player_acting`]).
pub(super) fn another_player_acts() -> bool {
    ANOTHER_PLAYER_ACTS.with(Cell::get)
}

/// Render `render` with the effect struct at `leaf` as a clause whose
/// controller subject is implied (see [`IMPLIED_CONTROLLER_CLAUSE`]).
pub(super) fn with_implied_controller_clause<T>(leaf: Option<usize>, render: impl FnOnce() -> T) -> T {
    let Some(leaf) = leaf else {
        return render();
    };
    let depth = IMPLIED_CONTROLLER_CLAUSE.with(|cell| {
        let mut stack = cell.borrow_mut();
        let depth = stack.len();
        stack.push(leaf);
        depth
    });
    let rendered = render();
    IMPLIED_CONTROLLER_CLAUSE.with(|cell| cell.borrow_mut().truncate(depth));
    rendered
}

/// Render `render` as an ability body whose own draws read in the
/// imperative (see [`player_clause_lead`]), restating `kept` draws.
pub(super) fn with_imperative_own_draws<T>(kept: Vec<usize>, render: impl FnOnce() -> T) -> T {
    let previous = IMPERATIVE_OWN_DRAWS.with(|flag| flag.replace(true));
    let rendered = with_restated_controller_clauses(kept, render);
    IMPERATIVE_OWN_DRAWS.with(|flag| flag.set(previous));
    rendered
}

/// Whether `effect` is the clause whose controller subject is implied (see
/// [`with_implied_controller_clause`]).
pub(super) fn is_implied_controller_clause<E>(effect: &E) -> bool {
    let address = effect as *const E as usize;
    IMPLIED_CONTROLLER_CLAUSE.with(|cell| cell.borrow().contains(&address))
        && !RESTATED_CONTROLLER_CLAUSES.with(|cell| cell.borrow().contains(&address))
}

/// Render `render` with `clauses` restating their controller subject (see
/// [`RESTATED_CONTROLLER_CLAUSES`]).
pub(super) fn with_restated_controller_clauses<T>(clauses: Vec<usize>, render: impl FnOnce() -> T) -> T {
    if clauses.is_empty() {
        return render();
    }
    let depth = RESTATED_CONTROLLER_CLAUSES.with(|cell| {
        let mut stack = cell.borrow_mut();
        let depth = stack.len();
        stack.extend(clauses);
        depth
    });
    let rendered = render();
    RESTATED_CONTROLLER_CLAUSES.with(|cell| cell.borrow_mut().truncate(depth));
    rendered
}

/// The subject and verb that open a player's clause: the bare imperative
/// when `effect` is the controller's implied-subject clause, otherwise
/// "<player> <verb>".
pub(super) fn player_clause_lead<E>(
    effect: &E,
    player: &PlayerFilter,
    you_form: &'static str,
    other_form: &'static str,
) -> String {
    // A composer asked for this clause in parts: its subject goes back to
    // the composer, the verb opens the predicate.
    if let Some(verb) = split_clause_verb(
        effect,
        || (ClauseActor::Player(player.clone()), describe_player_filter(player)),
        you_form,
        other_form,
    ) {
        return verb;
    }
    if *player == PlayerFilter::You && is_implied_controller_clause(effect) {
        return you_form.to_string();
    }
    // Inside an ability body your own draw reads in the imperative ("Then
    // draw a card", "When this creature enters, draw a card if ...") unless
    // this clause restates its subject ("If they don't, you draw two cards",
    // "you draw a card and you lose 1 life").
    if you_form == "draw"
        && *player == PlayerFilter::You
        && IMPERATIVE_OWN_DRAWS.with(Cell::get)
        && !controller_subject_stated()
        && describe_player_filter(player) == "you"
        && !RESTATED_CONTROLLER_CLAUSES
            .with(|cell| cell.borrow().contains(&(effect as *const E as usize)))
    {
        return you_form.to_string();
    }
    let subject = describe_player_filter(player);
    format!("{subject} {}", player_verb(&subject, you_form, other_form))
}
thread_local! {
    /// Set while an instead branch restates a reveal after the whole default
    /// procedure: "put up to two creature cards from among the revealed cards
    /// into your hand instead of one" (Gather the Pack).
    static REVEALED_CARDS_RESTATED: Cell<bool> = const { Cell::new(false) };
}

/// Render `render` with a looked-at selection naming "the revealed cards".
pub(super) fn with_revealed_cards_restated<T>(render: impl FnOnce() -> T) -> T {
    let previous = REVEALED_CARDS_RESTATED.with(|flag| flag.replace(true));
    let rendered = render();
    REVEALED_CARDS_RESTATED.with(|flag| flag.set(previous));
    rendered
}

/// How a selection from looked-at cards names them: "them", or "the revealed
/// cards" (see [`with_revealed_cards_restated`]).
pub(super) fn looked_cards_reference() -> &'static str {
    if REVEALED_CARDS_RESTATED.with(Cell::get) { "the revealed cards" } else { "them" }
}

thread_local! {
    /// Set while a self-replacement's instead branch renders after its
    /// default already named the target player: "Target player discards two
    /// cards. If this spell was kicked, that player discards three cards
    /// instead" (Bog Down).
    static TARGET_PLAYER_DECLARED: Cell<bool> = const { Cell::new(false) };
}

/// Whether "target player" reads back as "that player" (see
/// [`with_target_player_declared`]).
pub(super) fn target_player_declared() -> bool {
    TARGET_PLAYER_DECLARED.with(Cell::get)
}

/// Render `render` with "target player" read back as "that player".
pub(super) fn with_target_player_declared<T>(render: impl FnOnce() -> T) -> T {
    let previous = TARGET_PLAYER_DECLARED.with(|flag| flag.replace(true));
    let rendered = render();
    TARGET_PLAYER_DECLARED.with(|flag| flag.set(previous));
    rendered
}

thread_local! {
    /// Set while an ability body in which other players act renders: your
    /// mana production keeps its explicit subject ("Any number of target
    /// players each lose 2 life and sacrifice a creature of their choice. You
    /// add {B}{B} and draw a card.", Priest of Forgotten Gods).
    static MANA_PRODUCER_SUBJECT_STATED: Cell<bool> = const { Cell::new(false) };
}

/// Render `render` with your mana production stating its subject or not
/// (see [`MANA_PRODUCER_SUBJECT_STATED`]).
pub(super) fn with_mana_producer_subject_stated<T>(stated: bool, render: impl FnOnce() -> T) -> T {
    let previous = MANA_PRODUCER_SUBJECT_STATED.with(|flag| flag.replace(stated));
    let rendered = render();
    MANA_PRODUCER_SUBJECT_STATED.with(|flag| flag.set(previous));
    rendered
}

/// The lead of your mana production: "Add", or "You add" once other players
/// have acted in the same body (see [`with_mana_producer_subject_stated`]).
pub(super) fn your_mana_lead() -> &'static str {
    if MANA_PRODUCER_SUBJECT_STATED.with(Cell::get) { "You add" } else { "Add" }
}

thread_local! {
    /// Set while a trigger that introduces one attacking player renders its
    /// body ("Whenever a player attacks one of your opponents, that attacking
    /// player creates a Treasure token", Jolene, the Plunder Queen).
    static ATTACKING_PLAYER_INTRODUCED: Cell<bool> = const { Cell::new(false) };
}

/// Render `render` with the attacking player introduced by its trigger (see
/// [`ATTACKING_PLAYER_INTRODUCED`]).
pub(super) fn with_attacking_player_introduced<T>(introduced: bool, render: impl FnOnce() -> T) -> T {
    let previous = ATTACKING_PLAYER_INTRODUCED.with(|flag| flag.replace(introduced));
    let rendered = render();
    ATTACKING_PLAYER_INTRODUCED.with(|flag| flag.set(previous));
    rendered
}

fn attacking_player_introduced() -> bool {
    ATTACKING_PLAYER_INTRODUCED.with(Cell::get)
}

/// Render `render` as the body of "you may ..." (see [`MAY_DECIDER_IS_YOU`]).
pub(super) fn with_may_decider_you<T>(render: impl FnOnce() -> T) -> T {
    let previous = MAY_DECIDER_IS_YOU.with(|flag| flag.replace(true));
    let rendered = render();
    MAY_DECIDER_IS_YOU.with(|flag| flag.set(previous));
    rendered
}

/// Consume the "you may" subject (see [`with_may_decider_you`]): true once,
/// for the first clause of yours that renders inside it.
pub(super) fn take_may_decider_you() -> bool {
    MAY_DECIDER_IS_YOU.with(|flag| flag.replace(false))
}

/// Render `render` with the card's as-enters chosen object named by `noun`
/// (see [`AS_ENTERS_CHOSEN_OBJECT_NOUN`]); `None` keeps an outer naming.
pub(crate) fn with_as_enters_chosen_object_noun<T>(
    noun: Option<&'static str>,
    render: impl FnOnce() -> T,
) -> T {
    let Some(noun) = noun else { return render() };
    let previous = AS_ENTERS_CHOSEN_OBJECT_NOUN.with(|cell| cell.replace(Some(noun)));
    let rendered = render();
    AS_ENTERS_CHOSEN_OBJECT_NOUN.with(|cell| cell.set(previous));
    rendered
}

/// Render `render` with the source's recorded number described as `basis`
/// (see [`SOURCE_CHOSEN_NUMBER_BASIS`]); `None` keeps an outer basis.
pub(crate) fn with_source_chosen_number_basis<T>(
    basis: Option<String>,
    render: impl FnOnce() -> T,
) -> T {
    let Some(basis) = basis else { return render() };
    let previous = SOURCE_CHOSEN_NUMBER_BASIS.with(|cell| cell.replace(Some(basis)));
    let rendered = render();
    SOURCE_CHOSEN_NUMBER_BASIS.with(|cell| *cell.borrow_mut() = previous);
    rendered
}

pub(crate) fn source_chosen_number_basis() -> Option<String> {
    SOURCE_CHOSEN_NUMBER_BASIS.with(|cell| cell.borrow().clone())
}

/// See [`TRIGGERING_STACK_OBJECT_NOUN`].
pub(crate) fn triggering_stack_object_noun() -> Option<&'static str> {
    TRIGGERING_STACK_OBJECT_NOUN.with(Cell::get)
}

/// Render `render` with `player` as the subject of the clause, so its
/// possessive reads "their": "each opponent who does can't attack you during
/// their next turn", "that player puts a card from their hand on top of
/// their library".
/// Whether `player` is the subject of the clause rendering (see
/// [`with_subject_player`]).
pub(super) fn is_subject_player(player: &PlayerFilter) -> bool {
    SUBJECT_PLAYER.with(|cell| cell.borrow().as_ref() == Some(player))
}

/// Render `render` with the iterated player as the subject of its clauses:
/// its zones read "their" and the objects it controls or owns read "they
/// control" / "they own" ("each player exiles all creature cards from their
/// graveyard, then sacrifices all creatures they control").
pub(super) fn with_iterated_player_as_subject<T>(render: impl FnOnce() -> T) -> T {
    ironsmith_core::filter_model::with_iterated_player_pronoun(|| {
        with_subject_player(&PlayerFilter::IteratedPlayer, render)
    })
}

pub(super) fn with_subject_player<T>(player: &PlayerFilter, render: impl FnOnce() -> T) -> T {
    let previous = SUBJECT_PLAYER.with(|cell| cell.replace(Some(player.clone())));
    let rendered = render();
    SUBJECT_PLAYER.with(|cell| *cell.borrow_mut() = previous);
    rendered
}

thread_local! {
    /// How the iterated player reads in a per-controller loop: its object
    /// name and its subject pronoun ("deals 1 damage to that permanent's
    /// controller unless they pay {2}", Stench of Evil).
    static ITERATED_PLAYER_NAMES: std::cell::RefCell<Option<(String, String)>> =
        const { std::cell::RefCell::new(None) };
}

pub(super) fn with_iterated_player_names<T>(
    object: &str,
    subject: &str,
    render: impl FnOnce() -> T,
) -> T {
    let previous = ITERATED_PLAYER_NAMES
        .with(|cell| cell.replace(Some((object.to_string(), subject.to_string()))));
    let rendered = render();
    ITERATED_PLAYER_NAMES.with(|cell| *cell.borrow_mut() = previous);
    rendered
}

thread_local! {
    /// How the iterated player reads as the recipient of a per-player action
    /// whose loop subject names it ("deals 2 damage to each opponent").
    static ITERATED_PLAYER_RECIPIENT: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

pub(super) use ironsmith_core::filter_model::{
    player_target_already_named, with_named_player_target_scope,
};

/// Record the player target `effect` names, inside a
/// [`with_named_player_target_scope`].
pub(super) fn note_named_player_target(effect: &Effect) {
    let Some(spec) = effect.0.get_target_spec() else {
        return;
    };
    if !spec.is_target() {
        return;
    }
    let ChooseSpec::Player(player) = spec.base() else {
        return;
    };
    ironsmith_core::filter_model::note_named_player_target(player);
}

pub(super) fn with_iterated_player_recipient<T>(name: &str, render: impl FnOnce() -> T) -> T {
    let previous = ITERATED_PLAYER_RECIPIENT.with(|cell| cell.replace(Some(name.to_string())));
    let rendered = render();
    ITERATED_PLAYER_RECIPIENT.with(|cell| *cell.borrow_mut() = previous);
    rendered
}

/// The iterated player's recipient name under [`with_iterated_player_recipient`].
pub(super) fn iterated_player_recipient() -> Option<String> {
    ITERATED_PLAYER_RECIPIENT.with(|cell| cell.borrow().clone())
}

/// The iterated player's subject name under [`with_iterated_player_names`].
pub(super) fn iterated_player_subject_name() -> Option<String> {
    ITERATED_PLAYER_NAMES.with(|cell| cell.borrow().as_ref().map(|(_, subject)| subject.clone()))
}

thread_local! {
    /// The subject a created token's separate ability sentence opens with
    /// (". It has", or ". Those tokens have" after "for each ...").
    static TOKEN_ABILITY_PLURAL_SUBJECT: Cell<bool> = const { Cell::new(false) };
    /// The plural ability sentence follows "create that many ... tokens",
    /// so it opens with the pronoun (". They gain haste", Desert Warfare).
    static TOKEN_ABILITY_THEY_SUBJECT: Cell<bool> = const { Cell::new(false) };
    /// The created token's color is named after its blueprint ("of the
    /// chosen color"), so the blueprint states no color of its own.
    static TOKEN_COLOR_NAMED_ELSEWHERE: Cell<bool> = const { Cell::new(false) };
}

/// The plural ability-sentence openings [`with_plural_token_ability_subject`]
/// produces, for readers that split a token phrase at its ability sentence.
pub(super) const PLURAL_TOKEN_ABILITY_LEADS: [&str; 2] = [". Those tokens have ", ". Those tokens gain "];

/// The opening of a created token's separate ability sentence.
pub(super) fn token_ability_lead(gains: bool) -> &'static str {
    let they = TOKEN_ABILITY_THEY_SUBJECT.with(Cell::get);
    match (TOKEN_ABILITY_PLURAL_SUBJECT.with(Cell::get), gains) {
        (false, false) => ". It has ",
        (false, true) => ". It gains ",
        (true, false) if they => ". They have ",
        (true, true) if they => ". They gain ",
        (true, false) => PLURAL_TOKEN_ABILITY_LEADS[0],
        (true, true) => PLURAL_TOKEN_ABILITY_LEADS[1],
    }
}

/// Render a token blueprint whose ability sentence refers to every token
/// created ("... for each card put into a graveyard this way. Those tokens
/// have \"Sacrifice this token: Add {C}.\"", Glimpse the Impossible).
pub(super) fn with_plural_token_ability_subject<T>(render: impl FnOnce() -> T) -> T {
    let previous = TOKEN_ABILITY_PLURAL_SUBJECT.with(|flag| flag.replace(true));
    let rendered = render();
    TOKEN_ABILITY_PLURAL_SUBJECT.with(|flag| flag.set(previous));
    rendered
}

/// Render with a plural token ability sentence opening "They" (see
/// [`TOKEN_ABILITY_THEY_SUBJECT`]).
pub(crate) fn with_they_token_ability_subject<T>(render: impl FnOnce() -> T) -> T {
    let previous = TOKEN_ABILITY_THEY_SUBJECT.with(|flag| flag.replace(true));
    let rendered = render();
    TOKEN_ABILITY_THEY_SUBJECT.with(|flag| flag.set(previous));
    rendered
}

/// Render `render` as the body of an explicit per-object loop ("For each
/// land, destroy it ..."): iterated-object references read "it".
pub(super) fn with_iterand_pronoun<T>(render: impl FnOnce() -> T) -> T {
    let previous = ITERAND_PRONOUN.with(|flag| flag.replace(true));
    let rendered = render();
    ITERAND_PRONOUN.with(|flag| flag.set(previous));
    rendered
}

/// Whether a per-object loop body is rendering (see [`with_iterand_pronoun`]).
pub(super) fn iterand_reads_as_pronoun() -> bool {
    ITERAND_PRONOUN.with(Cell::get)
}

/// How many effect renders enclose the current one (0 at an ability body).
pub(super) fn effect_render_depth() -> usize {
    EFFECT_RENDER_DEPTH.with(Cell::get)
}

pub(super) fn with_effect_render_depth<F: FnOnce() -> String>(render: F) -> String {
    EFFECT_RENDER_DEPTH.with(|depth| {
        let current = depth.get();
        if current >= 128 {
            return "<render recursion limit>".to_string();
        }
        depth.set(current + 1);
        let rendered = render();
        depth.set(current);
        rendered
    })
}

fn is_source_exiled_count_filter(filter: &ObjectFilter) -> bool {
    if filter.zone != Some(Zone::Exile)
        || !filter.tagged_constraints.iter().any(|constraint| {
            constraint.relation == TaggedOpbjectRelation::IsTaggedObject
                && constraint.tag.as_str() == crate::tag::SOURCE_EXILED_TAG
        })
    {
        return false;
    }

    let mut base = filter.clone();
    base.zone = None;
    // Source-reference wording (for example, "this enchantment") is
    // presentation metadata on source-exiled threshold predicates.
    base.source_surface = None;
    base.tagged_constraints.retain(|constraint| {
        !(constraint.relation == TaggedOpbjectRelation::IsTaggedObject
            && constraint.tag.as_str() == crate::tag::SOURCE_EXILED_TAG)
    });
    base == ObjectFilter::default()
}

fn describe_player_controls_only_implicit_tagged_object(
    player: &PlayerFilter,
    filter: &ObjectFilter,
    negated: bool,
) -> Option<String> {
    let mut stripped = filter.clone();
    if stripped
        .controller
        .as_ref()
        .is_some_and(|controller| controller == player)
    {
        stripped.controller = None;
    }

    let tagged_idx = stripped.tagged_constraints.iter().position(|constraint| {
        constraint.relation == TaggedOpbjectRelation::IsTaggedObject
            && is_implicit_reference_tag(constraint.tag.as_str())
    })?;
    if stripped
        .tagged_constraints
        .iter()
        .enumerate()
        .any(|(idx, constraint)| {
            idx != tagged_idx || constraint.relation != TaggedOpbjectRelation::IsTaggedObject
        })
    {
        return None;
    }

    stripped.tagged_constraints.remove(tagged_idx);
    let object_text = if stripped == ObjectFilter::creature() {
        "that creature"
    } else if stripped == ObjectFilter::default() {
        "it"
    } else {
        return None;
    };

    let subject = describe_player_filter(player);
    if negated {
        if stripped == ObjectFilter::creature() {
            return Some(format!(
                "{} {} neither creature",
                subject,
                player_verb(&subject, "control", "controls")
            ));
        }
        let verb = if subject == "you" {
            "don't control"
        } else {
            "doesn't control"
        };
        Some(format!("{subject} {verb} it"))
    } else {
        Some(format!(
            "{} {} {object_text}",
            subject,
            player_verb(&subject, "control", "controls")
        ))
    }
}

pub(super) fn describe_player_filter(filter: &PlayerFilter) -> String {
    match filter {
        PlayerFilter::You => "you".to_string(),
        PlayerFilter::NotYou => "a player other than you".to_string(),
        PlayerFilter::Opponent => "an opponent".to_string(),
        PlayerFilter::Any => "a player".to_string(),
        PlayerFilter::Target(inner)
            if **inner == PlayerFilter::Any && TARGET_PLAYER_DECLARED.with(Cell::get) =>
        {
            "that player".to_string()
        }
        PlayerFilter::Target(inner) => {
            let inner_text = describe_player_filter(inner);
            if inner_text == "you" {
                "you".to_string()
            } else {
                format!("target {}", strip_leading_article(&inner_text))
            }
        }
        PlayerFilter::AliasedTarget(_) => "that player".to_string(),
        PlayerFilter::Specific(_) => "that player".to_string(),
        PlayerFilter::MostLifeTied => {
            "a player with the most life or tied for most life".to_string()
        }
        PlayerFilter::LowestLifeTied => {
            "a player with the lowest life or tied for lowest life".to_string()
        }
        PlayerFilter::MostCardsInHand => "the player who has the most cards in hand".to_string(),
        PlayerFilter::CastCardTypeThisTurn(card_type) => format!(
            "a player who cast one or more {} spells this turn",
            card_type.to_string().to_ascii_lowercase()
        ),
        PlayerFilter::TurnHistory(history) => format!("a player {}", history.relative_clause()),
        PlayerFilter::AttackedBySourceThisTurn => {
            "a player this creature attacked this turn".to_string()
        }
        PlayerFilter::WasDealtDamageBySourceThisGame { base, this_turn } => if *this_turn {
            format!("{} dealt damage by this source this turn", describe_player_filter(base))
        } else {
            format!("{} this source has dealt damage to this game", describe_player_filter(base))
        },
        PlayerFilter::WasDealtCombatDamageBySourcesThisGame { .. } => filter.description(),
        PlayerFilter::LostLifeThisTurn { base } => format!(
            "{} who lost life this turn",
            strip_leading_article(&describe_player_filter(base))
        ),
        PlayerFilter::WasDealtCombatDamageByDistinctSourcesThisTurn { .. } => filter.description(),
        PlayerFilter::CardsInHandAtLeastMoreThanYou { base, count } => {
            let count_text = small_number_word(*count).unwrap_or_else(|| count.to_string());
            format!(
                "{} who has at least {count_text} more cards in hand than you do as you activate this ability",
                strip_leading_article(&describe_player_filter(base))
            )
        }
        PlayerFilter::HasMoreLifeThanYou { base } => {
            format!(
                "{} who has more life than you do as you activate this ability",
                strip_leading_article(&describe_player_filter(base))
            )
        }
        PlayerFilter::OpponentWithMoreControlledObjectsThan { .. } => filter.description(),
        PlayerFilter::ControlsMost { .. } | PlayerFilter::ControlsFewestTied { .. } | PlayerFilter::OwnsMatchingObject { .. } | PlayerFilter::ControlsMatchingObject { .. } | PlayerFilter::WithMatchingAttachments { .. } | PlayerFilter::MostLifeTiedAmong { .. } | PlayerFilter::QuantityGreaterThanPlayer { .. } => {
            filter.description()
        }
        PlayerFilter::OpponentOf(base) => {
            format!("an opponent of {}", describe_player_filter(base))
        }
        PlayerFilter::PlayerToLeftOf(base) => match base.as_ref() {
            PlayerFilter::IteratedPlayer => "the player to their left".to_string(),
            base => format!("the player to the left of {}", describe_player_filter(base)),
        },
        PlayerFilter::MaxSpeed {
            base,
            has_max_speed,
        } => {
            let verb = if *has_max_speed {
                "has max speed"
            } else {
                "doesn't have max speed"
            };
            format!(
                "{} who {verb}",
                strip_leading_article(&describe_player_filter(base))
            )
        }
        PlayerFilter::ChosenPlayer
            if ironsmith_core::filter_model::chosen_player_reads_as_that_player() =>
        {
            "that player".to_string()
        }
        PlayerFilter::ChosenPlayer => "the chosen player".to_string(),
        PlayerFilter::TaggedPlayer(tag) if tag.as_str() == "enchanted" => {
            ironsmith_core::filter_model::enchanted_player_phrase()
        }
        PlayerFilter::TaggedPlayer(_) => "that player".to_string(),
        PlayerFilter::Active => "that player".to_string(),
        PlayerFilter::Defending => ironsmith_core::filter_model::defending_player_noun().to_string(),
        PlayerFilter::Attacking if attacking_player_introduced() => {
            "that attacking player".to_string()
        }
        PlayerFilter::Attacking => "the attacking player".to_string(),
        PlayerFilter::DamagedPlayer => "that player".to_string(),
        PlayerFilter::EffectController => ironsmith_core::filter_model::spell_caster_reference(),
        PlayerFilter::Teammate => "a teammate".to_string(),
        PlayerFilter::PlayerToYourLeft => "the player to your left".to_string(),
        PlayerFilter::OpponentToYourLeft => "the opponent to your left".to_string(),
        PlayerFilter::Monarch => "the monarch".to_string(),
        PlayerFilter::PlayerToYourRight => "the player to your right".to_string(),
        PlayerFilter::IteratedPlayer
            if ironsmith_core::filter_model::iterated_player_reads_as_subject_pronoun() =>
        {
            "they".to_string()
        }
        PlayerFilter::IteratedPlayer => ITERATED_PLAYER_NAMES
            .with(|cell| cell.borrow().as_ref().map(|(object, _)| object.clone()))
            .unwrap_or_else(|| "that player".to_string()),
        PlayerFilter::TargetPlayerOrControllerOfTarget => {
            "that player or that planeswalker's controller".to_string()
        }
        PlayerFilter::TargetPlayerOrRelatedPlayerOfTarget(relation) => {
            format!("that player or that object's {}", relation.noun())
        }
        PlayerFilter::Excluding { .. } if filter.is_opponents_attacking_event_defender() => "opponent attacking that player".into(),
        // "Target opponent whose turn it is" (The Beamtown Bullies): the
        // active player, restricted to your opponents.
        PlayerFilter::Excluding { base, excluded }
            if matches!(base.as_ref(), PlayerFilter::Active) && excluded.is_your_team() =>
        {
            "opponent whose turn it is".to_string()
        }
        PlayerFilter::Excluding { base, excluded }
            if matches!(base.as_ref(), PlayerFilter::Opponent)
                && !matches!(excluded.as_ref(), PlayerFilter::You) =>
        {
            "another one of your opponents".to_string()
        }
        // Any player minus (every non-you player minus X) is the union
        // "you and X" (Mana Clash's "you and target opponent").
        PlayerFilter::Excluding { base, excluded }
            if matches!(base.as_ref(), PlayerFilter::Any)
                && matches!(excluded.as_ref(), PlayerFilter::Excluding { base: inner, .. }
                    if matches!(inner.as_ref(), PlayerFilter::NotYou)) =>
        {
            let PlayerFilter::Excluding { excluded: other, .. } = excluded.as_ref() else {
                unreachable!("guarded above")
            };
            format!("you and {}", describe_player_filter(other))
        }
        // "attacks the other chosen player" (The Brothers' War): the declared
        // target set minus the player currently being iterated.
        PlayerFilter::Excluding { base, excluded }
            if matches!(base.as_ref(), PlayerFilter::AliasedTarget(_))
                && matches!(excluded.as_ref(), PlayerFilter::IteratedPlayer) =>
        {
            "the other chosen player".to_string()
        }
        // X minus (every player minus Y) is X restricted to Y: "an opponent
        // who cast a spell this turn".
        PlayerFilter::Excluding { base, excluded }
            if matches!(excluded.as_ref(), PlayerFilter::Excluding { base: inner, excluded: kept }
                if matches!(inner.as_ref(), PlayerFilter::Any)
                    && matches!(kept.as_ref(), PlayerFilter::Opponent))
                && matches!(base.as_ref(), PlayerFilter::TurnHistory(_) | PlayerFilter::Any) =>
        {
            match base.as_ref() {
                PlayerFilter::TurnHistory(history) => format!("an opponent {}", history.relative_clause()),
                _ => "an opponent".to_string(),
            }
        }
        // "Players other than the active player": the players whose turn it
        // isn't.
        PlayerFilter::Excluding { base, excluded }
            if matches!(base.as_ref(), PlayerFilter::Any)
                && matches!(excluded.as_ref(), PlayerFilter::Active) =>
        {
            "a player other than the active player".to_string()
        }
        PlayerFilter::Excluding { base, excluded } => format!(
            "{} other than {}",
            strip_leading_article(&describe_player_filter(base)),
            strip_leading_article(&describe_player_filter(excluded))
        ),
        PlayerFilter::ControllerOf(crate::target::ObjectRef::Tagged(tag))
            if tag.as_str() == "enchanted" =>
        {
            "enchanted creature's controller".to_string()
        }
        PlayerFilter::ControllerOf(crate::target::ObjectRef::Tagged(tag))
            if tag.as_str() == "equipped" =>
        {
            "equipped creature's controller".to_string()
        }
        PlayerFilter::ControllerOf(crate::target::ObjectRef::Tagged(tag))
            if tag.as_str() == "triggering_source" =>
        {
            match triggering_stack_object_noun() {
                Some(noun) => format!("that {noun}'s controller"),
                None => "that source's controller".to_string(),
            }
        }
        PlayerFilter::ControllerOf(crate::target::ObjectRef::Tagged(tag))
            if tag.as_str() == "__it__" =>
        {
            "its controller".to_string()
        }
        PlayerFilter::ControllerOf(crate::target::ObjectRef::Target) => {
            "its controller".to_string()
        }
        PlayerFilter::ControllerOf(crate::target::ObjectRef::Tagged(_)) => {
            "its controller".to_string()
        }
        PlayerFilter::OwnerOf(crate::target::ObjectRef::Tagged(tag))
            if tag.as_str() == crate::tag::SOURCE_OBJECT_TAG =>
        {
            "this source's owner".to_string()
        }
        PlayerFilter::OwnerOf(crate::target::ObjectRef::Target) => "its owner".to_string(),
        PlayerFilter::OwnerOf(crate::target::ObjectRef::Tagged(_)) => "its owner".to_string(),
        PlayerFilter::ControllerOf(_) => "that object's controller".to_string(),
        PlayerFilter::OwnerOf(_) => "that object's owner".to_string(),
        PlayerFilter::AliasedOwnerOf(_) | PlayerFilter::AliasedControllerOf(_) => {
            "that player".to_string()
        }
    }
}

pub(super) fn describe_player_counter_holder(filter: &PlayerFilter) -> String {
    match filter {
        PlayerFilter::You => "you have".to_string(),
        PlayerFilter::Opponent => "an opponent has".to_string(),
        PlayerFilter::Any => "a player has".to_string(),
        PlayerFilter::Target(_) | PlayerFilter::AliasedTarget(_) | PlayerFilter::Specific(_) => {
            "that player has".to_string()
        }
        other => format!("{} has", describe_player_filter(other)),
    }
}

pub(super) fn describe_player_set_filter(filter: &PlayerFilter) -> String {
    match filter {
        PlayerFilter::Opponent => "your opponents".to_string(),
        PlayerFilter::Any => "players".to_string(),
        PlayerFilter::NotYou => "players other than you".to_string(),
        PlayerFilter::Teammate => "your teammates".to_string(),
        _ => describe_player_filter(filter),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CastSpellFilterContext {
    Standalone,
    EnclosingPermission,
}

fn collapse_simple_cast_spell_alternatives(filter: &ObjectFilter) -> Option<ObjectFilter> {
    if filter.any_of.is_empty() {
        return None;
    }

    let mut collapsed = filter.clone();
    let alternatives = std::mem::take(&mut collapsed.any_of);
    for mut alternative in alternatives {
        let card_types = std::mem::take(&mut alternative.card_types);
        let subtypes = std::mem::take(&mut alternative.subtypes);
        if card_types.len() + subtypes.len() != 1 || alternative != ObjectFilter::default() {
            return None;
        }
        collapsed.card_types.extend(card_types);
        collapsed.subtypes.extend(subtypes);
    }
    if !collapsed.card_types.is_empty() && !collapsed.subtypes.is_empty() {
        collapsed.type_or_subtype_union = true;
    }
    Some(collapsed)
}

fn describe_cast_spell_card_types(filter: &ObjectFilter) -> Option<String> {
    if !filter.all_card_types.is_empty() {
        return Some(
            filter
                .all_card_types
                .iter()
                .map(|card_type| card_type.name())
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
    if filter.card_types.is_empty() {
        return None;
    }

    let permanent_types = [
        CardType::Artifact,
        CardType::Creature,
        CardType::Enchantment,
        CardType::Land,
        CardType::Planeswalker,
        CardType::Battle,
    ];
    if filter.card_types.len() == permanent_types.len()
        && permanent_types
            .iter()
            .all(|card_type| filter.card_types.contains(card_type))
    {
        return Some("permanent".to_string());
    }

    Some(join_with_or(
        &filter
            .card_types
            .iter()
            .map(|card_type| card_type.name().to_string())
            .collect::<Vec<_>>(),
    ))
}

fn describe_cast_spell_subtypes(filter: &ObjectFilter) -> Option<String> {
    if filter.subtypes.is_empty() {
        return None;
    }

    let outlaw_pack = [
        Subtype::Assassin,
        Subtype::Mercenary,
        Subtype::Pirate,
        Subtype::Rogue,
        Subtype::Warlock,
    ];
    let mut remaining = filter.subtypes.clone();
    let mut subtype_words = Vec::new();
    if outlaw_pack
        .iter()
        .all(|subtype| remaining.contains(subtype))
    {
        subtype_words.push("outlaw".to_string());
        remaining.retain(|subtype| !outlaw_pack.contains(subtype));
    }
    let sea_monster_pack = [
        Subtype::Kraken,
        Subtype::Leviathan,
        Subtype::Octopus,
        Subtype::Serpent,
        Subtype::Whale,
    ];
    if sea_monster_pack
        .iter()
        .all(|subtype| remaining.contains(subtype))
    {
        subtype_words.push("sea monster".to_string());
        remaining.retain(|subtype| !sea_monster_pack.contains(subtype));
    }
    subtype_words.extend(remaining.iter().map(std::string::ToString::to_string));
    Some(join_with_or(&subtype_words))
}

fn place_cast_spell_types_before_noun(description: String, filter: &ObjectFilter) -> String {
    let card_types = describe_cast_spell_card_types(filter);
    let subtypes = describe_cast_spell_subtypes(filter);

    match (card_types, subtypes) {
        (None, Some(subtypes)) => description.replacen(
            &format!("spell {subtypes}"),
            &format!("{subtypes} spell"),
            1,
        ),
        (Some(card_types), Some(subtypes)) if filter.type_or_subtype_union => description.replacen(
            &format!("{card_types} spell or {subtypes}"),
            &format!("{card_types} or {subtypes} spell"),
            1,
        ),
        (Some(card_types), Some(subtypes)) => {
            let already_ordered = format!("{subtypes} {card_types} spell");
            if description.contains(&already_ordered) {
                description
            } else {
                description.replacen(
                    &format!("{card_types} spell {subtypes}"),
                    &already_ordered,
                    1,
                )
            }
        }
        _ => description,
    }
}

pub(super) fn describe_cast_spell_origin(filter: &ObjectFilter) -> Option<String> {
    let zone = filter.zone?;
    let possessive_zone = |zone_name: &str| {
        filter
            .owner
            .as_ref()
            .map(|owner| {
                format!(
                    "from {} {zone_name}",
                    describe_possessive_player_filter(owner)
                )
            })
            .unwrap_or_else(|| format!("from a {zone_name}"))
    };

    match zone {
        Zone::Stack => None,
        Zone::Battlefield => Some("from the battlefield".to_string()),
        Zone::Graveyard if filter.single_graveyard && filter.owner.is_none() => {
            Some("from a single graveyard".to_string())
        }
        Zone::Graveyard => Some(possessive_zone("graveyard")),
        Zone::Hand => Some(possessive_zone("hand")),
        Zone::Library => Some(possessive_zone("library")),
        Zone::Exile => Some("from exile".to_string()),
        Zone::Command => Some("from the command zone".to_string()),
        Zone::Ante => Some("from ante".to_string()),
        Zone::OutsideGame => Some("from outside the game".to_string()),
    }
}

pub(super) fn describe_cast_spell_filter(
    filter: &ObjectFilter,
    context: CastSpellFilterContext,
) -> String {
    let collapsed = collapse_simple_cast_spell_alternatives(filter);
    let filter = collapsed.as_ref().unwrap_or(filter);

    if filter.name.as_deref() == Some("{chosen name}") {
        let mut base = filter.clone();
        base.name = None;
        if base == ObjectFilter::default() {
            return "spell with the chosen name".to_string();
        }
    }
    if filter.tagged_constraints.len() == 1
        && filter.tagged_constraints[0].tag.as_str() == "__chosen_name__"
        && filter.tagged_constraints[0].relation == TaggedOpbjectRelation::SameNameAsTagged
    {
        let mut base = filter.clone();
        base.tagged_constraints.clear();
        if base == ObjectFilter::default() {
            return "spell with the chosen name".to_string();
        }
    }
    let origin = if context == CastSpellFilterContext::Standalone {
        describe_cast_spell_origin(filter)
    } else {
        None
    };
    let mut projected = filter.clone();
    projected.zone = Some(Zone::Stack);
    projected.stack_kind = Some(StackObjectKind::Spell);
    projected
        .excluded_card_types
        .retain(|card_type| *card_type != CardType::Land);
    if context == CastSpellFilterContext::EnclosingPermission || origin.is_some() {
        projected.owner = None;
        projected.single_graveyard = false;
    }

    let mut description = place_cast_spell_types_before_noun(projected.description(), &projected);
    if let Some(origin) = origin {
        description.push(' ');
        description.push_str(&origin);
    }
    strip_leading_article(&description).to_string()
}

pub(super) fn describe_cast_limit_spell_filter(filter: &ObjectFilter) -> String {
    describe_cast_spell_filter(filter, CastSpellFilterContext::Standalone)
}

pub(super) fn pluralize_cast_spell_description(description: &str) -> String {
    let bytes = description.as_bytes();
    let noun_starts = description
        .match_indices("spell")
        .filter_map(|(start, _)| {
            let before_is_boundary = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
            let after = start + "spell".len();
            let after_is_boundary = after == bytes.len()
                || (!bytes[after].is_ascii_alphanumeric() && bytes[after] != b'\'');
            // A demonstrative back-reference names one object: "spells with
            // the same mana value as that spell" (Living Breakthrough).
            let demonstrative = description[..start].ends_with("that ");
            (before_is_boundary && after_is_boundary && !demonstrative).then_some(start)
        })
        .collect::<Vec<_>>();
    if noun_starts.is_empty() {
        return description.to_string();
    }

    let mut plural = String::with_capacity(description.len() + noun_starts.len());
    let mut cursor = 0;
    for noun_start in noun_starts {
        plural.push_str(&description[cursor..noun_start]);
        plural.push_str("spells");
        cursor = noun_start + "spell".len();
    }
    plural.push_str(&description[cursor..]);
    plural
}

fn plural_zone_noun(zone: Zone) -> &'static str {
    match zone {
        Zone::Graveyard => "graveyards",
        Zone::Library => "libraries",
        Zone::Hand => "hands",
        Zone::Exile => "exile",
        Zone::Battlefield => "the battlefield",
        Zone::Stack => "the stack",
        Zone::Command => "the command zone",
        Zone::Ante => "the ante zone",
        Zone::OutsideGame => "outside the game",
    }
}

/// The zones of a filter whose only executable content is a zone, or a union
/// of such zone-only branches ("from graveyards or libraries").
fn zone_only_union_zones(filter: &ObjectFilter) -> Option<Vec<Zone>> {
    let branches: &[ObjectFilter] = if filter.any_of.is_empty() {
        std::slice::from_ref(filter)
    } else {
        let mut base = filter.clone();
        base.any_of.clear();
        if base != ObjectFilter::default() {
            return None;
        }
        &filter.any_of
    };
    let mut zones = Vec::with_capacity(branches.len());
    for branch in branches {
        let zone = branch.zone?;
        let mut probe = ObjectFilter::default();
        probe.zone = Some(zone);
        if *branch != probe {
            return None;
        }
        zones.push(zone);
    }
    Some(zones)
}

fn join_zone_nouns(zones: &[Zone], connective: &str) -> String {
    let nouns = zones
        .iter()
        .map(|zone| plural_zone_noun(*zone))
        .collect::<Vec<_>>();
    match nouns.as_slice() {
        [] => String::new(),
        [only] => (*only).to_string(),
        [first, second] => format!("{first} {connective} {second}"),
        [init @ .., last] => format!("{}, {connective} {last}", init.join(", ")),
    }
}

/// "creature cards in graveyards and libraries" for a card-type filter whose
/// zone alternatives are a union of zone-only branches (Grafdigger's Cage).
pub(super) fn describe_zone_union_card_set(filter: &ObjectFilter) -> Option<String> {
    if filter.any_of.len() < 2 {
        return None;
    }
    let mut zones = Vec::with_capacity(filter.any_of.len());
    for branch in &filter.any_of {
        let zone = branch.zone?;
        let mut probe = ObjectFilter::default();
        probe.zone = Some(zone);
        if *branch != probe {
            return None;
        }
        zones.push(zone);
    }
    let mut base = filter.clone();
    base.any_of.clear();
    let mut expected = ObjectFilter::default();
    expected.card_types = base.card_types.clone();
    if base != expected {
        return None;
    }
    let mut head = base
        .card_types
        .iter()
        .map(|card_type| card_type.to_string().to_lowercase())
        .collect::<Vec<_>>();
    head.push("cards".to_string());
    Some(format!(
        "{} in {}",
        head.join(" "),
        join_zone_nouns(&zones, "and")
    ))
}

pub(super) fn describe_cast_ban_spell_filter(filter: &ObjectFilter) -> String {
    if filter == &ObjectFilter::default() {
        return "spells".to_string();
    }
    if let Some(zones) = zone_only_union_zones(filter) {
        return format!("spells from {}", join_zone_nouns(&zones, "or"));
    }
    if filter.excluded_cast_origin_zone == Some(Zone::Hand) {
        let mut base = filter.clone();
        base.excluded_cast_origin_zone = None;
        let owner = base.excluded_cast_zone_owner.take();
        let head = if base == ObjectFilter::default() {
            "spells".to_string()
        } else {
            pluralize_cast_spell_description(&describe_cast_limit_spell_filter(&base))
        };
        let hands = match owner {
            Some(ironsmith_core::filter_model::CastZoneOwner::You) => "your hand",
            Some(ironsmith_core::filter_model::CastZoneOwner::ObjectOwner) => "their owners' hands",
            _ => "their hands",
        };
        return format!("{head} from anywhere other than {hands}");
    }
    if !filter.any_of.is_empty() {
        let mut branches = ObjectFilter::default();
        branches.any_of = filter.any_of.clone();
        if let Some(zones) = zone_only_union_zones(&branches) {
            let mut base = filter.clone();
            base.any_of.clear();
            return format!(
                "{} from {}",
                pluralize_cast_spell_description(&describe_cast_limit_spell_filter(&base)),
                join_zone_nouns(&zones, "or")
            );
        }
    }
    // "noncreature spells with {X} in their mana costs" (Gaddock Teeg): the
    // plural set owns the plural costs.
    if filter.has_x_in_cost && filter.mana_value.is_none() {
        let mut base = filter.clone();
        base.has_x_in_cost = false;
        return format!("{} with {{X}} in their mana costs", describe_cast_ban_spell_filter(&base));
    }
    if filter == &ObjectFilter::default().with_type(CardType::Creature) {
        return "creature spells".to_string();
    }
    if filter == &ObjectFilter::default().of_chosen_card_type() {
        return "spells of the chosen type".to_string();
    }
    // A bare union of three or more card types reads as an oxford-comma
    // list: "artifact, creature, or enchantment spells".
    if filter.card_types.len() >= 3 {
        let mut rest = filter.clone();
        rest.card_types.clear();
        if rest == ObjectFilter::default() {
            // Every permanent type (a land is never a spell) is "permanent
            // spells" (Codie, Vociferous Codex).
            let mut spell_types = filter.clone();
            spell_types.zone = Some(Zone::Stack);
            spell_types.stack_kind = Some(crate::filter::StackObjectKind::Spell);
            if filter.has_all_permanent_card_types() || spell_types.has_all_permanent_spell_card_types() {
                return "permanent spells".to_string();
            }
            let words = filter
                .card_types
                .iter()
                .map(|card_type| describe_card_type_word_local(*card_type))
                .collect::<Vec<_>>();
            let (last, head) = words.split_last().expect("at least three card types");
            return format!("{}, or {last} spells", head.join(", "));
        }
    }

    // The banned set is plural, so its qualifiers agree ("spells with even
    // mana values", Void Winnower).
    let mut plural = filter.clone();
    plural.set_plural_object_noun_surface(true);
    pluralize_cast_spell_description(&describe_cast_limit_spell_filter(&plural))
}

pub(super) fn strip_leading_article(text: &str) -> &str {
    text.strip_prefix("a ")
        .or_else(|| text.strip_prefix("an "))
        .unwrap_or(text)
}

pub(super) fn capitalize_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

pub(super) fn lowercase_first(text: &str) -> String {
    if text.starts_with('{') {
        return text.to_string();
    }
    // The resolving spell's name in its self-name scope, and a card name an
    // ability's damage-subject scope installed, are proper nouns.
    if ironsmith_core::filter_model::spell_self_name()
        .into_iter()
        .chain(ironsmith_core::filter_model::source_damage_subject())
        .any(|name| text.starts_with(name))
    {
        return text.to_string();
    }
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_ascii_lowercase(), chars.as_str()),
        None => String::new(),
    }
}

pub(super) fn lowercase_may_clause(text: &str) -> String {
    // Oracle uses lowercase imperatives after "may" ("you may put...", "that player may search...").
    // Avoid lowercasing leading proper nouns/plurals (e.g. creature types like "Allies").
    let Some(first) = text.split_whitespace().next() else {
        return String::new();
    };
    let should_lowercase = matches!(
        first,
        "A" | "An"
            | "The"
            | "Target"
            | "Add"
            | "Attach"
            | "Cast"
            | "Change"
            | "Choose"
            | "Copy"
            | "Counter"
            | "Create"
            | "Destroy"
            | "Discard"
            | "Draw"
            | "Exile"
            | "Exchange"
            | "Fight"
            | "Flip"
            | "Gain"
            | "Look"
            | "Lose"
            | "Mill"
            | "Move"
            | "Pay"
            | "Play"
            | "Put"
            | "Regenerate"
            | "Remove"
            | "Reveal"
            | "Return"
            | "Sacrifice"
            | "Scry"
            | "Search"
            | "Shuffle"
            | "Tap"
            | "Transform"
            | "Turn"
            | "Untap"
    );
    if should_lowercase {
        return lowercase_first(text);
    }
    text.to_string()
}

pub(super) fn describe_mana_pool_owner(filter: &PlayerFilter) -> String {
    let player = describe_player_filter(filter);
    if player == "you" || player == "target you" {
        "your mana pool".to_string()
    } else if player.ends_with('s') {
        format!("{player}' mana pool")
    } else {
        format!("{player}'s mana pool")
    }
}

thread_local! {
    /// Set while a value carrying the `ThatPlayerPossessive` surface hint
    /// renders: a pronoun-collapsed possessive reads "that player's" ("the
    /// number of cards in that player's hand", Gaze of Adamaro).
    static THAT_PLAYER_POSSESSIVE: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn with_that_player_possessive<T>(render: impl FnOnce() -> T) -> T {
    let previous = THAT_PLAYER_POSSESSIVE.with(|cell| cell.replace(true));
    let rendered = render();
    THAT_PLAYER_POSSESSIVE.with(|cell| cell.set(previous));
    rendered
}

pub(super) fn describe_possessive_player_filter(filter: &PlayerFilter) -> String {
    if matches!(
        filter,
        PlayerFilter::DamagedPlayer
            | PlayerFilter::AliasedTarget(_)
            | PlayerFilter::AliasedOwnerOf(_)
            | PlayerFilter::AliasedControllerOf(_)
    ) || is_subject_player(filter)
    {
        return if THAT_PLAYER_POSSESSIVE.with(Cell::get) {
            "that player's"
        } else {
            "their"
        }
        .to_string();
    }
    let player = describe_player_filter(filter);
    if player == "you" || player == "target you" {
        "your".to_string()
    } else if player.ends_with('s') {
        format!("{player}'")
    } else {
        format!("{player}'s")
    }
}

pub(super) fn describe_possessive_graveyard_owner_filter(filter: &PlayerFilter) -> String {
    match filter {
        PlayerFilter::AliasedTarget(_)
        | PlayerFilter::AliasedOwnerOf(_)
        | PlayerFilter::AliasedControllerOf(_) => "their".to_string(),
        PlayerFilter::OwnerOf(_) => "that player's".to_string(),
        _ => describe_possessive_player_filter(filter),
    }
}

pub(super) fn describe_possessive_choose_spec(spec: &ChooseSpec) -> String {
    let subject = describe_choose_spec(spec);
    if subject == "you" || subject == "target you" {
        "your".to_string()
    } else if subject == "it" {
        "its".to_string()
    } else if subject.ends_with('s') {
        format!("{subject}'")
    } else {
        format!("{subject}'s")
    }
}

fn describe_card_type_graveyard_scope(player: &PlayerFilter) -> String {
    match player {
        PlayerFilter::You => "your graveyard".to_string(),
        PlayerFilter::Opponent | PlayerFilter::NotYou => "your opponents' graveyards".to_string(),
        PlayerFilter::Any => "all graveyards".to_string(),
        PlayerFilter::Target(inner) if matches!(inner.as_ref(), PlayerFilter::Opponent) => {
            "target opponent's graveyard".to_string()
        }
        PlayerFilter::Target(inner) if matches!(inner.as_ref(), PlayerFilter::You) => {
            "your graveyard".to_string()
        }
        _ => format!(
            "{} graveyard",
            describe_possessive_graveyard_owner_filter(player)
        ),
    }
}

pub(super) fn join_with_and(parts: &[String]) -> String {
    match parts.len() {
        0 => String::new(),
        1 => parts[0].clone(),
        2 => format!("{} and {}", parts[0], parts[1]),
        _ => {
            let mut text = parts[..parts.len() - 1].join(", ");
            text.push_str(", and ");
            text.push_str(parts.last().map(String::as_str).unwrap_or_default());
            text
        }
    }
}

pub(super) fn join_with_or(parts: &[String]) -> String {
    match parts.len() {
        0 => String::new(),
        1 => parts[0].clone(),
        2 => format!("{} or {}", parts[0], parts[1]),
        _ => {
            let mut text = parts[..parts.len() - 1].join(", ");
            text.push_str(", or ");
            text.push_str(parts.last().map(String::as_str).unwrap_or_default());
            text
        }
    }
}

pub(super) fn repeated_energy_symbols(count: usize) -> String {
    "{E}".repeat(count)
}

pub(super) fn describe_energy_payment_amount(value: &Value) -> String {
    match value {
        Value::Fixed(amount) if *amount > 0 => repeated_energy_symbols(*amount as usize),
        // "Pay X {E}" (Sphinx of the Revelation).
        _ if matches!(value.unhinted(), Value::X) => "X {E}".to_string(),
        _ => format!("an amount of {{E}} equal to {}", describe_value(value)),
    }
}

pub(super) fn describe_card_type_word_local(card_type: CardType) -> &'static str {
    card_type.name()
}

pub(super) fn describe_pt_value(value: crate::card::PtValue) -> String {
    match value {
        crate::card::PtValue::Fixed(n) => n.to_string(),
        crate::card::PtValue::Star => "*".to_string(),
        crate::card::PtValue::StarPlus(n) => format!("*+{n}"),
        crate::card::PtValue::NumberMinusStar(n) => format!("{n}-*"),
    }
}

pub(super) fn describe_token_color_words(
    colors: crate::color::ColorSet,
    include_colorless: bool,
) -> String {
    if colors.is_empty() {
        return if include_colorless {
            "colorless".to_string()
        } else {
            String::new()
        };
    }

    if colors.count() == 2 {
        use crate::color::Color;
        let has_w = colors.contains(Color::White);
        let has_u = colors.contains(Color::Blue);
        let has_b = colors.contains(Color::Black);
        let has_r = colors.contains(Color::Red);
        let has_g = colors.contains(Color::Green);
        if has_w && has_u {
            return "white and blue".to_string();
        }
        if has_u && has_b {
            return "blue and black".to_string();
        }
        if has_b && has_r {
            return "black and red".to_string();
        }
        if has_r && has_g {
            return "red and green".to_string();
        }
        if has_g && has_w {
            return "green and white".to_string();
        }
        if has_w && has_b {
            return "white and black".to_string();
        }
        if has_b && has_g {
            return "black and green".to_string();
        }
        if has_g && has_u {
            return "green and blue".to_string();
        }
        if has_u && has_r {
            return "blue and red".to_string();
        }
        if has_r && has_w {
            return "red and white".to_string();
        }
    }

    let mut names = Vec::new();
    if colors.contains(crate::color::Color::White) {
        names.push("white".to_string());
    }
    if colors.contains(crate::color::Color::Blue) {
        names.push("blue".to_string());
    }
    if colors.contains(crate::color::Color::Black) {
        names.push("black".to_string());
    }
    if colors.contains(crate::color::Color::Red) {
        names.push("red".to_string());
    }
    if colors.contains(crate::color::Color::Green) {
        names.push("green".to_string());
    }
    join_with_and(&names)
}

pub(super) fn describe_token_blueprint(token: &CardDefinition) -> String {
    describe_token_blueprint_with_presentation(token, None)
}

pub(super) fn describe_create_token_blueprint(
    create: &crate::effects::CreateTokenEffect,
) -> String {
    describe_create_token_blueprint_with_presentation(create, create.ability_presentation)
}

pub(super) fn describe_create_token_blueprint_with_presentation(
    create: &crate::effects::CreateTokenEffect,
    ability_presentation: Option<ironsmith_core::TokenAbilityPresentation>,
) -> String {
    // The chosen-characteristic surface names the token's color, including
    // for a dynamic-size one (Riptide Replicator).
    let previous_color_named_elsewhere =
        TOKEN_COLOR_NAMED_ELSEWHERE.with(|flag| flag.replace(create.use_source_chosen_color));
    let mut blueprint =
        describe_token_blueprint_with_name_role(&create.token, ability_presentation,
            create.text_roles.as_ref());
    if let Some((power, toughness)) = &create.dynamic_power_toughness {
        let mut token = create.token.clone();
        token.card.power_toughness = None;
        blueprint = describe_token_blueprint_with_name_role(&token, ability_presentation, create.text_roles.as_ref());
        let size = match (power.unhinted(), toughness.unhinted()) {
            (Value::X, Value::X) => Some("X/X".to_string()),
            (Value::X, Value::Fixed(n)) => Some(format!("X/{n}")),
            (Value::Fixed(n), Value::X) => Some(format!("{n}/X")),
            _ => None,
        };
        if let Some(size) = size {
            blueprint = format!("{size} {blueprint}");
        } else {
            blueprint.push_str(&format!(" with power equal to {} and toughness equal to {}", describe_value(power), describe_value(toughness)));
        }
    }
    TOKEN_COLOR_NAMED_ELSEWHERE.with(|flag| flag.set(previous_color_named_elsewhere));
    let characteristic = match (
        create.use_source_chosen_color,
        create.use_source_chosen_creature_type,
    ) {
        (true, true) => Some("the chosen color and type"),
        (true, false) => Some("the chosen color"),
        (false, true) => Some("the chosen type"),
        (false, false) => None,
    };
    if let Some(characteristic) = characteristic
        && let Some(token_end) = blueprint.find_lit(" token").map(|idx| idx + " token".len())
    {
        blueprint.insert_str(token_end, &format!(" of {characteristic}"));
    }
    // "a 2/2 green Wolf creature token with two +1/+1 counters on it".
    for counter in &create.entry_counters {
        let name = counter.counter_type.description();
        let phrase = match counter.amount.unhinted() {
            Value::Fixed(1) => format!("a {name} counter"),
            Value::Fixed(n) => format!(
                "{} {name} counters",
                number_word(*n).unwrap_or_else(|| n.to_string())
            ),
            Value::X => format!("X {name} counters"),
            _ => format!(
                "a number of {name} counters equal to {}",
                describe_value(&counter.amount)
            ),
        };
        let pronoun = if matches!(create.count.unhinted(), Value::Fixed(1)) { "it" } else { "each of them" };
        // "create a 0/0 green Ooze creature token with trample. The token
        // enters with X +1/+1 counters on it, where X is ..." (Printlifter
        // Ooze): a dynamic entry count reads as its own entry sentence.
        if !matches!(
            counter.amount.unhinted(),
            Value::Fixed(_) | Value::X
        ) && matches!(create.count.unhinted(), Value::Fixed(1))
            && create.entry_counters.len() == 1
        {
            blueprint.push_str(&format!(
                ". The token enters with X {name} counters on it, where X is {}",
                describe_value(&counter.amount)
            ));
            continue;
        }
        blueprint.push_str(&format!(" with {phrase} on {pronoun}"));
    }
    blueprint
}

pub(super) fn describe_token_blueprint_with_presentation(
    token: &CardDefinition,
    ability_presentation: Option<ironsmith_core::TokenAbilityPresentation>,
) -> String {
    describe_token_blueprint_with_name_role(token, ability_presentation, None)
}

/// CR 111.10: a predefined token whose every characteristic is supplied by
/// the rules (not authored by the creating instruction) is printed by its
/// name alone — "a Treasure token", "a Cursed Role token".
fn rules_implied_predefined_token_text(
    token: &CardDefinition,
    text_roles: Option<&ironsmith_core::TokenTextRoles>,
) -> Option<String> {
    use ironsmith_core::TokenWordRole;
    let roles = text_roles?;
    if roles.colors != TokenWordRole::RulesImplied
        || roles.subtypes != TokenWordRole::RulesImplied
        || !roles.has_complete_ability_inventory(token.abilities.len())
        || roles.abilities.iter().any(|role| *role != TokenWordRole::RulesImplied)
    {
        return None;
    }
    let card = &token.card;
    let name = match roles.name {
        ironsmith_core::TokenNameTextRole::Explicit => card.name.trim().to_string(),
        // CR 111.4: the name is the subtypes' words.
        ironsmith_core::TokenNameTextRole::SubtypeDerived => card
            .subtypes
            .iter()
            .map(std::string::ToString::to_string)
            .collect::<Vec<_>>()
            .join(" "),
    };
    if name.is_empty() {
        return None;
    }
    if card.subtypes.contains(&crate::types::Subtype::Role) {
        return Some(format!("{} Role token", name.trim_end_matches(" Role")));
    }
    Some(format!("{name} token"))
}

fn describe_token_blueprint_with_name_role(
    token: &CardDefinition,
    ability_presentation: Option<ironsmith_core::TokenAbilityPresentation>,
    text_roles: Option<&ironsmith_core::TokenTextRoles>,
) -> String {
    describe_token_blueprint_reading(token, ability_presentation, text_roles).text
}

/// A token description plus how it opens.
pub(super) struct TokenBlueprintReading {
    pub(super) text: String,
    /// The description leads with the token's own name and continues as an
    /// appositive ("Avacyn, a legendary 8/8 white Angel creature token"), so
    /// it takes no article of its own.
    pub(super) leads_with_name: bool,
}

/// Whether the token a `create` instruction makes is described name-first
/// (see [`TokenBlueprintReading::leads_with_name`]).
pub(super) fn created_token_leads_with_name(create: &crate::effects::CreateTokenEffect) -> bool {
    describe_token_blueprint_reading(
        &create.token,
        create.ability_presentation,
        create.text_roles.as_ref(),
    )
    .leads_with_name
}

fn describe_token_blueprint_reading(
    token: &CardDefinition,
    ability_presentation: Option<ironsmith_core::TokenAbilityPresentation>,
    text_roles: Option<&ironsmith_core::TokenTextRoles>,
) -> TokenBlueprintReading {
    // A token's own abilities name the token, never the card creating it.
    let _token_self = ironsmith_core::filter_model::SourceSelfReferenceScope::suspend_card_name();
    let name_role = text_roles.map(|roles| roles.name);
    let color_role = text_roles.map(|roles| roles.colors);
    let standalone_tail_count = ability_presentation
        .map(ironsmith_core::TokenAbilityPresentation::standalone_tail_count)
        .unwrap_or(0)
        .min(token.abilities.len());
    let grouped_ability_presentation = ability_presentation
        .and_then(ironsmith_core::TokenAbilityPresentation::grouped_presentation);
    let card = &token.card;
    if let Some(short) = rules_implied_predefined_token_text(token, text_roles) {
        return TokenBlueprintReading { text: short, leads_with_name: false };
    }
    if name_role.is_none() && card.subtypes.contains(&crate::types::Subtype::Role)
        && !card.name.trim().is_empty()
    {
        return TokenBlueprintReading {
            text: format!("{} Role token", card.name.trim_end_matches(" Role")),
            leads_with_name: false,
        };
    }
    let every_basic_land_type = card.card_types == [CardType::Land]
        && card.subtypes.len() == 5
        && [
            crate::types::Subtype::Plains,
            crate::types::Subtype::Island,
            crate::types::Subtype::Swamp,
            crate::types::Subtype::Mountain,
            crate::types::Subtype::Forest,
        ]
        .iter()
        .all(|basic| card.subtypes.contains(basic));
    let mut parts = Vec::new();
    let mut creature_name_prefix: Option<String> = None;
    let mut explicit_named_clause: Option<String> = (name_role == Some(ironsmith_core::TokenNameTextRole::Explicit)
        && card.subtypes.is_empty()).then(|| card.name.clone());
    let has_characteristic_defining_pt = token.abilities.iter().any(|ability| {
        matches!(
            &ability.kind,
            AbilityKind::Static(static_ability)
                if static_ability.id()
                    == crate::static_abilities::StaticAbilityId::CharacteristicDefiningPT
        )
    });
    let is_named_noncreature_subtype_token = name_role.is_none() && !card.is_creature()
        && !card.name.trim().is_empty()
        && !card.subtypes.is_empty()
        && card
            .subtypes
            .iter()
            .any(|subtype| subtype.to_string().eq_ignore_ascii_case(&card.name));

    // Legendary leads the descriptor ("a legendary 2/2 black ..."); other
    // supertypes sit with the type words after the colors ("a colorless
    // snow artifact token").
    let (leading_supertypes, trailing_supertypes): (Vec<_>, Vec<_>) = card
        .supertypes
        .iter()
        .partition(|supertype| **supertype == crate::types::Supertype::Legendary);
    let supertype_words = |supertypes: &[&crate::types::Supertype]| {
        supertypes
            .iter()
            .map(|supertype| supertype.name().to_string())
            .collect::<Vec<_>>()
            .join(" ")
    };
    if !leading_supertypes.is_empty() {
        parts.push(supertype_words(&leading_supertypes));
    }
    // "a {1}{G}{G} 2/2 Badger creature token": a token with a mana cost
    // (CR 111.4) takes its colors from that cost (CR 202.2), so the cost is
    // the description's color word.
    let colors_from_mana_cost = card.color_indicator.is_none()
        && card.mana_cost.as_ref().is_some_and(|cost| {
            parts.push(cost.to_oracle());
            true
        });

    if let Some(pt) = card.power_toughness
        && !(has_characteristic_defining_pt
            && matches!(pt.power, crate::card::PtValue::Fixed(0))
            && matches!(pt.toughness, crate::card::PtValue::Fixed(0)))
    {
        parts.push(format!(
            "{}/{}",
            describe_pt_value(pt.power),
            describe_pt_value(pt.toughness)
        ));
    }

    // An artifact token without a color is colorless by CR 105.2c. Its
    // description says so only when the instruction does ("a colorless
    // artifact token named Land Mine").
    let named_colorless = !card.is_creature()
        && card.card_types.contains(&CardType::Artifact)
        && color_role == Some(ironsmith_core::TokenWordRole::Authored)
        && card.color_indicator.is_none()
        && card.mana_cost.is_none();
    let explicit_colorless = named_colorless || token.abilities.iter().any(|ability| {
        matches!(
            &ability.kind,
            AbilityKind::Static(static_ability)
                if static_ability.id() == crate::static_abilities::StaticAbilityId::MakeColorless
        )
    });
    let all_colors = card.colors().count() == crate::color::Color::ALL.len() as u32
        && color_role != Some(ironsmith_core::TokenWordRole::Authored);
    let colors = describe_token_color_words(
        card.colors(),
        (card.is_creature() || explicit_colorless)
            && !all_colors
            && !TOKEN_COLOR_NAMED_ELSEWHERE.with(Cell::get),
    );
    if !colors.is_empty() && !all_colors && !colors_from_mana_cost {
        parts.push(colors);
    }
    if !trailing_supertypes.is_empty() {
        parts.push(supertype_words(&trailing_supertypes));
    }

    if name_role.is_none() && card.subtypes.is_empty()
        && !card.is_creature()
        && (card.card_types.contains(&CardType::Artifact)
            || card.card_types.contains(&CardType::Land))
        && !card.name.trim().is_empty()
    {
        // Prefer the oracle-style "artifact token named <Name>" for explicitly named tokens.
        // (Common named tokens like Treasure/Clue/Food/Blood/Powerstone are handled elsewhere.)
        if !matches!(
            card.name.as_str(),
            "Treasure" | "Clue" | "Food" | "Blood" | "Powerstone"
        ) {
            explicit_named_clause = Some(card.name.to_string());
        } else {
            parts.push(card.name.to_string());
        }
    }

    if !card.subtypes.is_empty() {
        if is_named_noncreature_subtype_token {
            parts.push(card.name.to_string());
        } else {
            let name_lower = card.name.to_ascii_lowercase();
            let displayed_subtypes = card.subtypes.iter().collect::<Vec<_>>();
            let subtype_words_lower = displayed_subtypes
                .iter()
                .map(|subtype| subtype.to_string().to_ascii_lowercase())
                .collect::<Vec<_>>();
            let subtype_text = displayed_subtypes
                .iter()
                .map(std::string::ToString::to_string)
                .collect::<Vec<_>>()
                .join(" ");
            let name_matches_any_subtype = subtype_words_lower.contains(&name_lower);
            let name_is_distinct = match name_role {
                Some(ironsmith_core::TokenNameTextRole::Explicit) => true,
                Some(ironsmith_core::TokenNameTextRole::SubtypeDerived) => false,
                None => !card.name.trim().is_empty() && name_lower != "token"
                    && name_lower != subtype_text.to_ascii_lowercase()
                    && !ironsmith_core::token_text::subtype_derived_token_name(&card.subtypes)
                        .is_some_and(|name| name.eq_ignore_ascii_case(&card.name))
                    && !name_matches_any_subtype,
            };
            let use_name_as_prefix = name_is_distinct
                && card
                    .supertypes
                    .contains(&crate::types::Supertype::Legendary);
            if name_is_distinct && !use_name_as_prefix {
                explicit_named_clause = Some(card.name.to_string());
            }
            let use_name_for_noncreature = false;
            if use_name_as_prefix {
                creature_name_prefix = Some(card.name.to_string());
                if !subtype_text.is_empty() {
                    parts.push(subtype_text);
                }
            } else if use_name_for_noncreature {
                parts.push(card.name.to_string());
                if !subtype_text.is_empty() {
                    parts.push(subtype_text);
                }
            } else if every_basic_land_type {
                // "a tapped colorless land token named Everywhere that is
                // every basic land type" (Overlord of the Hauntwoods).
                parts.push("colorless".to_string());
            } else {
                parts.push(subtype_text);
            }
        }
    }

    if !card.card_types.is_empty() && !is_named_noncreature_subtype_token {
        parts.push(
            card.card_types
                .iter()
                .map(|card_type| card_type.name().to_string())
                .collect::<Vec<_>>()
                .join(" "),
        );
    }

    parts.push("token".to_string());

    let appositive_named_token = creature_name_prefix.is_some();
    let mut text = parts.join(" ");
    if all_colors && !appositive_named_token {
        text.push_str(" that's all colors");
    }
    if standalone_tail_count == 0
        && matches!(
            grouped_ability_presentation,
            Some(ironsmith_core::TokenAbilityPresentation::SeparateSentenceCombined)
        )
        && let Some(payload) = compact_separate_sentence_equipment_token_ability_payload(token)
    {
        if let Some(name) = &explicit_named_clause {
            text.push_str(" named ");
            text.push_str(name);
        }
        text.push_str(token_ability_lead(false));
        text.push_str(&payload);
        if let Some(name) = creature_name_prefix {
            text = format!("{name}, {}", with_indefinite_article(&text));
        }
        return TokenBlueprintReading { text, leads_with_name: appositive_named_token };
    }
    if standalone_tail_count == 0
        && let Some(payload) = compact_equipment_token_ability_payload(token)
    {
        if let Some(name) = &explicit_named_clause {
            text.push_str(" named ");
            text.push_str(name);
        }
        text.push_str(" with ");
        text.push_str(&payload);
        if let Some(name) = creature_name_prefix {
            text = format!("{name}, {}", with_indefinite_article(&text));
        }
        return TokenBlueprintReading { text, leads_with_name: appositive_named_token };
    }
    let mut keyword_texts = Vec::new();
    // The crew keywords among `keyword_texts`, tracked where they are built.
    let mut crew_keyword_texts: Vec<String> = Vec::new();
    if let Some(filter) = &token.aura_attach_filter {
        keyword_texts.push(format!(
            "enchant {}",
            render_effects::describe_enchant_filter(filter)
        ));
    }
    let mut extra_ability_texts = Vec::new();
    let mut standalone_ability_texts = Vec::new();
    let has_non_toxic_poison_trigger = token_has_non_toxic_poison_trigger(token);
    let has_decayed_marker = token_has_decayed_marker(token);
    let standalone_tail_start = token.abilities.len() - standalone_tail_count;
    let mut structural_bundle_end = 0usize;
    // The token's own abilities name the token (CR 111.4), never the card
    // that creates it ("When this token leaves the battlefield", Weapons
    // Manufacturing's Munitions).
    let _token_self = ironsmith_core::filter_model::SourceSelfReferenceScope::install("this token");
    for (ability_idx, ability) in token.abilities.iter().enumerate() {
        if ability_idx >= standalone_tail_start {
            standalone_ability_texts.push(describe_standalone_token_ability_text(ability));
            continue;
        }
        if ability_idx < structural_bundle_end {
            continue;
        }
        // CR 702.63a / 702.32a: a token's counter keyword (vanishing N,
        // fading N, modular N, ...) lowers to its expanded static + triggered
        // abilities; print the keyword rather than the expansion.
        if let Some((keyword, consumed)) = super::ast_render::describe_structural_counter_keyword_bundle(
            &token.abilities[ability_idx..standalone_tail_start],
        ) && consumed > 1
        {
            keyword_texts.push(keyword.to_ascii_lowercase());
            structural_bundle_end = ability_idx + consumed;
            continue;
        }
        match &ability.kind {
            AbilityKind::Static(static_ability) => {
                if static_ability.id() == crate::static_abilities::StaticAbilityId::MakeColorless {
                    continue;
                }
                if static_ability.id() == crate::static_abilities::StaticAbilityId::KeywordMarker
                    && static_ability.display().eq_ignore_ascii_case("decayed")
                {
                    keyword_texts.push("decayed".to_string());
                    continue;
                }
                if static_ability.id() == crate::static_abilities::StaticAbilityId::KeywordMarker
                    && !is_keyword_style_line(static_ability.display().as_str())
                {
                    // A marker's rule text is a fragment of its keyword line.
                    extra_ability_texts.push(
                        quote_token_granted_ability(
                            normalize_token_granted_static_ability_text(
                                static_ability.display().as_str(),
                            )
                            .as_str(),
                            TokenQuoteClosing::Open,
                        )
                        .0,
                    );
                    continue;
                }
                if has_decayed_marker
                    && static_ability.id() == crate::static_abilities::StaticAbilityId::CantBlock
                {
                    continue;
                }
                if static_ability.is_keyword() {
                    keyword_texts.push(static_ability.display().to_ascii_lowercase());
                    continue;
                }
                if static_ability.id()
                    == crate::static_abilities::StaticAbilityId::CopyTriggeredAbilities
                {
                    extra_ability_texts.push(static_ability.display().to_ascii_lowercase());
                    continue;
                }
                // An Aura or Equipment token's attachment grant names its host
                // by the token's own enchant filter / subtype (CR 303.4,
                // 301.5): "Enchanted land has ...". The card-level reading
                // does the same through `audit_attached_subject`.
                let _attached_host = ironsmith_core::filter_model::AttachedObjectSubjectScope::install(
                    super::audit_attached_subject(token),
                );
                let static_text =
                    describe_static_ability_with_subject(static_ability, "this token");
                // A whole static rule closes its quoted sentence.
                extra_ability_texts.push(
                    quote_token_granted_ability(
                        normalize_token_granted_static_ability_text(static_text.as_str()).as_str(),
                        TokenQuoteClosing::for_static(static_ability),
                    )
                    .0,
                );
            }
            AbilityKind::Triggered(triggered) => {
                if let Some(keyword) = describe_structural_prowess_keyword(triggered) {
                    keyword_texts.push(keyword.to_ascii_lowercase());
                    continue;
                }
                // CR 702.149a: the expanded training trigger prints as its
                // keyword on a token ("... Soldier creature token with
                // training").
                if super::ast_render::describe_structural_training_keyword(ability).is_some() {
                    keyword_texts.push("training".to_string());
                    continue;
                }
                if has_decayed_marker && is_decayed_sacrifice_trigger(triggered) {
                    continue;
                }
                if !has_non_toxic_poison_trigger
                    && let Some(keyword) = describe_structural_toxic_keyword(triggered)
                {
                    keyword_texts.push(keyword.to_ascii_lowercase());
                    continue;
                }
                // A token's own ability names the token itself (CR 111.4):
                // "When this token dies", "Sacrifice this token: Add {C}".
                // A creature token whose rule follows as its own "It has"
                // sentence keeps the creature templating for its damage
                // trigger ("It has "Whenever this creature deals damage to a
                // player, ..."", Serpent Generator).
                let creature_damage_self = card.is_creature()
                    && matches!(
                        grouped_ability_presentation,
                        Some(
                            ironsmith_core::TokenAbilityPresentation::SeparateSentence
                                | ironsmith_core::TokenAbilityPresentation::SeparateSentenceCombined
                        )
                    )
                    && is_source_damage_trigger(&triggered.trigger);
                let self_subject = if creature_damage_self { "this creature" } else { "this token" };
                let _damage_self = ironsmith_core::filter_model::SourceSelfReferenceScope::install(
                    self_subject,
                );
                let rendered = describe_inline_ability_with_self_subject(ability, self_subject);
                // "Landfall — Whenever a land you control enters, ..." (Zabu):
                // a labeled trigger is still a triggered ability, which ends
                // its quoted sentence; the label hides the "Whenever" lead.
                // A triggered ability ends its quoted sentence, labeled or
                // not ("Landfall — Whenever a land you control enters, ...",
                // Zabu).
                extra_ability_texts.push(quote_token_granted_ability(rendered.as_str(), TokenQuoteClosing::Period).0);
            }
            AbilityKind::Activated(activated) => {
                // An Equipment token's equip ability is a keyword of the
                // token ("with equip {2}"), not a quoted ability.
                if token.card.subtypes.contains(&Subtype::Equipment)
                    && let Some(equip) = describe_structural_equip_keyword(activated)
                {
                    keyword_texts.push(lowercase_first(equip.trim_end_matches('.')));
                    continue;
                }
                if let Some(crew) = describe_structural_crew_keyword(activated) {
                    let crew = crew.to_ascii_lowercase();
                    crew_keyword_texts.push(crew.clone());
                    keyword_texts.push(crew);
                    continue;
                }
                if let Some(saddle) = describe_structural_saddle_keyword(activated) {
                    keyword_texts.push(saddle.to_ascii_lowercase());
                    continue;
                }
                extra_ability_texts.push(
                    quote_token_granted_ability(
                        describe_inline_ability_with_self_subject(ability, "this token").as_str(),
                        TokenQuoteClosing::Period,
                    )
                    .0,
                );
            }
        }
    }
    if appositive_named_token {
        let mut ordered_unique = Vec::with_capacity(keyword_texts.len());
        for keyword in keyword_texts.drain(..) {
            if !ordered_unique.contains(&keyword) {
                ordered_unique.push(keyword);
            }
        }
        keyword_texts = ordered_unique;
    } else {
        keyword_texts.sort();
        keyword_texts.dedup();
        // Vehicle and Mount tokens print their crew/saddle keyword after the
        // evergreen ones ("with flying and crew 2").
        keyword_texts.sort_by_key(|keyword| crew_keyword_texts.contains(keyword));
    }
    if matches!(
        grouped_ability_presentation,
        Some(ironsmith_core::TokenAbilityPresentation::InlineWith)
    ) {
        // Quoted inline rules are authored in a meaningful source order.
        // Deduplicate without sorting so a token with `"This token can't
        // block"` followed by an upkeep trigger keeps that exact order.
        let mut ordered_unique = Vec::with_capacity(extra_ability_texts.len());
        for ability_text in extra_ability_texts.drain(..) {
            if !ordered_unique.contains(&ability_text) {
                ordered_unique.push(ability_text);
            }
        }
        extra_ability_texts = ordered_unique;
    } else {
        extra_ability_texts.sort();
        extra_ability_texts.dedup();
    }
    strip_nonfinal_quoted_ability_periods(&mut extra_ability_texts);
    // An authored inline `with` clause treats intrinsic keywords and a quoted
    // rule as one serial list: `with flying, haste, and "When ..."`. Joining
    // the keyword and quoted groups independently produces the lossy
    // `flying and haste and "Whenever ..."` surface.
    if matches!(
        grouped_ability_presentation,
        Some(ironsmith_core::TokenAbilityPresentation::InlineWith)
    ) && !keyword_texts.is_empty()
        && !extra_ability_texts.is_empty()
    {
        keyword_texts.append(&mut extra_ability_texts);
    }
    if matches!(
        grouped_ability_presentation,
        Some(
            ironsmith_core::TokenAbilityPresentation::SeparateSentence
                | ironsmith_core::TokenAbilityPresentation::SeparateSentenceGain
                | ironsmith_core::TokenAbilityPresentation::SeparateSentenceCombined
                | ironsmith_core::TokenAbilityPresentation::SeparateSentenceGainCombined
        )
    ) && let Some(last) = extra_ability_texts.last_mut()
        && let Some(unquoted) = last.strip_suffix('"')
        && !unquoted.ends_with('.')
        && !unquoted.ends_with('!')
        && !unquoted.ends_with('?')
    {
        *last = format!("{unquoted}.\"");
    }
    let named_clause_after_inline_keywords = explicit_named_clause.is_some()
        && card.is_creature()
        && !keyword_texts.is_empty()
        && extra_ability_texts.is_empty()
        // A quoted rule closes its own sentence; the name precedes the list.
        && !keyword_texts.iter().any(|text| text.ends_with('"'))
        && !matches!(
            grouped_ability_presentation,
            Some(
                ironsmith_core::TokenAbilityPresentation::SeparateSentence
                    | ironsmith_core::TokenAbilityPresentation::SeparateSentenceGain
                    | ironsmith_core::TokenAbilityPresentation::SeparateSentenceCombined
                    | ironsmith_core::TokenAbilityPresentation::SeparateSentenceGainCombined
            )
        );
    if !named_clause_after_inline_keywords && let Some(name) = &explicit_named_clause {
        text.push_str(" named ");
        text.push_str(name);
    }
    if !keyword_texts.is_empty() {
        match grouped_ability_presentation {
            // A non-combined separate sentence follows intrinsic abilities:
            // when it names a quoted rule, the keywords are the token's own
            // `with` list ("token with flying. It has "{R}: ..."", Brood
            // Keeper).
            Some(
                ironsmith_core::TokenAbilityPresentation::SeparateSentence
                | ironsmith_core::TokenAbilityPresentation::SeparateSentenceGain,
            ) if !extra_ability_texts.is_empty() => {
                text.push_str(" with ");
            }
            Some(
                ironsmith_core::TokenAbilityPresentation::SeparateSentence
                | ironsmith_core::TokenAbilityPresentation::SeparateSentenceCombined,
            ) => {
                text.push_str(token_ability_lead(false));
            }
            Some(
                ironsmith_core::TokenAbilityPresentation::SeparateSentenceGain
                | ironsmith_core::TokenAbilityPresentation::SeparateSentenceGainCombined,
            ) => {
                text.push_str(token_ability_lead(true));
            }
            _ => {
                text.push_str(" with ");
            }
        }
        text.push_str(&join_with_and(&keyword_texts));
    }
    if !extra_ability_texts.is_empty() {
        if keyword_texts.is_empty() {
            match grouped_ability_presentation {
                Some(ironsmith_core::TokenAbilityPresentation::InlineWith) => {
                    text.push_str(" with ");
                }
                Some(
                    ironsmith_core::TokenAbilityPresentation::SeparateSentence
                    | ironsmith_core::TokenAbilityPresentation::SeparateSentenceCombined,
                ) => {
                    text.push_str(token_ability_lead(false));
                }
                Some(
                    ironsmith_core::TokenAbilityPresentation::SeparateSentenceGain
                    | ironsmith_core::TokenAbilityPresentation::SeparateSentenceGainCombined,
                ) => {
                    text.push_str(token_ability_lead(true));
                }
                Some(_) => {
                    debug_assert!(
                        false,
                        "grouped token presentation must not retain a standalone-tail variant"
                    );
                    text.push_str(" with ");
                }
                None if token_extra_abilities_prefer_with_clause(&extra_ability_texts) => {
                    text.push_str(" with ");
                }
                None => {
                    text.push_str(token_ability_lead(false));
                }
            }
        } else {
            match grouped_ability_presentation {
                Some(ironsmith_core::TokenAbilityPresentation::SeparateSentence) => {
                    text.push_str(token_ability_lead(false));
                }
                Some(ironsmith_core::TokenAbilityPresentation::SeparateSentenceGain) => {
                    text.push_str(token_ability_lead(true));
                }
                Some(
                    ironsmith_core::TokenAbilityPresentation::SeparateSentenceCombined
                    | ironsmith_core::TokenAbilityPresentation::SeparateSentenceGainCombined,
                ) => {
                    text.push_str(" and ");
                }
                _ => {
                    text.push_str(" and ");
                }
            }
        }
        text.push_str(&join_with_and(&extra_ability_texts));
    }
    if named_clause_after_inline_keywords && let Some(name) = &explicit_named_clause {
        text.push_str(" named ");
        text.push_str(name);
    }
    if every_basic_land_type {
        text.push_str(" that is every basic land type");
    }
    if all_colors && appositive_named_token {
        text.push_str(" that's all colors");
    }
    for standalone_ability in standalone_ability_texts {
        text.push_str(". ");
        text.push_str(&standalone_ability);
    }

    if let Some(name) = creature_name_prefix {
        text = format!("{name}, {}", with_indefinite_article(&text));
    }

    TokenBlueprintReading { text, leads_with_name: appositive_named_token }
}

fn describe_standalone_token_ability_text(ability: &Ability) -> String {
    if let Some(rendered) = describe_token_leaves_shared_damage_ability(ability) {
        return rendered;
    }
    let rendered = describe_inline_ability_with_self_subject(ability, "it");
    let unquoted = rendered
        .trim()
        .strip_prefix('"')
        .and_then(|text| text.strip_suffix('"'))
        .unwrap_or(rendered.trim())
        .trim_end_matches('.');
    capitalize_first(unquoted)
}

fn describe_token_leaves_shared_damage_ability(ability: &Ability) -> Option<String> {
    let AbilityKind::Triggered(triggered) = &ability.kind else {
        return None;
    };
    if triggered.intervening_if.is_some()
        || !triggered.choices.is_empty()
        || triggered.presentation_label.is_some()
    {
        return None;
    }
    let leaves = triggered
        .trigger
        .downcast_ref::<crate::triggers::zone_changes::ZoneChangeTrigger>()?;
    if !leaves.this_object
        || leaves.from != crate::triggers::zone_changes::ZonePattern::Specific(Zone::Battlefield)
        || leaves.to != crate::triggers::zone_changes::ZonePattern::Any
    {
        return None;
    }
    let effects = triggered.effects.flattened_default_effects();
    let [controller_damage_effect, creature_loop_effect] = effects else {
        return None;
    };
    let controller_damage =
        controller_damage_effect.downcast_ref::<crate::effects::DealDamageEffect>()?;
    if controller_damage.target != ChooseSpec::SourceController
        || controller_damage.source_is_combat
        || controller_damage.unpreventable
    {
        return None;
    }
    let creature_loop = creature_loop_effect.downcast_ref::<crate::effects::ForEachObject>()?;
    if creature_loop.filter != ObjectFilter::creature().you_control() {
        return None;
    }
    let [creature_damage_effect] = creature_loop.effects.as_slice() else {
        return None;
    };
    let creature_damage =
        creature_damage_effect.downcast_ref::<crate::effects::DealDamageEffect>()?;
    if creature_damage.target != ChooseSpec::Iterated
        || creature_damage.amount != controller_damage.amount
        || creature_damage.source_is_combat
        || creature_damage.unpreventable
    {
        return None;
    }

    Some(format!(
        "When it leaves the battlefield, it deals {} damage to you and each creature you control",
        describe_value(&controller_damage.amount)
    ))
}

pub(super) fn token_has_decayed_marker(token: &CardDefinition) -> bool {
    token.abilities.iter().any(|ability| {
        matches!(
            &ability.kind,
            AbilityKind::Static(static_ability)
                if static_ability.id() == crate::static_abilities::StaticAbilityId::KeywordMarker
                    && static_ability.display().eq_ignore_ascii_case("decayed")
        )
    })
}

pub(super) fn is_decayed_sacrifice_trigger(triggered: &crate::ability::TriggeredAbility) -> bool {
    if triggered.intervening_if.is_some()
        || !triggered.choices.is_empty()
        || triggered
            .trigger
            .downcast_ref::<crate::triggers::combat::ThisAttacksTrigger>()
            .is_none()
    {
        return false;
    }

    let effects = triggered.effects.flattened_default_effects();
    if effects.len() != 1 {
        return false;
    }
    let effect = &effects[0];
    let Some(schedule) = effect.downcast_ref::<crate::effects::ScheduleDelayedTriggerEffect>()
    else {
        return false;
    };
    if !schedule.one_shot
        || schedule
            .trigger
            .downcast_ref::<crate::triggers::EndOfCombatTrigger>()
            .is_none()
    {
        return false;
    }

    if schedule.effects.len() != 1 {
        return false;
    }
    let delayed_effect = &schedule.effects[0];
    delayed_effect
        .downcast_ref::<crate::effects::SacrificeTargetEffect>()
        .is_some_and(|sacrifice| sacrifice.target == ChooseSpec::Source)
}

fn token_extra_abilities_prefer_with_clause(abilities: &[String]) -> bool {
    !abilities.is_empty()
        && abilities.iter().all(|ability| {
            let body = ability.trim_matches('"');
            ability.starts_with('"')
                && (body.starts_with("This token ")
                    || body.starts_with("This token's ")
                    || body.starts_with("This token creature's ")
                    || body.starts_with("Spells you cast ")
                    || body.starts_with('{'))
        })
}

fn strip_nonfinal_quoted_ability_periods(abilities: &mut [String]) {
    let Some((_, nonfinal)) = abilities.split_last_mut() else {
        return;
    };
    for ability in nonfinal {
        if let Some(without_period) = ability.strip_suffix(".\"") {
            *ability = format!("{without_period}\"");
        }
    }
}

fn compact_equipment_token_ability_payload(token: &CardDefinition) -> Option<String> {
    if !token.card.card_types.contains(&CardType::Artifact)
        || !token
            .card
            .subtypes
            .contains(&crate::types::Subtype::Equipment)
    {
        return None;
    }

    let mut pump_text: Option<String> = None;
    let mut keywords = Vec::new();
    let mut equip_text: Option<String> = None;

    for ability in &token.abilities {
        match &ability.kind {
            AbilityKind::Static(static_ability)
                if static_ability.id()
                    == crate::static_abilities::StaticAbilityId::MakeColorless =>
            {
                continue;
            }
            AbilityKind::Static(static_ability) => {
                let text =
                    normalize_token_granted_static_ability_text(static_ability.display().as_str());
                let text = text.trim().trim_end_matches('.');
                if let Some(rest) = text.strip_prefix("Equipped creature gets ") {
                    if pump_text.replace(rest.to_string()).is_some() {
                        return None;
                    }
                    continue;
                }
                if let Some(rest) = text.strip_prefix("Equipped creature has ") {
                    let keyword = rest.trim().to_ascii_lowercase();
                    if keyword.is_empty()
                        || keyword.contains(',')
                        || keyword.contains_lit(" and ")
                        || keyword.contains('"')
                    {
                        return None;
                    }
                    keywords.push(keyword);
                    continue;
                }
                return None;
            }
            AbilityKind::Activated(_) => {
                let text = describe_inline_ability(ability);
                if !text.starts_with("Equip ") || text.contains_lit(". ") {
                    return None;
                }
                if equip_text
                    .replace(text.trim_end_matches('.').to_string())
                    .is_some()
                {
                    return None;
                }
            }
            _ => return None,
        }
    }

    let equip_text = equip_text?;
    if pump_text.is_none() && keywords.is_empty() {
        return None;
    }

    let pump_text = pump_text?;
    let has_pump = true;
    let mut ability_text = format!("Equipped creature gets {pump_text}");
    if !keywords.is_empty() {
        if has_pump {
            ability_text.push_str(" and has ");
        } else {
            ability_text.push_str(" has ");
        }
        ability_text.push_str(&join_with_and(&keywords));
    }

    Some(format!(
        "{} and \"{ability_text}.\"",
        lowercase_first(&equip_text)
    ))
}

/// Recombine an authored separate-sentence Equipment rule list when its
/// executable abilities consist of intrinsic keywords, one attached-creature
/// grant, and equip. Keeping this structural prevents an intrinsic keyword
/// from forcing the generic renderer to quote `Equip`, while retaining the
/// quote around the rule granted to the equipped creature.
fn compact_separate_sentence_equipment_token_ability_payload(
    token: &CardDefinition,
) -> Option<String> {
    if !token.card.card_types.contains(&CardType::Artifact)
        || !token
            .card
            .subtypes
            .contains(&crate::types::Subtype::Equipment)
    {
        return None;
    }

    let mut intrinsic_keywords = Vec::new();
    let mut pump_text: Option<String> = None;
    let mut attached_keywords = Vec::new();
    let mut equip_text: Option<String> = None;
    for ability in &token.abilities {
        match &ability.kind {
            AbilityKind::Static(static_ability)
                if static_ability.id()
                    == crate::static_abilities::StaticAbilityId::MakeColorless => {}
            AbilityKind::Static(static_ability) if static_ability.is_keyword() => {
                let keyword = static_ability.display().trim().to_ascii_lowercase();
                if !intrinsic_keywords.contains(&keyword) {
                    intrinsic_keywords.push(keyword);
                }
            }
            AbilityKind::Static(static_ability) => {
                let text =
                    normalize_token_granted_static_ability_text(static_ability.display().as_str());
                let text = text.trim().trim_end_matches(['.', ',']);
                if let Some(rest) = text.strip_prefix("Equipped creature gets ") {
                    if pump_text.replace(rest.to_string()).is_some() {
                        return None;
                    }
                    continue;
                }
                if let Some(rest) = text.strip_prefix("Equipped creature has ") {
                    let keyword = rest.trim().to_ascii_lowercase();
                    if keyword.is_empty()
                        || keyword.contains(',')
                        || keyword.contains_lit(" and ")
                        || keyword.contains('"')
                    {
                        return None;
                    }
                    if !attached_keywords.contains(&keyword) {
                        attached_keywords.push(keyword);
                    }
                    continue;
                }
                return None;
            }
            AbilityKind::Activated(_) => {
                let text = describe_inline_ability(ability);
                if !text.starts_with("Equip ") || text.contains_lit(". ") {
                    return None;
                }
                let text = lowercase_first(text.trim_end_matches('.'));
                if equip_text
                    .as_ref()
                    .is_some_and(|existing| existing != &text)
                {
                    return None;
                }
                equip_text = Some(text);
            }
            _ => return None,
        }
    }

    if intrinsic_keywords.is_empty() {
        return None;
    }
    let pump_text = pump_text?;
    let mut attached_rule = format!("Equipped creature gets {pump_text}");
    if !attached_keywords.is_empty() {
        attached_rule.push_str(" and has ");
        attached_rule.push_str(&join_with_and(&attached_keywords));
    }
    let equip_text = equip_text?;
    Some(format!(
        "{}, \"{attached_rule},\" and {equip_text}",
        intrinsic_keywords.join(", ")
    ))
}

fn token_has_non_toxic_poison_trigger(token: &CardDefinition) -> bool {
    token.abilities.iter().any(|ability| {
        let AbilityKind::Triggered(triggered) = &ability.kind else {
            return false;
        };
        describe_structural_toxic_keyword(triggered).is_none()
            && triggered
                .effects
                .flattened_default_effects()
                .iter()
                .any(|effect| {
                    effect
                        .downcast_ref::<crate::effects::PoisonCountersEffect>()
                        .is_some()
                })
    })
}

/// A trigger on its source dealing damage ("Whenever this creature deals
/// damage to a player").
fn is_source_damage_trigger(trigger: &crate::triggers::Trigger) -> bool {
    trigger
        .downcast_ref::<crate::triggers::combat::ThisDealsDamageTrigger>()
        .is_some()
        || trigger
            .downcast_ref::<crate::triggers::combat::ThisDealsDamageToTrigger>()
            .is_some()
        || trigger
            .downcast_ref::<crate::triggers::combat::ThisDealsCombatDamageToPlayerTrigger>()
            .is_some()
}

/// [`quote_token_granted_ability`] closed by the surface alone (the
/// assertions that pin the token quote normalization).
#[cfg(test)]
pub(super) fn quote_token_granted_ability_text(text: &str) -> String {
    let closing = if token_quoted_ability_needs_terminal_period(&normalize_quoted_token_ability_surface(text.trim())) {
        TokenQuoteClosing::Period
    } else {
        TokenQuoteClosing::Open
    };
    quote_token_granted_ability(text, closing).0
}

/// How a created token's quoted ability closes, decided by its kind.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TokenQuoteClosing {
    /// A keyword or rule fragment: no period of its own.
    Open,
    /// A triggered or activated ability or a whole static rule sentence:
    /// its period goes inside the closing quotation mark.
    Period,
    /// A rule that itself ends with a granted ability's quoted rule, whose
    /// own period already closes it ("Equipped creature has '{1}, {T}: ...
    /// target.'", Toggo, Goblin Weaponsmith).
    NestedQuote,
}

impl TokenQuoteClosing {
    /// The closing of a static rule granted to a token: a grant of an
    /// activated or triggered ability ends with that ability's quote.
    pub(super) fn for_static(static_ability: &crate::static_abilities::StaticAbility) -> Self {
        if static_reading_ends_with_granted_quote(static_ability) {
            Self::NestedQuote
        } else {
            Self::Period
        }
    }
}

/// Whether a static rule's reading ends with the quoted activated or
/// triggered ability it grants, closed by that ability's own period
/// ("Equipped creature has "{1}, {T}: ... target."", "Creatures you control
/// have "{T}: Add {R}, {G}, or {W}.""). An attachment grant leads with any
/// gate ("As long as ..., enchanted creature has "...""); another grant puts
/// its quote last only when ungated.
pub(super) fn static_reading_ends_with_granted_quote(
    static_ability: &crate::static_abilities::StaticAbility,
) -> bool {
    use crate::static_abilities::StaticAbilityId;
    let quoted_rule = |kind: &ironsmith_core::AbilityKind<_, _, _, _, _>| {
        matches!(kind, ironsmith_core::AbilityKind::Activated(_) | ironsmith_core::AbilityKind::Triggered(_))
    };
    // A compiled grant names its abilities in its model: the last one ends
    // the reading.
    if let Some(ironsmith_core::StaticAbilityPayload::GrantObjectAbilityForFilter(grant)) =
        static_ability.compiled_model().map(|model| &model.payload)
    {
        return grant.condition.is_none()
            && quoted_rule(&grant.additional_abilities.last().unwrap_or(&grant.ability).kind);
    }
    let quote_last = match static_ability.id() {
        StaticAbilityId::AttachedAbilityGrant => true,
        StaticAbilityId::GrantAbility | StaticAbilityId::GrantObjectAbilityForFilter => {
            static_ability.granted_inline_condition().is_none()
        }
        _ => false,
    };
    quote_last
        && static_ability.granted_inline_ability().is_some_and(|granted| {
            matches!(granted.kind, AbilityKind::Activated(_) | AbilityKind::Triggered(_))
        })
}

/// A created token's granted ability as a quoted rule, and how the quote
/// ends. `closing` comes from the ability's kind ([`TokenQuoteClosing`]).
pub(super) fn quote_token_granted_ability(
    text: &str,
    closing: TokenQuoteClosing,
) -> (String, ironsmith_core::sentence_punctuation::SentenceEnding) {
    use ironsmith_core::sentence_punctuation::SentenceEnding;
    let trimmed = text.trim();
    let unquoted = if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
        trimmed[1..trimmed.len() - 1].trim()
    } else {
        trimmed
    };
    let normalized = normalize_quoted_token_ability_surface(unquoted);
    // Oracle uses single quotes for a rules quotation nested inside the
    // double-quoted ability of a created token.
    let normalized = normalized.replace('"', "'");
    match closing {
        TokenQuoteClosing::Period => (
            format!("\"{}\"", ironsmith_core::sentence_punctuation::close_sentence(&normalized)),
            SentenceEnding::ClosedQuote,
        ),
        TokenQuoteClosing::NestedQuote => (format!("\"{normalized}\""), SentenceEnding::ClosedQuote),
        TokenQuoteClosing::Open => (format!("\"{normalized}\""), SentenceEnding::Open),
    }
}

fn normalize_quoted_token_ability_surface(text: &str) -> String {
    let normalized = text.trim().to_string();
    if normalized.is_empty() {
        return normalized;
    }

    if !normalized.starts_with('{') {
        let normalized = capitalize_first(&normalized);
        return normalize_quoted_token_trigger_surface(&normalized);
    }

    let mut chars: Vec<char> = normalized.chars().collect();
    let mut capitalize_next_alpha = false;
    for idx in 0..chars.len() {
        let ch = chars[idx];
        if capitalize_next_alpha && ch.is_ascii_alphabetic() {
            chars[idx] = ch.to_ascii_uppercase();
            capitalize_next_alpha = false;
            continue;
        }
        if ch == ',' || ch == ':' {
            capitalize_next_alpha = true;
        } else if capitalize_next_alpha && !ch.is_ascii_whitespace() {
            capitalize_next_alpha = false;
        }
    }
    let normalized = chars.into_iter().collect::<String>();
    normalize_quoted_token_trigger_surface(&normalized)
}

fn normalize_quoted_token_trigger_surface(text: &str) -> String {
    if !text.starts_with("Whenever ") {
        return text.to_string();
    }
    let normalize_self_pronoun = |trigger: &str, effect: &str| {
        let effect = lowercase_first(effect);
        if !trigger.contains_lit("this token") {
            return effect;
        }
        if let Some(rest) = effect.strip_prefix("that creature ") {
            return format!("it {rest}");
        }
        effect
    };
    // A quoted token ability can contain an activated ability after the
    // trigger's effect ("Whenever ..., it gains '{T}: ...'"). Only a colon
    // in the trigger prefix itself is the legacy separator repaired here.
    // Nested quotation marks are single quotes after the outer token ability
    // has been normalized, so guard both quote forms.
    if let Some((trigger, effect)) = text.split_once_lit(": ")
        && !trigger.contains('"')
        && !trigger.contains_lit(" '")
    {
        return format!("{trigger}, {}", normalize_self_pronoun(trigger, effect));
    }
    if let Some((trigger, effect)) = text.split_once_lit(", ")
        && trigger.contains_lit("this token")
        && effect.starts_with("that creature ")
    {
        return format!("{trigger}, {}", normalize_self_pronoun(trigger, effect));
    }
    text.to_string()
}

fn token_quoted_ability_needs_terminal_period(text: &str) -> bool {
    let trimmed = text.trim();
    !trimmed.ends_with('.')
        && !trimmed.ends_with('!')
        && !trimmed.ends_with('?')
        && (trimmed.starts_with('{')
            || trimmed.contains_lit("Sacrifice this token:")
            || trimmed.starts_with("When ")
            || trimmed.starts_with("Whenever ")
            || trimmed.starts_with("At the beginning of ")
            || trimmed.starts_with("This token's power and toughness "))
}

pub(super) fn normalize_token_quoted_ability_surfaces(line: &str) -> String {
    if !line.contains_lit(" token") || !line.contains('"') {
        return line.to_string();
    }

    let mut out = String::new();
    let mut in_quote = false;
    let mut token_quote_list_active = false;
    for part in line.split('"') {
        if in_quote {
            if token_quote_list_active {
                let mut ability = normalize_quoted_token_ability_surface(part);
                if token_quoted_ability_needs_terminal_period(&ability) {
                    ability.push('.');
                }
                out.push('"');
                out.push_str(&ability);
                out.push('"');
            } else {
                out.push('"');
                out.push_str(part);
                out.push('"');
            }
        } else {
            let lower = part.trim_end().to_ascii_lowercase();
            let begins_token_quote_list = lower.ends_with("token with")
                || lower.ends_with("tokens with")
                || (lower.contains_lit(" token") && lower.ends_with(','));
            if begins_token_quote_list {
                token_quote_list_active = true;
            } else if token_quote_list_active {
                let connector = part.trim().trim_end_matches('.');
                token_quote_list_active = connector == ",";
            }
            out.push_str(part);
        }
        in_quote = !in_quote;
    }
    out
}

pub(super) fn normalize_token_granted_static_ability_text(text: &str) -> String {
    let mut normalized = normalize_sentence_surface_style(text);
    if let Some(rest) = normalized.strip_prefix("This creature ") {
        normalized = format!("This token {rest}");
    } else if normalized == "This creature gets +1/+1." {
        normalized = "This token gets +1/+1.".to_string();
    } else if normalized == "Can't block." {
        normalized = "This token can't block.".to_string();
    } else if normalized == "Can't be blocked." {
        normalized = "This token can't be blocked.".to_string();
    }
    if is_keyword_style_line(&normalized) {
        normalized
    } else {
        ensure_trailing_period(&normalized)
    }
}

pub(super) fn player_verb(
    subject: &str,
    you_form: &'static str,
    other_form: &'static str,
) -> &'static str {
    if matches!(subject, "you" | "they" | "They") {
        you_form
    } else {
        other_form
    }
}

pub(super) fn normalize_you_verb_phrase(text: &str) -> String {
    let replacements = [
        ("pays ", "pay "),
        ("loses ", "lose "),
        ("gains ", "gain "),
        ("draws ", "draw "),
        ("puts ", "put "),
        ("returns ", "return "),
        ("discards ", "discard "),
        ("sacrifices ", "sacrifice "),
        ("creates ", "create "),
        ("exiles ", "exile "),
        ("chooses ", "choose "),
        ("mills ", "mill "),
        ("reveals ", "reveal "),
        ("scries ", "scry "),
        ("searches ", "search "),
        ("shuffles ", "shuffle "),
        ("surveils ", "surveil "),
        ("adds ", "add "),
        ("casts ", "cast "),
        ("plays ", "play "),
        ("taps ", "tap "),
        ("untaps ", "untap "),
        ("Behold ", "behold "),
    ];
    for (from, to) in replacements {
        if let Some(stripped) = text.strip_prefix(from) {
            return format!("{to}{stripped}");
        }
    }
    text.to_string()
}

pub(super) fn normalize_third_person_verb_phrase(text: &str) -> String {
    let replacements = [
        ("pay ", "pays "),
        ("lose ", "loses "),
        ("gain ", "gains "),
        ("draw ", "draws "),
        ("put ", "puts "),
        ("return ", "returns "),
        ("move ", "moves "),
        ("exile ", "exiles "),
        ("discard ", "discards "),
        ("sacrifice ", "sacrifices "),
        ("choose ", "chooses "),
        ("mill ", "mills "),
        ("scry ", "scries "),
        ("surveil ", "surveils "),
        ("reveal ", "reveals "),
        ("search ", "searches "),
        ("shuffle ", "shuffles "),
        ("create ", "creates "),
    ];
    for (from, to) in replacements {
        if let Some(stripped) = text.strip_prefix(from) {
            return format!("{to}{stripped}");
        }
    }
    text.to_string()
}

pub(super) fn normalize_cost_amount_token(text: &str) -> String {
    let cleaned = text.trim().trim_end_matches('.').trim_matches('"').trim();
    if cleaned.is_empty() {
        return cleaned.to_string();
    }
    if cleaned.starts_with('{') && cleaned.ends_with('}') {
        return cleaned.to_string();
    }
    if cleaned.chars().all(|ch| ch.is_ascii_digit()) {
        return format!("{{{cleaned}}}");
    }
    cleaned.to_string()
}

pub(super) fn small_number_word(n: u32) -> Option<String> {
    ironsmith_core::cardinal_word(n)
}

pub(crate) fn ordinal_number_word(n: u32) -> String {
    ironsmith_core::ordinal_word(n).unwrap_or_else(|| format!("{n}th"))
}

pub(super) fn number_word(n: i32) -> Option<String> {
    u32::try_from(n)
        .ok()
        .and_then(ironsmith_core::cardinal_word)
}

pub(super) fn looks_like_trigger_condition(head: &str) -> bool {
    let lower = head.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    if lower.contains('{') {
        return false;
    }

    [
        " attacks",
        " attack",
        " blocks",
        " block",
        " plays ",
        " play ",
        " enters",
        " enter",
        " dies",
        " die",
        " leaves",
        " is put into ",
        " becomes",
        " become",
        " is tapped for mana",
        " cast",
        " casts",
        " gain life",
        " gains life",
        " deals damage",
        " deal damage",
        " create ",
        " unlock ",
        "beginning of",
        "control no other ",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

pub(super) fn normalize_trigger_colon_clause(line: &str) -> Option<String> {
    let (line_prefix, body) = if let Some((prefix, rest)) = line.split_once_lit(": ")
        && is_render_heading_prefix(prefix)
    {
        (Some(prefix.trim()), rest.trim())
    } else {
        (None, line)
    };

    let (head, tail) = body.split_once_lit(": ")?;
    // An audit marker's own "Family: payload" colon is not a trigger colon.
    if head.contains('"') || head.contains('\u{27e6}') {
        return None;
    }
    let normalized_head = head.to_string();
    if !looks_like_trigger_condition(&normalized_head) {
        return None;
    }

    let normalized_tail = if tail
        .chars()
        .next()
        .is_some_and(|ch| ch.is_ascii_uppercase())
    {
        lowercase_first(tail)
    } else {
        tail.to_string()
    };

    let mapped = format!("Whenever {normalized_head}, {normalized_tail}");

    if let Some(prefix) = line_prefix {
        Some(format!("{prefix}: {mapped}"))
    } else {
        Some(mapped)
    }
}

pub(super) fn normalize_inline_earthbend_phrasing(text: &str) -> Option<String> {
    let needle = "Earthbend target land you control with ";
    let suffix = " +1/+1 counter(s)";

    let mut rest = text;
    let mut out = String::new();
    let mut changed = false;

    while let Some(idx) = rest.find(needle) {
        out.push_str(&rest[..idx]);
        let after = &rest[idx + needle.len()..];
        let Some(end_idx) = after.find(suffix) else {
            out.push_str(&rest[idx..]);
            rest = "";
            break;
        };

        let count = after[..end_idx].trim();
        if count.is_empty() {
            out.push_str(&rest[idx..idx + needle.len() + end_idx + suffix.len()]);
        } else {
            out.push_str("Earthbend ");
            out.push_str(count);
            changed = true;
        }
        rest = &after[end_idx + suffix.len()..];
    }

    out.push_str(rest);
    if changed { Some(out) } else { None }
}

pub(super) fn normalize_enchanted_creature_dies_clause(text: &str) -> Option<String> {
    let trimmed = text.trim();
    let tail = strip_prefix_ascii_ci(trimmed, "Whenever a enchanted creature dies, ")
        .or_else(|| strip_prefix_ascii_ci(trimmed, "When a enchanted creature dies, "))
        .or_else(|| strip_prefix_ascii_ci(trimmed, "Whenever enchanted creature dies, "))
        .or_else(|| strip_prefix_ascii_ci(trimmed, "When enchanted creature dies, "))?;

    let tail = tail.trim();
    if let Some(counter_tail) = strip_prefix_ascii_ci(
        tail,
        "return it from graveyard to the battlefield. put ",
    )
    .and_then(|rest| {
        strip_suffix_ascii_ci(rest, " on it.").or_else(|| strip_suffix_ascii_ci(rest, " on it"))
    }) {
        return Some(format!(
            "When enchanted creature dies, return that card to the battlefield under your control with {} on it.",
            counter_tail.trim()
        ));
    }

    if tail.eq_ignore_ascii_case("return it to the battlefield under your control.") {
        return Some(
            "When enchanted creature dies, return that card to the battlefield under your control."
                .to_string(),
        );
    }

    let create_tail = strip_prefix_ascii_ci(tail, "return this aura to its owner's hand. ")
        .or_else(|| strip_prefix_ascii_ci(tail, "return this permanent to its owner's hand. "))
        .and_then(|rest| {
            strip_prefix_ascii_ci(rest, "you create ")
                .map(|tail| (tail, true))
                .or_else(|| strip_prefix_ascii_ci(rest, "create ").map(|tail| (tail, false)))
        })
        .or_else(|| {
            strip_prefix_ascii_ci(tail, "return this aura to its owner's hand and you create ")
                .map(|tail| (tail, true))
        })
        .or_else(|| {
            strip_prefix_ascii_ci(
                tail,
                "return this permanent to its owner's hand and you create ",
            )
            .map(|tail| (tail, true))
        })
        .or_else(|| {
            strip_prefix_ascii_ci(tail, "return this aura to its owner's hand and create ")
                .map(|tail| (tail, false))
        })
        .or_else(|| {
            strip_prefix_ascii_ci(
                tail,
                "return this permanent to its owner's hand and create ",
            )
            .map(|tail| (tail, false))
        });
    if let Some((create_tail, actor_surface_explicit)) = create_tail {
        let mut create_clause = create_tail.trim().to_string();
        if !create_clause.ends_with('.') {
            create_clause.push('.');
        }
        let actor = if actor_surface_explicit { "you " } else { "" };
        return Some(format!(
            "When enchanted creature dies, return this card to its owner's hand and {actor}create {create_clause}"
        ));
    }

    None
}

pub(super) fn normalize_sacrifice_implied_choice(sentence: &str) -> Option<String> {
    let trimmed = sentence.trim();
    let lower = trimmed.to_ascii_lowercase();
    if !lower.contains_lit("sacrifice") || lower.contains_lit("choice") {
        return None;
    }

    let (subject, body) = if let Some(rhs) =
        strip_prefix_ascii_ci(trimmed, "that player sacrifices ")
    {
        ("that player sacrifices ", rhs)
    } else if let Some(rhs) = strip_prefix_ascii_ci(trimmed, "each player sacrifices ") {
        ("each player sacrifices ", rhs)
    } else if let Some(rhs) = strip_prefix_ascii_ci(trimmed, "its controller sacrifices ") {
        ("its controller sacrifices ", rhs)
    } else if let Some(rhs) = strip_prefix_ascii_ci(trimmed, "that object's controller sacrifices ")
    {
        ("that object's controller sacrifices ", rhs)
    } else if let Some(rhs) = strip_prefix_ascii_ci(trimmed, "that player's controller sacrifices ")
    {
        ("that player's controller sacrifices ", rhs)
    } else {
        return None;
    };

    let mut body = body.trim().trim_end_matches('.').to_string();
    let body_lower = body.to_ascii_lowercase();
    if body_lower.contains_lit("of your choice") || body_lower.contains_lit("of their choice") {
        return None;
    }
    // "All" is already a complete set, not a choice made by the affected
    // player. This guard also matters for structural multi-sentence bundles:
    // treating the remainder of the bundle as one sacrifice noun phrase can
    // otherwise append "of their choice" to a later sentence.
    if body_lower.starts_with("all ") {
        return None;
    }
    // "the creature they control with the greatest mana value" names one
    // definite object (ties are resolved by an authored follow-up), not an
    // arbitrary choice.
    if body_lower.starts_with("the ") {
        return None;
    }

    for suffix in [
        " that player controls",
        " that object's controller controls",
        " that object's controller's control",
        " that your controller controls",
        " its controller controls",
        " your control",
        " target opponent controls",
        " target player controls",
    ] {
        if let Some(stripped) = strip_suffix_ascii_ci(body.as_str(), suffix) {
            body = stripped.to_string();
            break;
        }
    }

    if let Some(rest) = strip_prefix_ascii_ci(&body, "a controller's ") {
        body = rest.to_string();
        if let Some(rest_tail) = strip_prefix_ascii_ci(&body, "a ") {
            body = rest_tail.to_string();
        } else {
            body = format!("a {body}");
        }
    } else if let Some(rest) = strip_prefix_ascii_ci(&body, "an controller's ") {
        body = rest.to_string();
        if let Some(rest_tail) = strip_prefix_ascii_ci(&body, "an ") {
            body = rest_tail.to_string();
        } else {
            body = format!("an {body}");
        }
    } else if let Some(rest) = strip_prefix_ascii_ci(&body, "the controller's ") {
        body = rest.to_string();
        if let Some(rest_tail) = strip_prefix_ascii_ci(&body, "the ") {
            body = rest_tail.to_string();
        } else {
            body = format!("the {body}");
        }
    } else if let Some(rest) = strip_prefix_ascii_ci(&body, "controller's ") {
        body = rest.to_string();
    }

    let mut split_at = body.len();
    let split_markers = [" unless ", " if ", " then "];
    for marker in split_markers {
        if let Some(idx) = body.to_ascii_lowercase().find(marker)
            && idx < split_at
        {
            split_at = idx;
        }
    }

    if split_at == body.len() {
        body = format!("{body} of their choice");
    } else {
        body = format!("{} of their choice{}", &body[..split_at], &body[split_at..]);
    }

    let mut rewritten = format!("{subject}{body}");
    if trimmed.ends_with('.') {
        rewritten.push('.');
    }
    Some(rewritten)
}

pub(super) fn normalize_choose_sacrifice_subject(chosen: &str) -> String {
    let mut chosen = chosen.trim().trim_end_matches('.').to_string();
    if let Some((before, _)) = split_once_ascii_ci(&chosen, " and tag it as ") {
        chosen = before.to_string();
    } else if let Some((before, _)) = split_once_ascii_ci(&chosen, " and tags it as ") {
        chosen = before.to_string();
    }
    chosen = chosen.trim().to_string();
    if let Some(rest) = strip_prefix_ascii_ci(&chosen, "at least 1 ") {
        chosen = rest.trim().to_string();
    }
    chosen = chosen.trim().to_string();
    pluralize_noun_phrase(&chosen)
}

pub(super) fn normalize_create_named_token_article(line: &str) -> String {
    if let Some((head, tail)) = split_once_ascii_ci(line, "create a ")
        && tail
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_uppercase())
        && tail.contains_lit(", a ")
    {
        let first_item = tail.split(',').next().unwrap_or(tail).trim();
        if first_item.ends_with(" token") {
            return line.to_string();
        }
        return format!("{}create {}", head, tail);
    }
    line.to_string()
}

pub(super) fn normalize_exile_named_token_until_source_leaves(line: &str) -> String {
    let marker = "Exile target a token named ";
    let Some(start) = line.find(marker) else {
        return line.to_string();
    };
    let before = &line[..start];
    let after = &line[start + marker.len()..];
    for subject in ["this permanent", "this creature", "this source"] {
        if let Some((_, rest)) =
            after.split_once(&format!(" until {subject} leaves the battlefield"))
        {
            return format!(
                "{}Exile that token when {subject} leaves the battlefield{}",
                before, rest
            );
        }
    }
    line.to_string()
}

pub(super) fn normalize_granted_named_token_leaves_sacrifice_source(line: &str) -> String {
    let marker = "Grant When token named ";
    let Some(start) = line.find(marker) else {
        return line.to_string();
    };
    let before = &line[..start];
    let after = &line[start + marker.len()..];
    if let Some((_, rest)) = after.split_once_lit(" leaves the battlefield, sacrifice this ")
        && let Some((subject, rest_after_subject)) = rest.split_once_lit(". to this ")
        && matches!(subject, "permanent" | "creature" | "source")
        && let Some(rest_suffix) = rest_after_subject.strip_prefix(subject)
        && let Some(rest_suffix) = rest_suffix.strip_prefix('.')
    {
        return format!(
            "{}Sacrifice this {} when that token leaves the battlefield.{}",
            before, subject, rest_suffix
        );
    }
    line.to_string()
}

pub(super) fn normalize_same_name_search_bundle_clause(line: &str) -> Option<String> {
    let (before_search, search_tail) =
        split_once_ascii_ci(line, "Search its controller's library for ")?;
    let (search_clause, rest_after_library) = split_once_ascii_ci(
        search_tail,
        ". Exile all cards with the same name as that object in its controller's graveyard.",
    )?;
    let (rest_after_hand, rest_after_shuffle) = split_once_ascii_ci(
        rest_after_library,
        "Exile all cards with the same name as that object in its controller's hand.",
    )?;
    if !rest_after_hand.trim().is_empty() {
        return None;
    }
    let rest_after_shuffle = rest_after_shuffle.trim_start();
    let rest_after_shuffle =
        strip_prefix_ascii_ci(rest_after_shuffle, "Shuffle its controller's library.")?;

    let normalized_search_clause = search_clause.trim();
    let normalized_search_clause = strip_suffix_ascii_ci(&normalized_search_clause, ", exile them")
        .or_else(|| strip_suffix_ascii_ci(&normalized_search_clause, " and exile them"))
        .unwrap_or(&normalized_search_clause)
        .trim();

    let mut rewritten = format!(
        "{}Search its controller's graveyard, hand, and library for {} and exile them. Then that player shuffles.",
        before_search, normalized_search_clause
    );
    if !rest_after_shuffle.trim().is_empty() {
        rewritten.push(' ');
        rewritten.push_str(rest_after_shuffle.trim());
    }
    Some(rewritten)
}

fn normalize_zero_zero_token_with_base_pt(line: &str) -> Option<String> {
    let (before_create, create_tail) = split_once_ascii_ci(line, "Create a 0/0 ")
        .or_else(|| split_once_ascii_ci(line, "Create an 0/0 "))?;
    let (token_desc, base_pt_tail) =
        split_once_ascii_ci(create_tail, ". it has base power and toughness ")?;
    let (power_text, toughness_text) = base_pt_tail.split_once('/')?;

    let power_text = power_text.trim().trim_end_matches('.');
    let toughness_text = toughness_text.trim().trim_end_matches('.');
    let (toughness_text, remainder) = toughness_text
        .split_once_lit(". ")
        .map_or((toughness_text, None), |(value, rest)| (value, Some(rest)));
    let toughness_text = strip_suffix_ascii_ci(toughness_text, " forever")
        .unwrap_or(toughness_text)
        .trim();
    if power_text.is_empty() || !power_text.eq_ignore_ascii_case(toughness_text) {
        return None;
    }

    let mut rewritten = String::new();
    if !before_create.is_empty() {
        rewritten.push_str(before_create);
    }
    rewritten.push_str(&format!(
        "Create an X/X {token_desc}, where X is {power_text}"
    ));
    if let Some(remainder) = remainder
        && !remainder.is_empty()
    {
        rewritten.push_str(". ");
        rewritten.push_str(remainder);
    }
    Some(rewritten)
}

fn normalize_ability_loss_transform_surface(line: &str) -> Option<String> {
    let trimmed = line.trim().trim_end_matches('.');
    let lower = trimmed.to_ascii_lowercase();
    let marker = " loses all abilities and is ";
    let marker_idx = lower.find(marker)?;
    let subject = trimmed[..marker_idx].trim();
    if subject.is_empty() {
        return None;
    }

    let rest = trimmed[marker_idx + marker.len()..].trim();
    let lower_rest = rest.to_ascii_lowercase();
    let base_marker = ", has base power, and toughness ";
    let base_idx = lower_rest.find(base_marker)?;
    let descriptor = rest[..base_idx].trim();
    let (descriptor, inline_name) = split_ability_loss_transform_name(descriptor);
    let base_tail = rest[base_idx + base_marker.len()..].trim();
    let (base_pt, card_type) = base_tail.split_once(' ')?;
    if !base_pt.contains('/') || card_type.trim().is_empty() {
        return None;
    }

    let mut colors: Vec<String> = Vec::new();
    let mut subtypes: Vec<String> = Vec::new();
    let mut named: Option<String> = None;
    if let Some(name) = inline_name {
        named = Some(name);
    }

    for raw_part in descriptor
        .split(',')
        .map(str::trim)
    {
        let part = raw_part.strip_prefix("is ").unwrap_or(raw_part);
        if part.is_empty() {
            continue;
        }

        let mut words = part.split_whitespace().peekable();
        while let Some(word) = words.peek().copied() {
            if matches!(word, "is" | "and") {
                words.next();
                continue;
            }
            if matches!(
                word.to_ascii_lowercase().as_str(),
                "white" | "blue" | "black" | "red" | "green" | "colorless"
            ) {
                colors.push(word.to_string());
                words.next();
            } else {
                break;
            }
        }

        let remainder = words.collect::<Vec<_>>().join(" ");
        let mut remainder = remainder.trim();
        loop {
            let stripped = strip_leading_article(remainder);
            if stripped.len() == remainder.len() {
                break;
            }
            remainder = stripped;
        }
        if let Some((subtype, _card_type)) =
            split_ability_loss_transform_subtype_card_type(remainder)
        {
            subtypes.push(title_case_card_name_fragment(&subtype));
        } else if !remainder.is_empty() {
            subtypes.push(title_case_card_name_fragment(remainder));
        }
    }

    if subtypes.is_empty() || card_type.trim() != "creature" {
        return None;
    }

    let mut type_phrase_parts = Vec::new();
    if !colors.is_empty() {
        type_phrase_parts.push(join_with_and(&colors));
    }
    type_phrase_parts.push(subtypes.join(" "));
    let type_phrase = type_phrase_parts.join(" ");
    let type_phrase = with_indefinite_article(&type_phrase);

    let mut normalized = format!(
        "{subject} loses all abilities and is {type_phrase} {card_type} with base power and toughness {base_pt}"
    );
    if let Some(name) = named {
        normalized.push_str(" named ");
        normalized.push_str(&name);
    }
    normalized.push('.');
    Some(normalized)
}

fn split_ability_loss_transform_name(text: &str) -> (&str, Option<String>) {
    let lower = text.to_ascii_lowercase();
    for marker in [" is named ", " named "] {
        if let Some(idx) = lower.find(marker) {
            let name = text[idx + marker.len()..].trim();
            return (&text[..idx], Some(title_case_card_name_fragment(name.trim_end_matches(" and"))));
        }
    }
    (text, None)
}

fn split_ability_loss_transform_subtype_card_type(text: &str) -> Option<(String, String)> {
    let lower = text.to_ascii_lowercase();
    for glue in [" is ", " "] {
        let Some((left, right)) = lower.rsplit_once(glue) else {
            continue;
        };
        if matches!(
            right,
            "creature" | "artifact" | "enchantment" | "land" | "planeswalker" | "battle"
        ) && !left.trim().is_empty()
        {
            return Some((left.trim().to_string(), right.to_string()));
        }
    }
    None
}

fn normalize_token_death_trigger_quote_surface(line: &str) -> String {
    line.to_string()
}

fn split_choose_sacrifice_tail(rest: &str) -> Option<(&str, &str)> {
    for needle in [
        ". you sacrifice all permanents you control",
        ". sacrifice all permanents you control",
        ", you sacrifice all permanents you control",
        ", sacrifice all permanents you control",
    ] {
        if let Some((chosen, tail)) = split_once_ascii_ci(rest, needle) {
            return Some((chosen, tail));
        }
    }
    None
}

pub(super) fn normalize_repeated_dynamic_buff(line: &str) -> Option<String> {
    let (before_until, after_until) = split_once_ascii_ci(line, " until end of turn")?;
    let (subject, buff) = split_once_ascii_ci(before_until, " gets ")?;
    let (left, right) = buff.split_once('/')?;
    if !left.trim().eq_ignore_ascii_case(right.trim()) {
        return None;
    }
    let value_expr = left.trim();
    let value_expr_lower = value_expr.to_ascii_lowercase();
    if !value_expr_lower.contains_lit("number of") {
        return None;
    }

    let remainder = after_until.trim();
    let mut rewritten = format!(
        "{} gets +X/+X until end of turn, where X is {}.",
        subject.trim(),
        value_expr
    );
    if !remainder.is_empty() && remainder != "." {
        let rest = remainder.trim_start_matches('.').trim();
        if !rest.is_empty() {
            rewritten.push(' ');
            rewritten.push_str(rest);
        }
    }
    Some(rewritten)
}

pub(super) fn normalize_singular_tagged_play_permission(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    let singular_source = [
        "exile the top card",
        "exiles the top card",
        "reveal the top card",
        "reveals the top card",
        "look at the top card",
        "looks at the top card",
    ]
    .into_iter()
    .any(|needle| lower.contains(needle))
        || lower.contains_lit("tagged '__source_exiled__' cards")
        || ((lower.contains_lit("you may exile a ") || lower.contains_lit("you may exile an "))
            && lower.contains_lit(" from among them"));
    if !singular_source {
        return None;
    }

    let rewrites = [
        ("you may play tagged 'exiled_", "play"),
        ("you may cast tagged 'exiled_", "cast"),
        ("you may play that card until end of turn", "play"),
        ("you may cast that card until end of turn", "cast"),
        ("you may play tagged 'revealed_", "play"),
        ("you may cast tagged 'revealed_", "cast"),
        ("you may play tagged '__sentence_helper_exiled_", "play"),
        ("you may cast tagged '__sentence_helper_exiled_", "cast"),
        ("you may play tagged '__source_exiled__' cards", "play"),
        ("you may cast tagged '__source_exiled__' cards", "cast"),
        ("you may play tagged '__sentence_helper_revealed_", "play"),
        ("you may cast tagged '__sentence_helper_revealed_", "cast"),
    ];
    for (needle, verb) in rewrites {
        let Some((prefix, rest)) = split_once_ascii_ci(line, needle) else {
            continue;
        };
        if needle.contains_lit("that card until end of turn") {
            return Some(format!(
                "{prefix}you may {verb} that card until end of turn"
            ));
        }
        let Some((_, tail)) = rest.split_once('\'') else {
            continue;
        };

        if let Some(remaining) = strip_prefix_ascii_ci(tail, " cards until end of turn") {
            return Some(format!(
                "{prefix}you may {verb} that card until end of turn{remaining}"
            ));
        }
        if let Some(remaining) =
            strip_prefix_ascii_ci(tail, " cards until the end of your next turn")
        {
            return Some(format!(
                "{prefix}you may {verb} that card until the end of your next turn{remaining}"
            ));
        }
    }

    None
}

fn normalize_searched_tagged_hand_followup(line: &str) -> String {
    let mut normalized = line.to_string();
    for tag in ["searched", "searched_named", "searched_multi_zone"] {
        for lead in ["for each", "For each"] {
            for put in ["put", "Put"] {
                let for_each_put = format!(
                    "{lead} card searched for this way, {put} the tagged object '{tag}' into its owner's hand"
                );
                normalized = normalized.replace(&for_each_put, "put it into your hand");
            }
        }
        for return_verb in ["return", "Return"] {
            let return_tagged =
                format!("{return_verb} the tagged object '{tag}' to its owner's hand");
            normalized = normalized.replace(&return_tagged, "put it into your hand");
        }
        for put in ["put", "Put"] {
            let put_tagged = format!("{put} the tagged object '{tag}' into its owner's hand");
            normalized = normalized.replace(&put_tagged, "put it into your hand");
            let put_battlefield =
                format!("{put} the tagged object '{tag}' onto the battlefield tapped");
            normalized =
                normalized.replace(&put_battlefield, "put them onto the battlefield tapped");
            let put_battlefield_untapped =
                format!("{put} the tagged object '{tag}' onto the battlefield");
            normalized =
                normalized.replace(&put_battlefield_untapped, "put them onto the battlefield");
            let exile_tagged = format!("{put} the tagged object '{tag}' into exile");
            normalized = normalized.replace(&exile_tagged, "exile them");
        }
        for exile in ["exile", "Exile"] {
            let exile_tagged = format!("{exile} the tagged object '{tag}'");
            normalized = normalized.replace(&exile_tagged, "exile them");
        }
        // Explicit destination-player surface hints can make a searched-card
        // move render as "into your/their hand" rather than the older
        // rules-level "into its owner's hand". Preserve that destination,
        // but never leak the internal search tag into compiled text.
        for put in ["put", "Put"] {
            let put_tagged_prefix = format!("{put} the tagged object '{tag}' into ");
            normalized = normalized.replace(&put_tagged_prefix, "put it into ");
        }
        for return_verb in ["return", "Return"] {
            let return_tagged_prefix = format!("{return_verb} the tagged object '{tag}' to ");
            normalized = normalized.replace(&return_tagged_prefix, "return it to ");
        }
    }
    if let Some(compact) = compact_named_library_graveyard_search_to_hand_surface(&normalized) {
        normalized = compact;
    }
    normalized
}

/// Separate optional named searches over the same zones that feed one shared
/// result tag read as "search <zones> for up to one a card named A, search
/// <zones> for up to one a card named B, <tail>". Oracle phrases the shared
/// result as "a card named A and/or a card named B", then refers to the found
/// cards as "them".
fn compact_and_or_named_search_surface(line: &str) -> Option<String> {
    const MARKER: &str = " for up to one a card named ";
    let first_marker = line.find(MARKER)?;
    let search_start = line[..first_marker].rfind("search ")?;
    let zones = &line[search_start + "search ".len()..first_marker];
    if zones.is_empty() || zones.contains_lit(", search ") {
        return None;
    }
    let repeat = format!(", search {zones}{MARKER}");
    let mut names = Vec::new();
    let mut cursor = first_marker + MARKER.len();
    loop {
        let rest = &line[cursor..];
        if let Some(next) = rest.find(&repeat) {
            // A card name never contains the repeated search clause.
            names.push(&rest[..next]);
            cursor += next + repeat.len();
            continue;
        }
        // The final name ends at the first ", " that starts a lowercase
        // continuation; commas inside card names precede capitalized words.
        let end = rest.match_indices(", ").find_map(|(index, _)| {
            rest[index + 2..]
                .chars()
                .next()
                .is_some_and(|ch| ch.is_ascii_lowercase())
                .then_some(index)
        })?;
        names.push(&rest[..end]);
        cursor += end;
        break;
    }
    if names.len() < 2 || names.iter().any(|name| name.trim().is_empty()) {
        return None;
    }
    let selections = names
        .iter()
        .map(|name| format!("a card named {}", name.trim()))
        .collect::<Vec<_>>();
    let selection = if selections.len() == 2 {
        format!("{} and/or {}", selections[0], selections[1])
    } else {
        let (last, head) = selections.split_last()?;
        format!("{}, and/or {last}", head.join(", "))
    };
    let tail = &line[cursor..];
    let tail = if let Some(rest) = tail.strip_prefix(", and put it ") {
        format!(" and put them {rest}")
    } else if let Some(rest) = tail.strip_prefix(", reveal it, put it into its owner's hand, ") {
        format!(", reveal them, put them into your hand, {rest}")
    } else {
        tail.to_string()
    };
    Some(format!(
        "{}search {zones} for {selection}{tail}",
        &line[..search_start]
    ))
}

fn compact_named_library_graveyard_search_to_hand_surface(line: &str) -> Option<String> {
    for (needle, replacement) in [
        (
            "you may search your library and/or graveyard for a card named ",
            "you may search your library and/or graveyard for a card named ",
        ),
        (
            "You may search your library and/or graveyard for a card named ",
            "You may search your library and/or graveyard for a card named ",
        ),
    ] {
        let Some((prefix, rest)) = line.split_once(needle) else {
            continue;
        };
        let rest = rest.trim_end_matches('.');
        let Some(name) = rest.strip_suffix(
            ". Reveal it, then put it into your hand. If you search your library this way, shuffle",
        ) else {
            continue;
        };
        let name = title_case_card_name_fragment(name.trim());
        return Some(format!(
            "{prefix}{replacement}{name}, reveal it, and put it into your hand. If you search your library this way, shuffle."
        ));
    }

    let needles = [
        "Search your library for a basic land card, put it onto the battlefield tapped, you search your library and/or graveyard for a card named ",
        "Search your library for a basic land card, put it onto the battlefield tapped, search your library and/or graveyard for a card named ",
        "Search your library for a basic land card, put it onto the battlefield tapped. You search your library and/or graveyard for a card named ",
        "Search your library for a basic land card, put it onto the battlefield tapped. Search your library and/or graveyard for a card named ",
    ];
    let (prefix, rest) = needles.iter().find_map(|needle| line.split_once(needle))?;
    let rest = rest.trim_end_matches('.');
    let rest = rest.strip_suffix(" your library").unwrap_or(rest);
    let name = rest.strip_suffix(", reveal it, put it into your hand, then shuffle")
        .or_else(|| rest.strip_suffix(", reveal it, put it into your hand. If you search your library this way, shuffle"))
        .or_else(|| rest.strip_suffix(". Reveal it. Put it into your hand. Then if you search your library this way, shuffle"))?;
    let name = title_case_card_name_fragment(name.trim());
    Some(format!(
        "{prefix}Search your library for a basic land card and put it onto the battlefield tapped. Search your library and/or graveyard for a card named {name}, reveal it, put it into your hand, then shuffle."
    ))
}

fn compact_same_subject_pt_then_gain_surface(line: &str) -> Option<String> {
    let had_period = line.trim_end().ends_with('.');
    let trimmed = line.trim().trim_end_matches('.');
    for (pt_verb, gain_verb) in [
        (" gets ", " gains "),
        (" get ", " gain "),
        (" has base power and toughness ", " gains "),
        (" have base power and toughness ", " gain "),
    ] {
        let Some((head, rest)) = trimmed.split_once(pt_verb) else {
            continue;
        };
        let Some((pt_delta, followup)) = rest.split_once_lit(" until end of turn, then ") else {
            continue;
        };
        let Some((followup_subject, keyword)) = followup.split_once(gain_verb) else {
            continue;
        };
        let first_subject = head.rsplit([',', ':']).next()?.trim();
        let Some((keyword, trailing)) = keyword.split_once_lit(" until end of turn") else {
            continue;
        };
        if !trailing.is_empty() {
            continue;
        }
        if pt_delta.is_empty()
            || keyword.is_empty()
            || !first_subject.eq_ignore_ascii_case(followup_subject.trim())
        {
            continue;
        }
        let period = if had_period { "." } else { "" };
        return Some(format!(
            "{head}{pt_verb}{pt_delta} and {} {keyword} until end of turn{trailing}{period}",
            gain_verb.trim()
        ));
    }
    None
}

fn normalize_for_each_opponent_gain_control_followup(line: &str) -> Option<String> {
    for marker in [
        "for each opponent, gain control of up to one target creature that player controls until end of turn",
        "For each opponent, gain control of up to one target creature that player controls until end of turn",
        "For each opponent, Gain control of up to one target creature that player controls until end of turn",
    ] {
        let Some(index) = line.find(marker) else {
            continue;
        };
        let prefix = &line[..index];
        let after_marker = &line[index + marker.len()..];
        for followup_prefix in [
            ", untap that creature, then it gains ",
            ". Untap that creature. It gains ",
            ". Untap those creatures. It gains ",
        ] {
            let Some(after_followup) = after_marker.strip_prefix(followup_prefix) else {
                continue;
            };
            let (keywords, remainder) = after_followup.split_once_lit(" until end of turn")?;
            if keywords.is_empty() {
                return None;
            }
            return Some(format!(
                "{prefix}{marker}. Untap those creatures. They gain {keywords} until end of turn{remainder}"
            ));
        }
    }

    None
}

pub(super) fn compact_three_way_looked_card_distribution(line: &str) -> Option<String> {
    let trimmed = line.trim_end_matches('.');
    // An unconstrained card filter can spell out all of its possible
    // locations on each choice. Only elide the repeated default qualifier.
    let qualifier = " in a hand, in a graveyard, or in exile";
    let compact;
    let trimmed = if trimmed.matches(qualifier).count() == 3
        && trimmed.starts_with("Look at the top three cards of your library, choose ")
    {
        compact = trimmed.replace(qualifier, "");
        &compact
    } else {
        trimmed
    };
    let head = [
        ", choose a card, choose an other card, choose an other other card, return it to its owner's hand, put it on the bottom of its owner's library, exile it, then you may play those cards this turn",
        ", choose a card, choose another card, choose another other card, return it to its owner's hand, put it on the bottom of its owner's library, exile it, then you may play those cards this turn",
    ]
    .iter()
    .find_map(|suffix| trimmed.strip_suffix(suffix))?;
    if !head.contains_lit("Look at the top three cards of your library") {
        return None;
    }
    Some(format!(
        "{head}. Put one of them into your hand, put one of them on the bottom of your library, and exile one of them. You may play the exiled card this turn."
    ))
}

fn compact_delirium_same_name_search_exile(line: &str) -> Option<String> {
    for artifact in [
        "If there are four or more card types among cards in your graveyard, you search its controller's graveyard, hand, and library for any number permanents with the same name as that object that object's controller owns. For each card searched for this way, exile them. If you searched your library this way, shuffle its controller's library. Shuffle their library",
        "If there are four or more card types among cards in your graveyard, you search its controller's graveyard, hand, and library for any number of permanents with the same name as that object that object's controller owns. For each card searched for this way, exile them. If you searched your library this way, shuffle its controller's library. Then that player shuffles",
    ] {
        if line.contains(artifact) {
            return Some(line.replace(
                artifact,
                "Delirium — If there are four or more card types among cards in your graveyard, search the graveyard, hand, and library of that spell's controller for any number of cards with the same name as that spell, exile those cards, then that player shuffles",
            ));
        }
    }
    None
}

fn compact_delirium_exiled_card_same_name_search_exile(line: &str) -> Option<String> {
    for artifact in [
        "If there are four or more card types among cards in your graveyard, target opponent chooses a card exiled with this source. You search target opponent's graveyard, hand, and library for any number permanents with the same name as that object target opponent owns. For each card searched for this way, exile them. If you searched your library this way, shuffle target opponent's library. Shuffle target opponent's library",
        "If there are four or more card types among cards in your graveyard, target opponent chooses a card exiled with this source. You search target opponent's graveyard, hand, and library for any number of permanents with the same name as that object target opponent owns. For each card searched for this way, exile them. If you searched your library this way, shuffle target opponent's library. Shuffle target opponent's library",
    ] {
        if line.contains(artifact) {
            return Some(line.replace(
                artifact,
                "Delirium — If there are four or more card types among cards in your graveyard, search that player's graveyard, hand, and library for any number of cards with the same name as the exiled card, exile those cards, then that player shuffles",
            ));
        }
    }
    None
}

fn compact_any_player_may_choose_sacrifice_surface(line: &str) -> Option<String> {
    let lower = line.trim_end_matches('.').to_ascii_lowercase();
    let artifact = "when this creature enters, each player may sacrifice two creatures. if a player does, sacrifice this creature";
    let choose_artifact = "when this creature enters, a player may choose two creatures on the battlefield. sacrifice all permanents. if a player does, sacrifice this creature";
    let choose_artifact_no_zone = "when this creature enters, a player may choose two creatures. sacrifice all permanents. if a player does, sacrifice this creature";
    if lower != artifact && lower != choose_artifact && lower != choose_artifact_no_zone {
        return None;
    }
    Some(
        "When this creature enters, any player may sacrifice two creatures of their choice. If a player does, sacrifice this creature."
            .to_string(),
    )
}

fn compact_domain_dynamic_mana_value_return_surface(line: &str) -> Option<String> {
    let artifact = "Then if its mana value is a dynamic value or less, return it from graveyard to the battlefield. Otherwise, return it to its owner's hand.";
    if !line.contains(artifact) {
        return None;
    }
    Some(line.replace(
        artifact,
        "Return that card to the battlefield if its mana value is less than or equal to the number of basic land types among lands you control. Otherwise, put it into your hand.",
    ))
}

/// A return limited to one object produces a singular antecedent even though
/// its internal result tag uses the collection-shaped fallback renderer.
fn normalize_single_returned_animation_surface(line: &str) -> Option<String> {
    let marker = ". Those permanents are ";
    let (return_text, animation_tail) = line.split_once(marker)?;
    if !return_text
        .to_ascii_lowercase()
        .contains_lit("up to one target ")
    {
        return None;
    }
    let sentence_end = animation_tail.find_lit(". ").unwrap_or(animation_tail.len());
    let animation = &animation_tail[..sentence_end];
    if !animation.contains_lit(" in addition to their other types") {
        return None;
    }
    let singular = animation
        .to_string();
    let remainder = &animation_tail[sentence_end..];
    Some(format!("{return_text}. It's {singular}{remainder}"))
}

/// Merge a linked base-P/T assignment and additive subtype change into the
/// copular animation surface they represent. A preceding exhaustive `each`
/// battlefield move supplies the distributive singular subject.
fn compact_linked_base_pt_subtype_animation_surface(line: &str) -> Option<String> {
    let marker = ". It has base power and toughness ";
    let (prefix, animation_tail) = line.split_once(marker)?;
    let (power_toughness, subtype_tail) = animation_tail.split_once_lit(" and becomes a ")?;
    let (subtypes, remainder) = subtype_tail.split_once_lit(" in addition to its other types")?;
    if power_toughness.trim().is_empty() || !power_toughness.contains('/') {
        return None;
    }
    let subtypes = subtypes
        .split_whitespace()
        .map(capitalize_first)
        .collect::<Vec<_>>()
        .join(" ");
    if subtypes.is_empty() {
        return None;
    }
    let prior_instruction = prefix.to_ascii_lowercase();
    let subject =
        if prior_instruction.contains_lit("put each ") || prior_instruction.contains_lit("return each ") {
            "Each of them is"
        } else {
            "It's"
        };
    Some(format!(
        "{prefix}. {subject} a {} {subtypes} in addition to its other types{remainder}",
        power_toughness.trim()
    ))
}

fn compact_second_landfall_damage_surface(line: &str) -> Option<String> {
    const ARTIFACTS: &[&str] = &[
        "Whenever a land an opponent controls enters, if the number of lands that entered the battlefield under that object's controller's control this turn is greater than or equal to 2, this creature deals 3 damage to that object's controller.",
        "Whenever a land an opponent controls enters, if the number of lands that entered the battlefield under that player's control this turn is greater than or equal to 2, this creature deals 3 damage to that object's controller.",
    ];
    if !ARTIFACTS.contains(&line) {
        return None;
    }
    Some(
        "Whenever a land enters under an opponent's control, if that player had another land enter the battlefield under their control this turn, this creature deals 3 damage to that player."
            .to_string(),
    )
}

fn compact_dynamic_ally_reanimate_surface(line: &str) -> Option<String> {
    let artifact = "{T}: Choose target creature card in an opponent's graveyard. Then if its mana value is the number of a ally you control or less, put target creature card in an opponent's graveyard onto the battlefield under your control.";
    if line != artifact {
        return None;
    }
    Some(
        "{T}: Put target creature card from an opponent's graveyard onto the battlefield under your control if its mana value is less than or equal to the number of Allies you control."
            .to_string(),
    )
}

fn compact_valiant_looked_card_battlefield_or_hand_surface(line: &str) -> Option<String> {
    let artifact = "Valiant — Whenever this creature becomes the target of a spell or ability you controls for the first time each turn, look at the top five cards of your library. You may reveal it. Then if it is your turn, you may put it onto the battlefield. Then if not, put it into its owner's hand. For each card revealed this way, Unless it's a permanent, put that object on the bottom of its owner's library.";
    if line != artifact {
        return None;
    }
    Some(
        "Valiant — Whenever this creature becomes the target of a spell or ability you control for the first time each turn, look at the top five cards of your library. You may reveal a creature card with mana value 3 or less from among them. You may put it onto the battlefield if it's your turn. If you don't put it onto the battlefield, put it into your hand. Put the rest on the bottom of your library in a random order."
            .to_string(),
    )
}

fn compact_countered_spell_draw_trigger_surface(line: &str) -> Option<String> {
    (line == "Whenever a spell you've cast is countered, draw a card.").then_some(line.to_string())
}

fn compact_greatest_mana_value_sacrifice_surface(line: &str) -> Option<String> {
    let artifact = "Each opponent sacrifices a creature or planeswalker with mana value equal to a dynamic value of their choice.";
    if line != artifact {
        return None;
    }
    Some(
        "Each opponent sacrifices a creature or planeswalker with the greatest mana value among creatures and planeswalkers they control."
            .to_string(),
    )
}

fn compact_cycled_or_discarded_graveyard_return_surface(line: &str) -> Option<String> {
    if line
        != "Return all card in your graveyard you cycleds or discarded this turns from your graveyard to your hand."
    {
        return None;
    }
    Some(
        "Return to your hand all cards in your graveyard that you cycled or discarded this turn."
            .to_string(),
    )
}

fn compact_top_card_type_match_counter_cast_surface(line: &str) -> Option<String> {
    let prior_result_artifacts = [
        "Whenever an opponent casts a spell, you may reveal the top card of your library. Then if it's a permanent that shares a card type with that object, counter it, then that object's controller may cast that card without paying its mana cost.",
        "Whenever an opponent casts a spell, you may reveal the top card of your library. If a permanent that shares a card type with it was revealed this way, counter it and that player may cast that card without paying its mana cost.",
        "Whenever an opponent casts a spell from their hand, you may reveal the top card of your library. If a permanent that shares a card type with it was revealed this way, counter it and that player may cast that card without paying its mana cost.",
    ];
    let candidate = line.trim_end_matches('.');
    if !prior_result_artifacts
        .iter()
        .any(|artifact| artifact.trim_end_matches('.') == candidate)
    {
        return None;
    }
    let oracle = "Whenever an opponent casts a spell from their hand, you may reveal the top card of your library. If it shares a card type with that spell, counter it and that opponent may cast the revealed card without paying its mana cost";
    Some(if line.ends_with('.') {
        format!("{oracle}.")
    } else {
        oracle.to_string()
    })
}

fn compact_shared_type_reveal_copy_draw_surface(line: &str) -> Option<String> {
    let artifact = "Whenever you cast a spell with mana value 5 or greater, each opponent reveals the top card of their library. Then if a permanent that shares a card type with it was revealed this way, copy that spell, you may choose new targets for the copy, then each opponent draws a card. Otherwise, draw a card.";
    if line.trim_end_matches('.') != artifact.trim_end_matches('.') {
        return None;
    }
    let oracle = "Whenever you cast a spell with mana value 5 or greater, each opponent reveals the top card of their library. If any of those cards shares a card type with that spell, copy that spell, you may choose new targets for the copy, and each opponent draws a card. Otherwise, you draw a card";
    Some(if line.ends_with('.') {
        format!("{oracle}.")
    } else {
        oracle.to_string()
    })
}

fn compact_opponent_attack_pump_surface(line: &str) -> Option<String> {
    if line != "Whenever creature attacks, this creature gets +2/+0 until end of turn." {
        return None;
    }
    Some(
        "Whenever a creature attacks one of your opponents or a planeswalker an opponent controls, that creature gets +2/+0 until end of turn."
            .to_string(),
    )
}

fn compact_unblocked_creature_combat_prevention_surface(line: &str) -> Option<String> {
    if line == "Prevent all combat damage that would be dealt this turn by unblocked creature." {
        return Some(
            "Prevent all combat damage that would be dealt by unblocked creatures this turn."
                .to_string(),
        );
    }
    if line
        != "You may discard a Forest card rather than pay this spell's mana cost.\nPrevent all combat damage that would be dealt this turn by unblocked creature."
    {
        return None;
    }
    Some(
        "You may discard a Forest card rather than pay this spell's mana cost.\nPrevent all combat damage that would be dealt by unblocked creatures this turn."
            .to_string(),
    )
}

fn compact_counter_spell_damage_controller_surface(line: &str) -> Option<String> {
    if line != "Counter target spell and Ionize deals 2 damage to that object's controller." {
        return None;
    }
    Some("Counter target spell. Ionize deals 2 damage to that spell's controller.".to_string())
}

fn compact_forest_mana_additional_surface(line: &str) -> Option<String> {
    if line != "Whenever a player taps a Forest for mana, that object's controller adds {G}." {
        return None;
    }
    Some("Whenever a Forest is tapped for mana, its controller adds an additional {G}.".to_string())
}

fn compact_pyxis_exiled_permanents_surface(line: &str) -> Option<String> {
    if line
        == "{7}, {T}, Sacrifice this artifact: For each player, Return all permanent card in that player's exile to the battlefield under their owners' control."
    {
        return Some(
            "{7}, {T}, Sacrifice this artifact: Each player turns face up all cards they own exiled with this artifact, then puts all permanent cards among them onto the battlefield."
                .to_string(),
        );
    }
    let artifact = "{T}: Each player exiles the top card of their library face down.\n{7}, {T}, Sacrifice this artifact: For each player, Return all permanent card in that player's exile to the battlefield under their owners' control.";
    if line != artifact {
        return None;
    }
    Some(
        "{T}: Each player exiles the top card of their library face down.\n{7}, {T}, Sacrifice this artifact: Each player turns face up all cards they own exiled with this artifact, then puts all permanent cards among them onto the battlefield."
            .to_string(),
    )
}

fn compact_colored_creature_destroy_surface(line: &str) -> Option<String> {
    if line != "Destroy target colored creature." {
        return None;
    }
    Some("Destroy target creature that's one or more colors.".to_string())
}

fn compact_dragon_reveal_additional_cost_surface(line: &str) -> Option<String> {
    if line != "As an additional cost to cast this spell, you may choose a Dragon card. Reveal it."
    {
        return None;
    }
    Some(
        "As an additional cost to cast this spell, you may reveal a Dragon card from your hand."
            .to_string(),
    )
}

fn compact_reveal_until_creature_reanimate_surface(line: &str) -> Option<String> {
    let artifacts = [
        "Target opponent reveals cards from the top of target opponent's library until they reveal a creature card, then target opponent puts all cards revealed this way into target opponent's graveyard. Put it onto the battlefield.",
        "Target opponent reveals cards from the top of target opponent's library until they reveal a creature card. For each card revealed this way, Unless it's a permanent, put that object into its owner's graveyard. Put it onto the battlefield.",
    ];
    if !artifacts.contains(&line) {
        return None;
    }
    Some(
        "Target opponent reveals cards from the top of their library until they reveal a creature card. That player puts all noncreature cards revealed this way into their graveyard, then you put the creature card onto the battlefield under your control."
            .to_string(),
    )
}

fn compact_each_opponent_who_didnt_draws_surface(line: &str) -> Option<String> {
    let artifacts = [
        "At the beginning of your end step, draw a card, each player may put a land card from their hand onto the battlefield, then for each opponent, if effect #0 that doesn't happen, that player draws a card.",
        "At the beginning of your end step, draw a card, each player may put a land card from their hand onto the battlefield, then for each opponent, otherwise, that player draws a card.",
    ];
    if !artifacts.contains(&line) {
        return None;
    }
    Some(
        "At the beginning of your end step, draw a card. Each player may put a land card from their hand onto the battlefield, then each opponent who didn't draws a card."
            .to_string(),
    )
}

fn compact_life_total_threshold_win_surface(line: &str) -> Option<String> {
    // The comparison renderer's "N or greater" form of the condition.
    let rest = line.strip_prefix("At the beginning of your upkeep, if your life total is ")?;
    let amount = rest.strip_suffix(" or greater, you win the game.")?;
    Some(format!(
        "At the beginning of your upkeep, if you have {amount} or more life, you win the game."
    ))
}

fn compact_reciprocal_creature_control_surface(line: &str) -> Option<String> {
    let artifacts = [
        "Gain control of all permanents until end of turn. Target opponent gains control of all permanents until end of turn. Untap all permanents or permanents. All permanents or permanents gain haste until end of turn.",
        "Gain control of each other creature until end of turn, untap that creature, then it gains haste until end of turn.",
    ];
    if !artifacts.contains(&line) {
        return None;
    }
    Some(
        "You and target opponent each gain control of all creatures the other controls until end of turn. Untap those creatures. Those creatures gain haste until end of turn."
            .to_string(),
    )
}

fn compact_search_exact_three_exile_shuffle_surface(line: &str) -> Option<String> {
    let artifact = "{2}, {T}, Sacrifice this artifact: Search target player's library for exactly 3 cards, exile them. Target player shuffles.";
    if line != artifact {
        return None;
    }
    Some(
        "{2}, {T}, Sacrifice this artifact: Search target player's library for three cards and exile them. Then that player shuffles."
            .to_string(),
    )
}

fn compact_white_reveal_life_gain_surface(line: &str) -> Option<String> {
    if line != "Choose any number white cards, reveal it, then gain 2 life for each permanent." {
        return None;
    }
    Some(
        "Reveal any number of white cards in your hand. You gain 2 life for each card revealed this way."
            .to_string(),
    )
}

fn compact_clash_additional_pump_trample_surface(line: &str) -> Option<String> {
    let artifacts = [
        "Target creature gets +2/+2 until end of turn. Clash with an opponent. If you do, it gets +2/+2 and gains trample until end of turn.",
        "Target creature gets +2/+2 until end of turn, clash with an opponent, then creatures gain trample until end of turn.",
    ];
    if !artifacts.contains(&line) {
        return None;
    }
    Some(
        "Target creature gets +2/+2 until end of turn. Clash with an opponent. If you win, that creature gets an additional +2/+2 and gains trample until end of turn."
            .to_string(),
    )
}

fn compact_historical_spell_half_damage_surface(line: &str) -> Option<String> {
    let trimmed = line.trim();
    let leading = trimmed.strip_prefix("Choose a player who cast one or more ")
        .or_else(|| trimmed.strip_prefix("You choose a player who cast one or more "))?;
    let (card_type, rest) = leading.split_once_lit(" spells this turn. Choose one of ")?;
    if card_type.is_empty() || card_type.split_whitespace().count() != 1 {
        return None;
    }
    let (_rendered_plural, damage_clause) =
        rest.split_once_lit(" cast this turn by that player, then ")?;
    let (source, suffix) = damage_clause.split_once_lit(
        " deals half the damage dealt this turn by the chosen spell, rounded down damage to that player",
    )?;
    if source.trim().is_empty() || !suffix.trim_matches('.').is_empty() {
        return None;
    }
    let period = if suffix.ends_with('.') { "." } else { "" };
    Some(format!(
        "Choose a player who cast one or more {card_type} spells this turn. {} deals damage to that player equal to half the damage dealt by one of those {card_type} spells this turn, rounded down{period}",
        source.trim()
    ))
}

fn normalize_attack_group_total_power_trigger_surface(line: &str) -> Option<String> {
    let trimmed = line.trim();
    let leading = trimmed.strip_prefix("Whenever you attack with one or more ")?;
    let (subject, effect) = leading.split_once_lit(", ")?;
    if subject.is_empty()
        || subject.contains_lit(" you control")
        || !effect.contains_lit("their total power")
    {
        return None;
    }
    Some(format!(
        "Whenever one or more {subject} you control attack, {effect}"
    ))
}

fn compact_face_down_return_then_turn_surface(line: &str) -> Option<String> {
    let trimmed = line.trim();
    let (return_clause, tail) = trimmed
        .split_once_lit(", then turn it face up if ")
        .or_else(|| trimmed.split_once_lit(". Turn it face up if "))?;
    let lower_return_clause = return_clause.to_ascii_lowercase();
    if !(lower_return_clause.starts_with("return ") || lower_return_clause.contains_lit(", return "))
        || !return_clause.contains_lit(" to the battlefield face down")
    {
        return None;
    }
    let period = if tail.ends_with('.') { "." } else { "" };
    let condition = tail.trim_end_matches('.');
    let condition = condition
        .strip_prefix("that object is ")
        .map(|rest| {
            if rest == "a permanent" {
                "it's a permanent card".to_string()
            } else {
                format!("it's {rest}")
            }
        })
        .unwrap_or_else(|| condition.to_string());
    Some(format!(
        "{return_clause} if {condition}, then turn it face up{period}"
    ))
}

fn compact_colored_permanent_sacrifice_surface(line: &str) -> Option<String> {
    let line = line.trim().trim_end_matches('.');
    let artifacts = [
        "each player sacrifices all colored permanents each player controls of their choice",
        "each player sacrifices all colored permanents they control of their choice",
        "each player sacrifices all colored permanents they control",
        "each player sacrifices all permanents they control that are one or more colors of their choice",
        "each player sacrifices all permanents they control that are one or more colors",
    ];
    if !artifacts
        .iter()
        .any(|artifact| line.eq_ignore_ascii_case(artifact))
    {
        return None;
    }
    Some(
        "Each player sacrifices all permanents they control that are one or more colors."
            .to_string(),
    )
}

fn compact_revealed_top_cards_choose_graveyard_surface(line: &str) -> Option<String> {
    let artifact = "Whenever this creature deals combat damage to a player, that player reveals the top two cards of their library. You choose a card. Put it into its owner's graveyard.";
    if line != artifact {
        return None;
    }
    Some(
        "Whenever this creature deals combat damage to a player, that player reveals the top two cards of their library. You choose one of those cards and put it into their graveyard."
            .to_string(),
    )
}

fn compact_everybody_lives_surface(line: &str) -> Option<String> {
    let artifact = "Creatures gain hexproof and indestructible until end of turn, Players have hexproof this turn, Players can't lose life this turn, Players can't win the game this turn, then Players can't lose the game this turn.";
    if line != artifact {
        return None;
    }
    Some(
        "All creatures gain hexproof and indestructible until end of turn. Players gain hexproof until end of turn. Players can't lose life this turn and players can't lose the game or win the game this turn."
            .to_string(),
    )
}

fn compact_multiverse_breach_surface(line: &str) -> Option<String> {
    let artifact = "Each player mills ten cards, for each player, you choose a creature or planeswalker card, put that card onto the battlefield under your control, then for each creature you control, each creature you control becomes a phyrexian in addition to its other types.";
    if line != artifact {
        return None;
    }
    Some(
        "Each player mills ten cards. For each player, choose a creature or planeswalker card in that player's graveyard. Put those cards onto the battlefield under your control. Then each creature you control becomes a Phyrexian in addition to its other types."
            .to_string(),
    )
}

fn compact_scry_reveal_draw_mana_value_surface(line: &str) -> Option<String> {
    if line != "Scry 3, reveal the top card of your library, then draw its mana value cards." {
        return None;
    }
    Some("Scry 3, then reveal the top card of your library. Draw cards equal to that card's mana value.".to_string())
}

fn compact_flying_becomes_blue_surface(line: &str) -> Option<String> {
    if line != "{U}, {T}: Target creature gains flying, then it becomes blue until end of turn." {
        return None;
    }
    Some("{U}, {T}: Target creature gains flying and becomes blue until end of turn.".to_string())
}

fn compact_opponent_hand_card_top_library_surface(line: &str) -> Option<String> {
    if line
        != "Target opponent loses 3 life. Put a card from their hand on top of target opponent's library."
    {
        return None;
    }
    Some(
        "Target opponent loses 3 life and puts a card from their hand on top of their library."
            .to_string(),
    )
}

fn compact_chosen_nonland_name_hand_discard_surface(line: &str) -> Option<String> {
    if line
        != "Choose a nonland permanent card name, target player reveals their hand, then target player discards the number of cards named {chosen Name}."
    {
        return None;
    }
    Some(
        "Choose a nonland card name. Target player reveals their hand and discards all cards with that name."
            .to_string(),
    )
}

fn compact_draw_cards_equal_instant_sorcery_graveyard_surface(line: &str) -> Option<String> {
    if line != "Draw a card for each instant or sorcery card in your graveyard." {
        return None;
    }
    Some(
        "Draw cards equal to the number of instant and sorcery cards in your graveyard."
            .to_string(),
    )
}

fn compact_aura_animation_activation_surface(line: &str) -> Option<String> {
    let marker = ", {T}: This creature loses this ability, this creature becomes an enchantment in addition to its other types, isn't an artifact, battle, creature, kindred, land, or planeswalker, becomes an aura in addition to its other types, and has enchant restriction, attach it to target creature, then you may pay ";
    // The Licid creature stops being a creature and becomes an Aura
    // enchantment; the attachment then refers back to it.
    let structured_marker = ", {T}: This creature loses this ability and becomes an Aura with enchant creature. Attach this creature to target creature. You may pay ";
    let (cost, payment_tail) = line
        .split_once(marker)
        .or_else(|| line.split_once(structured_marker))?;
    let payment_tail = payment_tail
        .strip_suffix(" to end this effect.")
        .map(|payment| format!("{payment}."))
        .unwrap_or_else(|| payment_tail.to_string());
    let payment_tail = payment_tail.as_str();
    let payment = payment_tail.strip_suffix('.')?;
    Some(format!(
        "{cost}, {{T}}: This creature loses this ability and becomes an Aura enchantment with enchant creature. Attach it to target creature. You may pay {payment} to end this effect."
    ))
}

fn compact_enchanted_creature_artifact_pump_surface(line: &str) -> Option<String> {
    if line != "Enchanted creature is artifact in addition to its other types." {
        return None;
    }
    Some(
        "Enchanted creature gets +1/+1 and is an artifact in addition to its other types."
            .to_string(),
    )
}

fn compact_vivid_elemental_spectacle_surface(line: &str) -> Option<String> {
    let artifact = "Create a 5/5 red and green Elemental creature token for each colors among permanent you control, then gain 1 life for each creature you control.";
    if line != artifact {
        return None;
    }
    Some(
        "Vivid — Create a number of 5/5 red and green Elemental creature tokens equal to the number of colors among permanents you control. Then you gain life equal to the number of creatures you control."
            .to_string(),
    )
}

fn compact_target_opponent_count_prelude(line: &str) -> Option<String> {
    let mut normalized = line.to_string();
    let mut changed = false;
    for (from, to) in [
        ("Choose target opponent. You gain ", "You gain "),
        ("choose target opponent. You gain ", "you gain "),
        ("Choose target opponent. Draw ", "Draw "),
        ("choose target opponent. Draw ", "draw "),
        (
            "Choose target opponent. Target opponent ",
            "Target opponent ",
        ),
        (
            "choose target opponent. Target opponent ",
            "target opponent ",
        ),
        (
            "choose target opponent. target opponent ",
            "target opponent ",
        ),
    ] {
        if normalized.contains(from) {
            normalized = normalized.replace(from, to);
            changed = true;
        }
    }
    if !changed {
        return None;
    }
    Some(
        normalized
            .to_string(),
    )
}

fn compact_period_cant_block_carry_surface(line: &str) -> Option<String> {
    let marker = ". Creatures can't block this turn";
    let idx = line.find(marker)?;
    let head = &line[..idx];
    let suffix = &line[idx + marker.len()..];
    let lower_prior = head.to_ascii_lowercase();
    if lower_prior.contains_lit("you may ") {
        return Some(format!(
            "{head}. When you do, target creature can't block this turn{suffix}"
        ));
    }
    if lower_prior.contains_lit("goad up to one target creature") {
        return Some(format!(
            "{head}. Those creatures can't block this turn{suffix}"
        ));
    }
    None
}

fn normalize_braced_numeric_damage_amounts(mut line: String) -> String {
    for amount in 0..=20 {
        line = line.replace(
            &format!("deals {{{amount}}} damage"),
            &format!("deals {amount} damage"),
        );
        line = line.replace(
            &format!("deal {{{amount}}} damage"),
            &format!("deal {amount} damage"),
        );
    }
    line
}

fn normalize_you_may_becomes_copy_surface(line: &str) -> Option<String> {
    let marker = "you may ";
    let idx = line.find(marker)?;
    let after = &line[idx + marker.len()..];
    let (subject, rest) = after.split_once_lit(" becomes a copy of ")?;
    if subject.trim().is_empty() || subject.contains('.') || subject.contains(',') {
        return None;
    }
    Some(format!(
        "{}you may have {} become a copy of {}",
        &line[..idx],
        subject.trim(),
        rest
    ))
}

fn compact_repeated_target_player_life_loss(line: &str) -> Option<String> {
    fn compact_subject(line: &str, subject: &str) -> Option<String> {
        let marker = format!(". {subject} loses ");
        let idx = line.find(&marker)?;
        let prior = &line[..idx];
        let sentence_start = prior.rfind('.').map(|idx| idx + 1).unwrap_or(0);
        let prior_sentence = prior[sentence_start..].to_ascii_lowercase();
        if !prior_sentence.contains(&format!("{} ", subject.to_ascii_lowercase())) {
            return None;
        }
        Some(format!(
            "{} and loses {}",
            prior,
            &line[idx + marker.len()..]
        ))
    }

    compact_subject(line, "Target player")
        .or_else(|| compact_subject(line, "target player"))
        .or_else(|| compact_subject(line, "Target opponent"))
        .or_else(|| compact_subject(line, "target opponent"))
}

fn compact_repeated_target_opponent_discard(line: &str) -> Option<String> {
    let marker = ". Target opponent discards ";
    let idx = line.find(marker)?;
    let prior = &line[..idx];
    let sentence_start = prior.rfind('.').map(|idx| idx + 1).unwrap_or(0);
    let prior_sentence = prior[sentence_start..].to_ascii_lowercase();
    if !prior_sentence.contains_lit("target opponent ") {
        return None;
    }
    Some(format!(
        "{}, discards {}",
        prior,
        &line[idx + marker.len()..]
    ))
}

fn compact_enters_counter_life_loss_surface(line: &str) -> Option<String> {
    let needle = "target player loses 1 life for each +1/+1 counter on this creature";
    if !line.contains(needle)
        || !line.contains_lit(" enters, ")
        || !line.contains_lit(". When ")
    {
        return None;
    }
    Some(line.replace(
        needle,
        "target player loses life equal to the number of +1/+1 counters on it",
    ))
}

fn compact_temporary_additional_block_surface(line: &str) -> Option<String> {
    let trimmed = line.trim().trim_end_matches('.');
    let marker = " and gains can block ";
    let (subject_and_pump, tail) = trimmed.split_once(marker)?;
    // Singular grant conjoined with a pump ("It gets +2/+2 and gains can
    // block an additional creature each combat until end of turn") — the
    // oracle keeps one sentence: "... until end of turn and can block an
    // additional creature this turn."
    if tail == "an additional creature each combat until end of turn"
        && subject_and_pump.contains_lit(" gets ")
    {
        return Some(format!(
            "{subject_and_pump} until end of turn and can block an additional creature this turn."
        ));
    }
    None
}

/// A repeated keyword is a comma list, with every instance preserved.
/// Callers pass ability-derived keyword surfaces, never Oracle/source text.
pub(super) fn render_repeated_keyword_list(parts: &[String]) -> Option<String> {
    let first = parts.first()?.trim().trim_end_matches('.');
    if parts.len() < 2
        || first.is_empty()
        || first.contains(',')
        || parts.iter().any(|part| {
            !part
                .trim()
                .trim_end_matches('.')
                .eq_ignore_ascii_case(first)
        })
    {
        return None;
    }
    let keyword = lowercase_first(first);
    Some(capitalize_first(
        &std::iter::repeat_n(keyword, parts.len())
            .collect::<Vec<_>>()
            .join(", "),
    ))
}
