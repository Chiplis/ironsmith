import { indexFormatCatalog, installFormatAliases } from './format-catalog-index.js';
import { PUBLIC_FORMATS, usesCommanders } from './formats.js';
import { deckCardBaseName, deckColorNoteProblem } from '../deck-color-notes.js';
let catalog;
let loading;
export async function loadFormatCatalog() {
  const load = async () => {
    if (typeof Worker === 'function') return new Promise((resolve, reject) => {
      const worker = new Worker(new URL('../../workers/formatCatalogWorker.js', import.meta.url), { type: 'module' });
      worker.onmessage = ({ data: result }) => {
        worker.terminate();
        if (result.error) { reject(new Error(result.error)); return; }
        installFormatAliases(result.data.cards, result.aliases);
        resolve(result.data);
      };
      worker.onerror = event => { worker.terminate(); reject(new Error(event.message || 'Could not load card legality catalog')); };
      worker.postMessage({ type: 'load' });
    });
    const response = await fetch(new URL('./format-catalog.generated.json', import.meta.url));
    if (!response.ok) throw new Error('Card legality catalog unavailable. Try again before joining.');
    const data = await response.json();
    if (!data.cards || !data.sourceUpdatedAt) throw new Error('Invalid card legality catalog');
    indexFormatCatalog(data.cards);
    return data;
  };
  if (!loading) loading = load().then(data => {
    catalog = data;
    return data;
  }).catch(error => { loading = null; throw error; });
  return loading;
}
export const formatCatalogDate = () => catalog?.sourceUpdatedAt;
const key = name => String(name || '').trim().toLowerCase();
function lookup(cards, written) {
  // "Cryptic Spires ({W}{B})" is Cryptic Spires with its circled colors.
  const name = deckCardBaseName(written);
  const exact = cards[key(name)];
  if (exact) return exact;
  // Deck imports commonly use the front face of double-faced cards, and
  // tournament lists write split cards with a single slash ("Wear / Tear").
  return indexFormatCatalog(cards).get(key(name)) || cards[key(name).replace(/\s+\/\s+/, ' // ')];
}
function copyLimit(card, format) {
  if (/\bBasic\b/.test(card.type) || /deck can have any number of cards named/i.test(card.rules)) return Infinity;
  const match = card.rules.match(/deck can have up to (\w+) cards named/i);
  const number = match && ({ two: 2, three: 3, four: 4, five: 5, six: 6, seven: 7, eight: 8, nine: 9 }[match[1]] || Number(match[1]));
  return number || (usesCommanders(format) ? 1 : 4);
}
// Rulebreaker commander deck-construction allowances, read from the
// commander's rules the way the engine types them (CommanderDeckAllowance):
// "A deck with this commander can have Angel cards of any color identity and
// any basic land cards.", "... has no maximum deck size.", and "If <name> is
// your commander, the color identity of instant and sorcery cards in your
// deck can include one color of your choice not in your commander's color
// identity, and your deck can have any basic land cards."
const NUMBER_WORDS = { one: 1, two: 2, three: 3, four: 4, five: 5, six: 6, seven: 7, eight: 8, nine: 9, ten: 10 };
const countWord = word => NUMBER_WORDS[word] || Number(word) || null;
// "<head> (and <head>)* cards [with mana value N or greater]" at the start of `words`.
function deckCardClassList(words) {
  const cardsAt = words.findIndex(word => word === 'cards' || word === 'card');
  if (cardsAt <= 0) return null;
  const classes = [];
  let head = [];
  for (const word of [...words.slice(0, cardsAt), 'and']) {
    if (word !== 'and') { head.push(word); continue; }
    if (!head.length) return null;
    classes.push({ words: head, minManaValue: null });
    head = [];
  }
  let used = cardsAt + 1;
  const rest = words.slice(used);
  if (rest[0] === 'with' && rest[1] === 'mana' && rest[2] === 'value') {
    const minimum = countWord(rest[3]);
    if (minimum === null || rest[4] !== 'or' || rest[5] !== 'greater') return null;
    for (const cls of classes) cls.minManaValue = minimum;
    used += 6;
  }
  return { classes, used };
}
// "can have" objects: "any <classes>" and "<classes> of any color identity", joined by "and".
function deckAllowanceHaves(words, into) {
  let rest = words;
  while (rest.length) {
    if (rest[0] === 'any') {
      const list = deckCardClassList(rest.slice(1));
      if (!list) return false;
      into.push(...list.classes);
      rest = rest.slice(1 + list.used);
    } else {
      const list = deckCardClassList(rest);
      if (!list) return false;
      const tail = rest.slice(list.used);
      if (tail.slice(0, 4).join(' ') !== 'of any color identity') return false;
      into.push(...list.classes);
      rest = tail.slice(4);
    }
    if (!rest.length) return true;
    if (rest[0] !== 'and') return false;
    rest = rest.slice(1);
  }
  return false;
}
const ruleWords = text => text.toLowerCase().replace(/[’']/g, '').replace(/[.,]/g, ' ').split(/\s+/).filter(Boolean);
function commanderAllowance(leaders) {
  const allowance = { anyColorIdentity: [], extra: null, noMaximumDeckSize: false };
  for (const card of leaders) {
    for (const line of String(card?.rules || '').split('\n')) {
      const body = line.replace(/^[^—:]{1,40}—\s*/, '');
      const words = ruleWords(body);
      const deckWith = ['a', 'deck', 'with', 'this', 'commander'];
      if (deckWith.every((word, i) => words[i] === word)) {
        const rest = words.slice(deckWith.length);
        if (rest.join(' ') === 'has no maximum deck size') allowance.noMaximumDeckSize = true;
        else if (rest[0] === 'can' && rest[1] === 'have') {
          const classes = [];
          if (deckAllowanceHaves(rest.slice(2), classes)) allowance.anyColorIdentity.push(...classes);
        }
        continue;
      }
      const match = /^if .+? is your commander, the color identity of (.+?) in your deck can include (\w+) colors? of your choice not in your commander[’']?s color identity(?:, and your deck can have (.+?))?\.?$/i.exec(body.trim());
      if (!match) continue;
      const list = deckCardClassList(ruleWords(match[1]));
      const count = countWord(match[2].toLowerCase());
      if (!list || list.used !== ruleWords(match[1]).length || !count) continue;
      const haves = [];
      if (match[3] && !deckAllowanceHaves(ruleWords(match[3]), haves)) continue;
      allowance.anyColorIdentity.push(...haves);
      allowance.extra = allowance.extra
        ? { classes: [...allowance.extra.classes, ...list.classes], count: Math.max(allowance.extra.count, count) }
        : { classes: list.classes, count };
    }
  }
  return allowance;
}
function cardInClass(card, cls) {
  const typeWords = new Set(ruleWords(String(card.type || '').replace(/—/g, ' ')));
  return cls.words.every(word => typeWords.has(word))
    && (cls.minManaValue === null || (card.mv || 0) >= cls.minManaValue);
}
function commanderEligible(card, format) {
  // Pauper EDH leads with a creature (or Background) printed at uncommon.
  if (format === 'paupercommander') return card.pdhCommander === true;
  return /Legendary.*Creature/.test(card.type) || /can be your commander/i.test(card.rules);
}
function validPair(a, b) {
  const both = pattern => pattern.test(a.rules) && pattern.test(b.rules);
  if (both(/^Partner(?:\s*\(|\s*$)/m) || both(/Friends forever/)) return true;
  if (a.rules.includes(`Partner with ${b.name}`) && b.rules.includes(`Partner with ${a.name}`)) return true;
  const background = (a, b) => /Choose a Background/.test(a.rules) && /Legendary Enchantment.*Background/.test(b.type);
  const doctor = (a, b) => /Doctor's companion/.test(a.rules) && /Legendary Creature — Time Lord Doctor$/.test(b.type);
  return background(a, b) || background(b, a) || doctor(a, b) || doctor(b, a);
}
// `options.allowUnreleased` admits cards Scryfall previews before any format
// lists them (the lobby's "Allow unreleased cards" toggle); they still obey
// copy limits, commander rules, and color identity.
export function validateFormatDeck(format, deck = [], commanders = [], sideboard = [], data = catalog, options = {}) {
  return validateKnownFormatCards(format, deck, commanders, sideboard, data, options, deck.length, sideboard.length);
}

/**
 * Main-deck and commander cards `format` bans or does not allow (unreleased
 * cards included), judged as the lobby judges them: one `{ name, written,
 * legality }` entry per catalog card. Names the catalog does not know are
 * left out. Pauper EDH commanders only need to be unbanned.
 */
export function formatIllegalCards(format, deck = [], commanders = [], data = catalog) {
  if (!data?.cards) return [];
  const illegal = new Map();
  const check = (written, isCommander) => {
    const card = lookup(data.cards, written);
    if (!card || illegal.has(card.name)) return;
    const legality = card.legalities?.[format];
    const allowed = card.unreleased ? false
      : isCommander && format === 'paupercommander' ? legality !== 'banned'
        : ['legal', 'restricted'].includes(legality);
    if (!allowed) illegal.set(card.name, { name: card.name, written, legality: card.unreleased ? 'unreleased' : legality || 'not_legal' });
  };
  for (const name of commanders) check(name, true);
  for (const name of deck) check(name, false);
  return [...illegal.values()];
}

function validateKnownFormatCards(format, deck, commanders, sideboard, data, options, deckCount, sideboardCount) {
  const rules = Object.hasOwn(PUBLIC_FORMATS, format) ? PUBLIC_FORMATS[format] : null;
  if (!rules) return { ready: false, errors: ['Choose a supported public format.'] };
  const errors = [];
  // Card name as the deck wrote it → why that card keeps the deck from starting.
  const cardProblems = {};
  const flag = (name, message) => { errors.push(message); cardProblems[name] ||= message; };
  // Deck-list configuration a legal card still needs before the match starts
  // (the colors circled for Cryptic Spires). It never makes a deck illegal.
  const configurationErrors = [];
  const configurationProblems = {};
  const configure = (name, message) => { configurationErrors.push(message); configurationProblems[name] ||= message; };
  if (!data?.cards) return { ready: false, errors: ['Card legality catalog has not loaded.'], cardProblems };
  const commanderFormat = usesCommanders(format);
  // Pauper EDH commanders are uncommons, which its card legality (the 99's
  // commons-only rule) never covers; their eligibility is checked below.
  const leaders = commanders.map(name => lookup(data.cards, name));
  const allowance = commanderAllowance(leaders.filter(Boolean));
  if (commanderFormat) {
    const size = deckCount + commanders.length;
    if (![1, 2].includes(commanders.length) || (allowance.noMaximumDeckSize ? size < 100 : size !== 100)) errors.push(`${rules.label} requires ${allowance.noMaximumDeckSize ? 'at least ' : ''}100 cards including one commander or a legal commander pair.`);
    if (sideboardCount) errors.push(`${rules.label} does not use a sideboard.`);
  } else {
    if (deckCount < 60) errors.push(`${rules.label} requires at least 60 main-deck cards.`);
    if (sideboardCount > 15) errors.push('Sideboards may contain at most 15 cards.');
    if (commanders.length) errors.push(`${rules.label} does not use commanders.`);
  }
  const counts = new Map();
  const found = new Map();
  const requested = new Map();
  const written = new Map();
  for (const name of [...deck, ...sideboard, ...commanders]) requested.set(name, (requested.get(name) || 0) + 1);
  for (const [name, count] of requested) {
    const card = lookup(data.cards, name);
    if (!card) { flag(name, `Unknown card: ${name}.`); continue; }
    const noteProblem = deckColorNoteProblem(card.name, card.rules, name);
    if (noteProblem) configure(name, `${noteProblem}.`);
    counts.set(card.name, (counts.get(card.name) || 0) + count);
    found.set(card.name, card);
    written.set(card.name, name);
  }
  const flagCard = (card, message) => flag(written.get(card.name) || card.name, message);
  const exempt = new Set(format === 'paupercommander' ? leaders.filter(Boolean).map(card => card.name) : []);
  for (const [name, count] of counts) {
    const card = found.get(name);
    const legal = card.legalities[format];
    if (card.unreleased) {
      if (!options.allowUnreleased) flagCard(card, `${name} is unreleased; this lobby does not allow unreleased cards.`);
    } else {
      const allowed = exempt.has(name) ? legal !== 'banned' : ['legal', 'restricted'].includes(legal);
      if (!allowed) flagCard(card, `${name} is ${legal === 'banned' ? 'banned' : 'not legal'} in ${rules.label}.`);
    }
    const limit = legal === 'restricted' ? 1 : copyLimit(card, format);
    if (count > limit) flagCard(card, `${name}: at most ${limit} ${limit === 1 ? 'copy' : 'copies'} across the deck, sideboard, and commanders.`);
  }
  if (commanderFormat) {
    if (leaders.length === 1 && leaders[0] && !commanderEligible(leaders[0], format)) flagCard(leaders[0], `${leaders[0].name} cannot be a commander in ${rules.label}.`);
    if (leaders.length === 2 && leaders.every(Boolean)) {
      // A partner pair is legendary by construction; Pauper EDH also wants both uncommon.
      if (format === 'paupercommander') for (const leader of leaders) if (!commanderEligible(leader, format)) flagCard(leader, `${leader.name} cannot be a commander in ${rules.label}.`);
      if (!validPair(...leaders)) errors.push('These commanders do not form a legal pair.');
    }
    const colors = new Set(leaders.filter(Boolean).flatMap(c => c.colors));
    const basicColors = { Plains: 'W', Island: 'U', Swamp: 'B', Mountain: 'R', Forest: 'G' };
    // Colors outside the commanders' identity that extra-color cards use
    // together ("one color of your choice", Tolabow, Loch Rascal).
    const extraColorsUsed = new Set();
    for (const card of found.values()) {
      if (allowance.anyColorIdentity.some(cls => cardInClass(card, cls))) continue;
      const landColors = Object.entries(basicColors).filter(([land]) => new RegExp(`\\b${land}\\b`).test(card.type)).map(([, color]) => color);
      const outside = new Set([...card.colors, ...landColors].filter(color => !colors.has(color)));
      if (outside.size && allowance.extra?.classes.some(cls => cardInClass(card, cls)) && outside.size <= allowance.extra.count) {
        for (const color of outside) extraColorsUsed.add(color);
        continue;
      }
      if (card.colors.some(color => !colors.has(color))) flagCard(card, `${card.name} is outside the commanders’ color identity.`);
      if (landColors.some(color => !colors.has(color))) flagCard(card, `${card.name} has a basic land type outside the commanders’ colors.`);
    }
    if (extraColorsUsed.size > (allowance.extra?.count || 0)) errors.push(`The deck's cards use ${extraColorsUsed.size} colors outside the commanders’ color identity; the commander allows only ${allowance.extra?.count || 0} chosen color(s).`);
  }
  return {
    ready: errors.length === 0, errors: [...new Set(errors)], cardProblems,
    configurationErrors: [...new Set(configurationErrors)], configurationProblems,
  };
}

/**
 * Deck-list configuration problems for any format, legality aside: every
 * circled-color note that is missing or does not fit its card. `null` until
 * the card catalog has loaded.
 */
export function deckConfigurationProblems(deck = [], commanders = [], sideboard = [], data = catalog) {
  if (!data?.cards) return null;
  const errors = [];
  const cardProblems = {};
  for (const name of new Set([...deck, ...sideboard, ...commanders])) {
    const card = lookup(data.cards, name);
    const problem = card && deckColorNoteProblem(card.name, card.rules, name);
    if (!problem) continue;
    errors.push(`${problem}.`);
    cardProblems[name] ||= `${problem}.`;
  }
  return { errors: [...new Set(errors)], cardProblems };
}
// Checks every deck of a saved configuration against each chosen format;
// `decks` holds { index, deck, commanders, sideboard } card-name lists.
export function deckFormatProblems(formats, decks, data = catalog, options = {}) {
  return formats.flatMap(format => decks.flatMap(({ index, deck, commanders, sideboard }) => {
    const result = validateFormatDeck(format, deck, commanders, sideboard, data, options);
    return result.ready ? [] : [{ format, index, errors: result.errors }];
  }));
}
const matchPlayerCount = config => config.playerNames?.length || config.players?.length || config.decks?.length;
// Public relay tables also fix the life total and seat count.
export function assertFormatMatch(config, data = catalog, committedDecks) {
  const rules = Object.hasOwn(PUBLIC_FORMATS, config.format) ? PUBLIC_FORMATS[config.format] : null;
  if (!rules) throw new Error('Unsupported public format');
  const count = matchPlayerCount(config);
  if (count < 2 || count > rules.maxPlayers || config.startingLife !== rules.startingLife) throw new Error(`${rules.label} requires ${rules.startingLife} life and ${rules.maxPlayers === 2 ? 'two' : 'two to four'} players.`);
  assertFormatDecks(config, data, committedDecks);
}
// Every seat's deck obeys the match format's card legality.
export function assertFormatDecks(config, data = catalog, committedDecks) {
  const options = { allowUnreleased: config.allowUnreleased === true };
  for (let i = 0; i < matchPlayerCount(config); i++) {
    const deck = config.decks?.[i] ?? [];
    const sideboard = config.sideboards?.[i] ?? [];
    const manifest = committedDecks?.[i];
    const result = validateKnownFormatCards(config.format, deck, config.commanders?.[i] ?? [], sideboard, data, options,
      manifest?.deckCount ?? deck.length, manifest?.sideboardCount ?? sideboard.length);
    if (!result.ready) throw new Error(`Player ${i + 1}: ${result.errors.slice(0, 4).join(' ')}`);
  }
}
