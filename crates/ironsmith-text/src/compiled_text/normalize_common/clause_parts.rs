//! Typed clause parts.
//!
//! An effect's sentence is assembled from a subject, a verb and the rest of
//! the predicate at one point in its renderer. A composer that needs the
//! predicate under another subject ("Each player who received no votes may
//! put ...", "you may have target opponent draw a card") asks the renderer
//! for the clause in parts instead of taking the finished sentence apart: it
//! names the effect whose clause it wants split, and that effect's renderer
//! hands back the subject it would have printed and the predicate with the
//! verb inflected as requested.

use super::*;
use std::cell::RefCell;

/// How the verb of a split clause's predicate is inflected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PredicateVerb {
    /// The form that agrees with the subject the clause would have printed
    /// ("that player draws", "you draw").
    Stated,
    /// The plain form, as after "you", "may" or "have <someone>" ("draw").
    Plain,
    /// The third-person singular form ("draws").
    ThirdPerson,
    /// No verb: the predicate is only what follows it (the object or
    /// amount), after the space that separated the two.
    Omitted,
}

/// Who performs a split clause.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ClauseActor {
    /// A player; the controller's implied "you" of an imperative included.
    Player(PlayerFilter),
    /// A player the renderer chose from a target or object reference.
    Chosen(ChooseSpec),
    /// Whoever the sentence addresses: the effect names no performer of its
    /// own, so its instruction ("put a +1/+1 counter on ...") is the
    /// controller's by default and another player's under that player's
    /// "may".
    Addressee,
}

impl ClauseActor {
    /// The actor a player-denoting `spec` names.
    pub(crate) fn of_spec(spec: &ChooseSpec) -> Self {
        match spec {
            ChooseSpec::Player(player) => Self::Player(player.clone()),
            ChooseSpec::SourceController => Self::Player(PlayerFilter::You),
            other => Self::Chosen(other.clone()),
        }
    }
}

/// One effect's clause, split where its renderer assembled it.
#[derive(Clone, Debug)]
pub(crate) struct EffectClause {
    /// Who performs the clause.
    pub(crate) actor: ClauseActor,
    /// The subject the sentence would have printed; "you" for an imperative
    /// whose subject is implied.
    pub(crate) subject: String,
    /// The verb and everything after it.
    pub(crate) predicate: String,
    /// The plain form of the verb the renderer opened the predicate with
    /// ("sacrifice"), whatever form the composer asked for.
    pub(crate) plain_verb: String,
}

/// A part of a clause that follows its object, which a composer can take
/// apart from the rest of the predicate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClauseTail {
    /// Where the object goes ("to its owner's hand", "onto the battlefield
    /// under your control", "to that player's mana pool").
    Destination,
    /// How long the clause lasts, in the standard wording of its duration
    /// and closing the clause ("until end of turn"), or opening it ("Until
    /// end of turn, ...").
    Duration,
    /// How long the clause lasts, stated inside its predicate or in the
    /// clause's own words ("attacks this turn if able", "gets +1/+0 until
    /// end of turn for each ..."): the clause reads on past it.
    InlineDuration,
    /// The definition of a variable the clause uses (", where X is ...").
    WhereX,
}

/// A part of a clause that precedes its subject.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClauseLead {
    /// The subject the clause's predicate is about, with the space that
    /// separates the two ("target creature ", "it ").
    Subject,
}

/// One effect's clause as its renderer assembled it, with the parts a
/// composer asked for taken out of the text.
#[derive(Clone, Debug)]
pub(crate) struct ClauseShape {
    /// Who performs the clause and the subject the sentence would have
    /// printed, when the composer asked for the subject and the renderer
    /// assembled the clause from a subject and a verb.
    pub(crate) subject: Option<(ClauseActor, String)>,
    /// The clause without its withheld parts.
    pub(crate) text: String,
    /// The withheld leading part, as the renderer would have printed it.
    pub(crate) lead: Option<String>,
    /// The withheld trailing parts, as the renderer would have printed them.
    tails: Vec<(ClauseTail, String)>,
}

