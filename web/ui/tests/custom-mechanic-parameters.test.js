import test from 'node:test';
import assert from 'node:assert/strict';
import { compileDraftInput, installCustomMechanics, mergeMechanics, prepareCustomCard, splitMechanicName, validateMechanic } from '../src/lib/custom-mechanics.js';
import { getMtgKeywordHelp, splitTextWithMtgKeywordRules } from '../src/lib/mtg-keywords.js';
import { parameterExample, parseParameterDeclaration, reminderParameters, hasReminderParameters } from '../src/lib/reminder-costs.js';
import { expandKnownReminderDefinition } from '../src/lib/official-reminder-definitions.js';

const muster = {
  keyword: 'muster',
  reminder: 'You may pay {Cost} rather than pay this spell\'s mana cost.\nWhen this creature enters, put {Number} +1/+1 counters on it.',
};
// A custom timed exile is wording the rules engine no longer reads.
const foresee = {
  keyword: 'foresee',
  reminder: 'Rather than cast this card from your hand, you may pay {Cost} and exile it with {Number} progress counters on it. At the beginning of your upkeep, or whenever an artifact or creature you control enters, remove a progress counter. When the last is removed, you may cast it without paying its mana cost.',
};

test('a reminder names its parameters with {Cost} and {Number}', () => {
  assert.deepEqual(reminderParameters(muster.reminder), ['cost', 'number']);
  assert.ok(hasReminderParameters(muster.reminder));
  // {Cost} alone keeps the existing price binder.
  assert.ok(!hasReminderParameters('As an additional cost to cast this spell, you may pay {Cost}.'));
  assert.throws(() => validateMechanic({ keyword: 'muster', reminder: 'Exile it with {Amount} counters.' }), /\{Number\} for an amount/);
});

test('a declaration gives the amount and price in either order', () => {
  assert.deepEqual(parseParameterDeclaration(muster.reminder, 'muster', 'Muster 3—{1}{U}'), { number: '3', cost: '{1}{U}' });
  assert.deepEqual(parseParameterDeclaration(muster.reminder, 'muster', 'Muster {1}{U}—3'), { cost: '{1}{U}', number: '3' });
  assert.equal(parseParameterDeclaration(muster.reminder, 'muster', 'Muster 3'), null);
  assert.deepEqual(parseParameterDeclaration(muster.reminder, 'muster', 'Muster three—{1}{U}'), { number: '3', cost: '{1}{U}' });
  assert.equal(parseParameterDeclaration(muster.reminder, 'muster', 'Muster several—{1}{U}'), null);
  assert.deepEqual(parseParameterDeclaration('Put {Number} +1/+1 counters on this creature.', 'grow', 'Grow 2'), { number: '2' });
});