impl ClauseShape {
    /// The withheld trailing part of `kind`; `None` when the renderer
    /// assembled its clause without one.
    pub(crate) fn tail(&self, kind: ClauseTail) -> Option<&str> {
        self.tails.iter().find(|(tail, _)| *tail == kind).map(|(_, text)| text.as_str())
    }
}

struct ClauseRequest {
    /// Address of the effect struct whose clause is wanted in parts.
    leaf: usize,
    verb: PredicateVerb,
    /// Whose clause the composer wants in parts; any other performer's
    /// clause renders whole.
    wanted: Box<dyn Fn(&ClauseActor) -> bool>,
    /// Unanswered until the effect's renderer assembles its lead; then the
    /// subject it handed back, or `None` when the clause renders whole.
    split: Option<Option<(ClauseActor, String)>>,
    /// The plain form of the verb the renderer's lead supplied.
    plain_verb: Option<String>,
    /// Trailing parts the composer wants apart from the text.
    withheld_tails: &'static [ClauseTail],
    tails: Vec<(ClauseTail, String)>,
    /// The leading part the composer wants apart from the text.
    withheld_lead: Option<ClauseLead>,
    lead: Option<String>,
}

thread_local! {
    /// Effects whose clause a composer is rendering in parts (see
    /// [`describe_effect_clause`]).
    static CLAUSE_REQUESTS: RefCell<Vec<ClauseRequest>> = const { RefCell::new(Vec::new()) };
}

/// Address of the effect struct `effect` renders, past the wrappers that
/// only tag or number it.
pub(crate) fn effect_clause_leaf(effect: &Effect) -> usize {
    let effect = structural_unwrap_render_wrappers(effect);
    // The sacrifice renderers work on a view of several effect structs;
    // the view's player field identifies the clause.
    if let Some(sacrifice) = sacrifice_view(effect) {
        return sacrifice_clause_leaf(sacrifice);
    }
    // The token creation renderers work from the creator alone: that field
    // identifies the clause.
    if let Some(create_token) = effect.downcast_ref::<crate::effects::CreateTokenEffect>() {
        return &create_token.controller as *const PlayerFilter as usize;
    }
    std::sync::Arc::as_ptr(&effect.0) as *const () as usize
}

/// The address that identifies a sacrifice's clause (see
/// [`effect_clause_leaf`]).
pub(crate) fn sacrifice_clause_leaf(sacrifice: SacrificeView<'_>) -> usize {
    sacrifice.player as *const PlayerFilter as usize
}

/// The verb form requested for `effect`'s clause, when a composer asked for
/// it in parts with `actor` performing it; `subject` is handed back to that
/// composer. Every lead the effect's renderer assembles while the request
/// stands gets the same answer.
fn take_clause_request<E>(
    effect: &E,
    actor: &ClauseActor,
    subject: &str,
    plain_form: &str,
) -> Option<PredicateVerb> {
    let address = effect as *const E as usize;
    CLAUSE_REQUESTS.with(|cell| {
        let mut requests = cell.borrow_mut();
        let request = requests.iter_mut().rev().find(|request| request.leaf == address)?;
        if request.split.is_none() {
            request.split = Some((request.wanted)(actor).then(|| (actor.clone(), subject.to_string())));
            request.plain_verb = Some(plain_form.to_string());
        }
        request.split.as_ref()?.as_ref().map(|_| request.verb)
    })
}

fn clause_requested<E>(effect: &E) -> bool {
    let address = effect as *const E as usize;
    CLAUSE_REQUESTS.with(|cell| cell.borrow().iter().any(|request| request.leaf == address))
}

/// The verb that opens `effect`'s predicate when a composer asked for its
/// clause in parts; `subject` (who performs it, and the subject the sentence
/// would have printed) is handed back to that composer.
pub(crate) fn split_clause_verb<E>(
    effect: &E,
    subject: impl FnOnce() -> (ClauseActor, String),
    plain_form: &str,
    third_person_form: &str,
) -> Option<String> {
    if !clause_requested(effect) {
        return None;
    }
    let (actor, subject) = subject();
    let verb = take_clause_request(effect, &actor, &subject, plain_form)?;
    Some(
        match verb {
            PredicateVerb::Stated => player_verb_form(&subject, plain_form, third_person_form),
            PredicateVerb::Plain => plain_form,
            PredicateVerb::ThirdPerson => third_person_form,
            PredicateVerb::Omitted => "",
        }
        .to_string(),
    )
}

/// The subject and verb that open `effect`'s clause, "<subject> <verb>"; the
/// verb alone when a composer asked for the clause in parts.
pub(crate) fn clause_lead<E>(
    effect: &E,
    actor: ClauseActor,
    subject: &str,
    plain_form: &str,
    third_person_form: &str,
) -> String {
    split_clause_verb(effect, || (actor, subject.to_string()), plain_form, third_person_form)
        .unwrap_or_else(|| {
            format!("{subject} {}", player_verb_form(subject, plain_form, third_person_form))
        })
}

/// The verb that opens `effect`'s imperative clause ("Create"); inflected
/// and uncapitalized when a composer asked for the clause in parts.
pub(crate) fn imperative_lead<E>(effect: &E, plain_form: &str, third_person_form: &str) -> String {
    split_clause_verb(
        effect,
        || (ClauseActor::Player(PlayerFilter::You), "you".to_string()),
        plain_form,
        third_person_form,
    )
    .unwrap_or_else(|| capitalize_first(plain_form))
}

/// The verb that opens the instruction of `effect`, which names no
/// performer of its own ("Put"); inflected and uncapitalized when a composer
/// asked for the clause in parts.
pub(crate) fn instruction_lead<E>(effect: &E, plain_form: &str, third_person_form: &str) -> String {
    split_clause_verb(
        effect,
        || (ClauseActor::Addressee, "you".to_string()),
        plain_form,
        third_person_form,
    )
    .unwrap_or_else(|| capitalize_first(plain_form))
}

fn player_verb_form<'a>(subject: &str, plain_form: &'a str, third_person_form: &'a str) -> &'a str {
    if matches!(subject, "you" | "they" | "They") {
        plain_form
    } else {
        third_person_form
    }
}

/// A trailing part of `effect`'s clause: `text`, or nothing when a composer
/// asked for that part apart from the clause (it is handed back to it).
pub(crate) fn clause_tail<E>(effect: &E, kind: ClauseTail, text: String) -> String {
    let address = effect as *const E as usize;
    CLAUSE_REQUESTS.with(|cell| {
        let mut requests = cell.borrow_mut();
        let Some(request) = requests
            .iter_mut()
            .rev()
            .find(|request| request.leaf == address && request.withheld_tails.contains(&kind))
        else {
            return text;
        };
        request.tails.retain(|(tail, _)| *tail != kind);
        request.tails.push((kind, text));
        String::new()
    })
}

/// Whether a composer asked for the trailing part `kind` of `effect`'s clause
/// apart from the clause, so the clause is assembled as if that part still
/// followed it.
pub(crate) fn clause_tail_is_withheld<E>(effect: &E, kind: ClauseTail) -> bool {
    let address = effect as *const E as usize;
    CLAUSE_REQUESTS.with(|cell| {
        cell.borrow()
            .iter()
            .any(|request| request.leaf == address && request.withheld_tails.contains(&kind))
    })
}

/// A leading part of `effect`'s clause: `text`, or nothing when a composer
/// asked for that part apart from the clause (it is handed back to it).
pub(crate) fn clause_leading_part<E>(effect: &E, kind: ClauseLead, text: String) -> String {
    let address = effect as *const E as usize;
    CLAUSE_REQUESTS.with(|cell| {
        let mut requests = cell.borrow_mut();
        let Some(request) = requests
            .iter_mut()
            .rev()
            .find(|request| request.leaf == address && request.withheld_lead == Some(kind))
        else {
            return text;
        };
        request.lead = Some(text);
        String::new()
    })
}