test('a custom timed exile is rejected as unsupported wording, and Suspend keeps its full rule', () => {
  const [definition] = mergeMechanics([], [foresee]);
  assert.throws(() => compileDraftInput({ faces: [{ name: 'Construct', oracleText: 'Foresee 3—{1}{U}\nFlying' }] }, [definition]),
    /"Construct"'s expanded text uses custom timed exile, which the rules engine doesn't read/);
  const suspend = 'Rather than cast this card from your hand, you may pay {1}{U} and exile it with three time counters on it. At the beginning of your upkeep, remove a time counter. When the last is removed, you may cast it without paying its mana cost. It has haste.';
  assert.match(expandKnownReminderDefinition(suspend), /exile it with 3 time counters on it\. This action doesn't use the stack\./);
  const [face] = compileDraftInput({ faces: [{ name: 'Rift', oracleText: `Suspend 3—{1}{U} (${suspend})` }] }, []).faces;
  assert.equal(face.oracleText, `Suspend 3—{1}{U} (${suspend})`);
});

test('a card declaring the mechanic binds its parameters and keeps only custom identity', () => {
  const [definition] = mergeMechanics([], [muster]);
  const [face] = compileDraftInput({ faces: [{ name: 'Construct', oracleText: 'Muster 3—{1}{U}\nFlying' }] }, [definition]).faces;
  assert.equal(face.oracleText, 'You may pay {1}{U} rather than pay this spell\'s mana cost.\nWhen this creature enters, put 3 +1/+1 counters on it.\nFlying');
  assert.deepEqual(face.customKeywordIdentities, ['muster']);
  assert.deepEqual(face.customKeywordPayments, ['muster']);
  assert.equal(face.displayOracleText, 'Muster 3—{1}{U}\nFlying');
  assert.throws(() => compileDraftInput({ faces: [{ name: 'Bare', oracleText: 'Muster' }] }, [definition]), /for example "Muster 3—\{1\}\{U\}"/);
});

test('a card\'s keyword helper explains the mechanic with the values it declares', () => {
  installCustomMechanics([muster]);
  const [keyword] = splitTextWithMtgKeywordRules('Muster 3—{1}{U}\nFlying').filter(segment => segment.type === 'keyword' && segment.rule.custom);
  const { description } = getMtgKeywordHelp(keyword.text, keyword.rule, 'en', keyword.context);
  assert.match(description, /^You may pay \{1\}\{U\} rather than pay this spell's mana cost\.\s+When this creature enters, put 3 \+1\/\+1 counters on it\./);
});

test('a dash between parameters is decoration: a space separates them too', () => {
  for (const [declaration, values] of [
    ['Muster 3 {1}{U}', { number: '3', cost: '{1}{U}' }],
    ['Muster {1}{U} 3', { cost: '{1}{U}', number: '3' }],
    ['Muster 3 - {1}{U}', { number: '3', cost: '{1}{U}' }],
    ['Muster X pay 3 life', { number: 'X', cost: 'pay 3 life' }],
  ]) assert.deepEqual(parseParameterDeclaration(muster.reminder, 'muster', declaration), values, declaration);
  const [definition] = mergeMechanics([], [muster]);
  const [face] = compileDraftInput({ faces: [{ name: 'Construct', oracleText: 'Muster 3 {1}{U}' }] }, [definition]).faces;
  assert.match(face.oracleText, /^You may pay \{1\}\{U\} rather than pay this spell's mana cost\.\nWhen this creature enters, put 3 /);
  // The card keeps the layout it was printed with.
  assert.equal(face.displayOracleText, 'Muster 3 {1}{U}');
});

const herald = {
  keyword: 'Herald a {Type}',
  reminder: 'As an additional cost to cast this spell, you may reveal a {Type} card from your hand.',
};

test('the name carries the card line layout after the keyword', () => {
  assert.deepEqual(splitMechanicName('Muster {Number} {Cost}'), { keyword: 'muster', template: '{Number} {Cost}' });
  assert.deepEqual(splitMechanicName('Muster — {Number}'), { keyword: 'muster', template: '— {Number}' });
  assert.deepEqual(splitMechanicName('Muster'), { keyword: 'muster', template: null });
  const def = validateMechanic({ keyword: 'Muster {Number}—{Cost}', reminder: muster.reminder });
  assert.equal(def.keyword, 'muster');
  assert.equal(def.template, '{Number}—{Cost}');
  // Saved definitions keep the layout as their own field.
  assert.equal(validateMechanic(def).template, '{Number}—{Cost}');
  // The layout fixes the order; its dash still reads as a space.
  assert.deepEqual(parseParameterDeclaration(muster.reminder, 'muster', 'Muster 2 {1}{U}', def.template), { number: '2', cost: '{1}{U}' });
  assert.equal(parseParameterDeclaration(muster.reminder, 'muster', 'Muster {1}{U} 2', def.template), null);
  assert.equal(parameterExample(muster.reminder, 'Muster', def.template), 'Muster 3—{1}{U}');
  assert.equal(parameterExample(muster.reminder, 'Muster', '{Cost} {Number}'), 'Muster {1}{U} 3');
});

test('a layout must place exactly the reminder\'s parameters', () => {
  assert.throws(() => validateMechanic({ keyword: 'Muster {Number}', reminder: muster.reminder }), /must place it/);
  assert.throws(() => validateMechanic({ keyword: 'Muster {Number} {Type}', reminder: 'Put {Number} +1/+1 counters on this creature.' }), /never uses it/);
  assert.throws(() => validateMechanic({ keyword: 'Muster {Number} {Number}', reminder: 'Put {Number} +1/+1 counters on this creature.' }), /more than once/);
  assert.throws(() => validateMechanic({ keyword: 'Muster {Number}{Cost}', reminder: muster.reminder }), /space or a dash/);
  assert.throws(() => validateMechanic({ keyword: 'Muster {Amount}', reminder: 'Draw a card.' }), /not a parameter/);
});

test('{Type} takes a card type from the declaration and fixes its article', () => {
  assert.deepEqual(reminderParameters(herald.reminder), ['type']);
  assert.ok(hasReminderParameters(herald.reminder));
  const [definition] = mergeMechanics([], [herald]);
  assert.equal(definition.keyword, 'herald');
  const compiled = compileDraftInput({ faces: [
    { name: 'A', oracleText: 'Herald a Goblin\nFlying' },
    { name: 'B', oracleText: 'Herald an Elf Warrior' },
    { name: 'C', oracleText: 'Herald an artifact' },
  ] }, [definition]).faces;
  assert.equal(compiled[0].oracleText, 'As an additional cost to cast this spell, you may reveal a Goblin card from your hand.\nFlying');
  assert.equal(compiled[1].oracleText, 'As an additional cost to cast this spell, you may reveal an Elf Warrior card from your hand.');
  assert.equal(compiled[2].oracleText, 'As an additional cost to cast this spell, you may reveal an artifact card from your hand.');
  assert.deepEqual(compiled[0].customKeywordIdentities, ['herald']);
  assert.throws(() => compileDraftInput({ faces: [{ name: 'Bare', oracleText: 'Herald' }] }, [definition]), /for example "Herald a Goblin"/);
});

test('a card defining a typed mechanic in its reminder infers the layout', async () => {
  const draft = { faces: [{ name: 'Scout', oracleText: 'Rally an Elf (As an additional cost to cast this spell, you may reveal a {Type} card from your hand.)' }] };
  const prepared = await prepareCustomCard(draft, async input => {
    if (!input.customMechanics.length) throw new Error('unsupported line family');
    assert.equal(input.faces[0].oracleText, 'As an additional cost to cast this spell, you may reveal an Elf card from your hand.');
    return { canCreate: true };
  });
  assert.equal(prepared.draft.customMechanics[0].keyword, 'rally');
});