/// Render `render` with the clause of the effect struct at `leaf` in parts:
/// its subject is withheld when `wanted` accepts who performs it (the verb
/// then takes the `verb` form), and so are the trailing parts `tails` and
/// the leading part `lead` where its renderer assembles them.
pub(crate) fn render_clause_shape(
    leaf: usize,
    verb: PredicateVerb,
    wanted: impl Fn(&ClauseActor) -> bool + 'static,
    tails: &'static [ClauseTail],
    lead: Option<ClauseLead>,
    render: impl FnOnce() -> String,
) -> ClauseShape {
    let depth = CLAUSE_REQUESTS.with(|cell| {
        let mut requests = cell.borrow_mut();
        requests.push(ClauseRequest {
            leaf,
            verb,
            wanted: Box::new(wanted),
            split: None,
            plain_verb: None,
            withheld_tails: tails,
            tails: Vec::new(),
            withheld_lead: lead,
            lead: None,
        });
        requests.len() - 1
    });
    let text = render();
    let request = CLAUSE_REQUESTS.with(|cell| {
        let mut requests = cell.borrow_mut();
        requests.truncate(depth + 1);
        requests.pop()
    });
    match request {
        Some(request) => ClauseShape {
            subject: request.split.flatten(),
            text,
            lead: request.lead,
            tails: request.tails,
        },
        None => ClauseShape { subject: None, text, lead: None, tails: Vec::new() },
    }
}

/// `effect`'s clause in parts (see [`render_clause_shape`]); the whole
/// clause when `effect` opens with no clause of its own.
pub(crate) fn describe_effect_shape(
    effect: &Effect,
    verb: PredicateVerb,
    wanted: impl Fn(&ClauseActor) -> bool + 'static,
    tails: &'static [ClauseTail],
    lead: Option<ClauseLead>,
) -> ClauseShape {
    match opening_clause_effect(std::slice::from_ref(effect)) {
        Some(opening) => render_clause_shape(effect_clause_leaf(opening), verb, wanted, tails, lead, || {
            describe_effect(effect)
        }),
        None => ClauseShape { subject: None, text: describe_effect(effect), lead: None, tails: Vec::new() },
    }
}

/// `effect`'s clause with its subject and the trailing parts `tails` taken
/// out where its renderer assembles them, rendered by `render` (see
/// [`render_clause_shape`]).
pub(crate) fn render_effect_predicate(
    effect: &Effect,
    tails: &'static [ClauseTail],
    render: impl FnOnce() -> String,
) -> ClauseShape {
    match opening_clause_effect(std::slice::from_ref(effect)) {
        Some(opening) => render_clause_shape(
            effect_clause_leaf(opening),
            PredicateVerb::Stated,
            |_| false,
            tails,
            Some(ClauseLead::Subject),
            render,
        ),
        None => ClauseShape { subject: None, text: render(), lead: None, tails: Vec::new() },
    }
}

/// `effect`'s imperative clause without its verb: what the controller's
/// instruction acts on and how ("a +1/+1 counter on target creature").
/// `None` when its renderer did not assemble the clause from the implied
/// "you" and a verb.
pub(crate) fn describe_effect_object(effect: &Effect) -> Option<String> {
    describe_effect_clause(effect, PredicateVerb::Omitted, |actor| {
        clause_actor_is(actor, &PlayerFilter::You)
    })
    .ok()
    .map(|clause| clause.predicate)
}

/// Render `render` with the clause of the effect struct at `leaf` split
/// when `wanted` accepts who performs it: its subject is withheld from the
/// text and returned next to it. `Err` carries the whole text when no
/// renderer assembled such a clause for that effect from a subject and verb.
pub(crate) fn render_clause_parts(
    leaf: usize,
    verb: PredicateVerb,
    wanted: impl Fn(&ClauseActor) -> bool + 'static,
    render: impl FnOnce() -> String,
) -> Result<EffectClause, String> {
    let depth = CLAUSE_REQUESTS.with(|cell| {
        let mut requests = cell.borrow_mut();
        requests.push(ClauseRequest {
            leaf,
            verb,
            wanted: Box::new(wanted),
            split: None,
            plain_verb: None,
            withheld_tails: &[],
            tails: Vec::new(),
            withheld_lead: None,
            lead: None,
        });
        requests.len() - 1
    });
    let predicate = render();
    let split = CLAUSE_REQUESTS.with(|cell| {
        let mut requests = cell.borrow_mut();
        requests.truncate(depth + 1);
        requests.pop().and_then(|request| {
            let plain_verb = request.plain_verb.unwrap_or_default();
            request.split.flatten().map(|split| (split, plain_verb))
        })
    });
    match split {
        Some(((actor, subject), plain_verb)) => {
            Ok(EffectClause { actor, subject, predicate, plain_verb })
        }
        None => Err(predicate),
    }
}

/// `effect`'s clause in parts when `wanted` accepts who performs it (see
/// [`render_clause_parts`]).
pub(crate) fn describe_effect_clause(
    effect: &Effect,
    verb: PredicateVerb,
    wanted: impl Fn(&ClauseActor) -> bool + 'static,
) -> Result<EffectClause, String> {
    match opening_clause_effect(std::slice::from_ref(effect)) {
        Some(opening) => {
            render_clause_parts(effect_clause_leaf(opening), verb, wanted, || describe_effect(effect))
        }
        None => Err(describe_effect(effect)),
    }
}

/// [`render_clause_parts`] for a renderer that may decline the shape
/// (`None`); `leaf` is the effect struct whose clause it assembles.
pub(crate) fn render_optional_clause_parts<E>(
    leaf: &E,
    verb: PredicateVerb,
    wanted: impl Fn(&ClauseActor) -> bool + 'static,
    render: impl FnOnce() -> Option<String>,
) -> Option<Result<EffectClause, String>> {
    let mut declined = false;
    let rendered = render_clause_parts(leaf as *const E as usize, verb, wanted, || {
        render().unwrap_or_else(|| {
            declined = true;
            String::new()
        })
    });
    (!declined).then_some(rendered)
}

/// The effect of `effects` whose clause opens their rendering: a bare
/// target declaration prints nothing of its own, and a sequence opens with
/// its own first clause.
pub(crate) fn opening_clause_effect(effects: &[Effect]) -> Option<&Effect> {
    let opening = effects.iter().find(|effect| {
        effect
            .downcast_ref::<crate::effects::TargetOnlyEffect>()
            .is_none_or(|target_only| target_only.chooser.is_some())
    })?;
    let opening = structural_unwrap_render_wrappers(opening);
    match opening.downcast_ref::<crate::effects::SequenceEffect>() {
        Some(sequence) => opening_clause_effect(&sequence.effects),
        None => Some(opening),
    }
}

/// The clause list of `effects` with its opening clause in parts when
/// `wanted` accepts who performs it: that subject is withheld, the rest
/// renders as usual.
pub(crate) fn describe_effect_list_clause(
    effects: &[Effect],
    verb: PredicateVerb,
    wanted: impl Fn(&ClauseActor) -> bool + 'static,
) -> Result<EffectClause, String> {
    match opening_clause_effect(effects) {
        Some(opening) => render_clause_parts(effect_clause_leaf(opening), verb, wanted, || {
            describe_effect_list(effects)
        }),
        None => Err(describe_effect_list(effects)),
    }
}

/// Whether `actor` is the player `player`; an instruction with no
/// performer of its own is the controller's.
pub(crate) fn clause_actor_is(actor: &ClauseActor, player: &PlayerFilter) -> bool {
    match actor {
        ClauseActor::Player(acting) => acting == player,
        ClauseActor::Addressee => *player == PlayerFilter::You,
        ClauseActor::Chosen(_) => false,
    }
}
