// Intrinsic mana abilities come from basic land types (CR 305.6): a Forest
// has "{T}: Add {G}." without printing it. Its mana strip normally suffices.
const ORDER = ['W', 'U', 'B', 'R', 'G', 'C'];
const BASIC_TYPES = [['Plains', 'W'], ['Island', 'U'], ['Swamp', 'B'], ['Mountain', 'R'], ['Forest', 'G']];

// Live permanents carry their types in card_types and the characteristic
// signature (which lists subtypes such as Forest) rather than a type line.
// Only its type lines count: the signature also holds the name and rules
// text, where "Forest" can appear without the object being one (Yavimaya).
export function cardTypeText(card) {
  const signature = String(card?.characteristic_signature || '').split('\n')
    .filter(line => /^(?:supertypes|types|subtypes):/.test(line)).map(line => line.replace(/^[a-z]+:/, ''));
  return [card?.type_line, card?.type_line_display, ...(Array.isArray(card?.card_types) ? card.card_types : []), ...signature]
    .filter(Boolean).join(' ');
}

export function intrinsicManaColors(typeLine) {
  const text = String(typeLine || '');
  if (!/\bLand\b/i.test(text)) return [];
  return BASIC_TYPES.filter(([type]) => new RegExp(`\\b${type}\\b`, 'i').test(text)).map(([, color]) => color);
}

// Live permanents report their intrinsic mana (engine snapshot); other
// snapshots, such as inspector details, carry a type line to read it from.
export function cardIntrinsicManaColors(card) {
  if (Array.isArray(card?.intrinsic_mana)) return ORDER.filter(color => card.intrinsic_mana.includes(color));
  return intrinsicManaColors(cardTypeText(card));
}

// Only a fixed output of one color, with no other costs or effects.
function fixedTapMana(line) {
  const match = String(line).trim().match(/^\{T\}:\s*Add\s+(\{([WUBRGC])\}(?:\s*\{\2\})*)\.?$/i);
  if (!match) return null;
  return { color: match[2].toUpperCase(), amount: match[1].match(/\{/g).length };
}

// Hide one intrinsic line per color unless the same tap cost can produce
// different amounts of that color. Keep both choices explicit in that case.
export function withoutIntrinsicManaLines(lines, colors) {
  const pending = new Set(colors);
  if (!pending.size) return lines;
  const outputs = lines.map(fixedTapMana);
  for (const output of outputs) {
    if (output?.amount > 1) pending.delete(output.color);
  }
  return lines.filter((_, index) => {
    const color = outputs[index]?.color;
    if (!color || !pending.has(color)) return true;
    pending.delete(color);
    return false;
  });
}

function manaActionText(action) {
  return String(action?.ability_text || action?.action_ref?.ability_text || action?.label || action?.description || '')
    .replace(/^Activate\s+.*?:\s*/i, '').trim()
    .replace(/(?:\s*·\s*\d+\s+(?:white|blue|black|red|green|colorless|[WUBRGC]))+$/i, ''); // Payment plan output summary.
}

// Colors a mana action produces, read from its "…: Add {G} or {C}." label.
export function manaActionColors(action) {
  const text = manaActionText(action);
  const output = text.match(/\bAdd\b([^.\n]*)/i)?.[1] || '';
  if (/any (?:one )?colou?r|any combination of colou?rs/i.test(output)) return ORDER.slice(0, 5);
  const found = new Set([...output.matchAll(/\{([WUBRGC])\}/gi)].map(match => match[1].toUpperCase()));
  return ORDER.filter(color => found.has(color));
}

// Only pure tap-for-mana abilities qualify for the shortcut. Anchoring the
// whole effect keeps damage, life payments, spending restrictions, and other
// conditions on the explicit ability controls.
export function isSimpleTapManaAction(action) {
  if (action?.kind !== 'activate_mana_ability') return false;
  const text = manaActionText(action);
  return /^\{T\}:\s*Add\s+(?:(?:\{[WUBRGC]\}\s*)+(?:(?:,\s*(?:or\s+)?|\s*or\s+)(?:\{[WUBRGC]\}\s*)+)*|one mana of any colou?r)\.?$/i.test(text);
}

// One choice per color and amount. Prefer a single-color
// action over an ability for which the engine must ask for a color.
export function landManaChoices(actions) {
  const choices = new Map();
  for (const action of actions || []) {
    if (!isSimpleTapManaAction(action)) continue;
    const colors = manaActionColors(action);
    const amount = fixedTapMana(manaActionText(action))?.amount ?? 1;
    for (const color of colors) {
      const exact = colors.length === 1;
      const key = color + amount;
      const current = choices.get(key);
      if (!current || (exact && !current.exact)) choices.set(key, { color, amount, action, exact });
    }
  }
  return [...choices.values()].sort((a, b) => ORDER.indexOf(a.color) - ORDER.indexOf(b.color) || a.amount - b.amount);
}

// Compact battlefield snapshots omit unchanged ability lines and carry the
// current text in oracle_text. Other views can explicitly report ability loss.
export function permanentAbilityLines(card) {
  if (Array.isArray(card?.abilities)) {
    if (card.abilities.length || !Array.isArray(card.member_ids)) return card.abilities;
    // An explicit empty signature means all abilities were removed, even
    // when the compact snapshot still includes the original rules text.
    if (/^abilities:-$/m.test(card.characteristic_signature)) return [];
  }
  return [card?.oracle_text, card?.rules_text, card?.effect_text, card?.ability_text].filter(Boolean);
}

// The strip offers explicit activations, including ones that are unsafe for
// the single-click payment shortcut. Only engine actions can create buttons.
export function manaStripChoices(actions) {
  const simple = [];
  const choices = [];
  const seen = new Set();
  for (const action of actions || []) {
    if (action?.kind !== 'activate_mana_ability') continue;
    const text = manaActionText(action);
    if (seen.has(text)) continue; // identical members of a pile
    seen.add(text);
    const output = text.match(/\bAdd\s+([^.\n]*)/i)?.[1] || '';
    const symbols = [...output.matchAll(/\{([WUBRGC])\}/gi)].map(match => match[1].toUpperCase());
    const colors = manaActionColors(action);
    const shortcut = isSimpleTapManaAction(action);
    // A fixed bundle such as {G}{U} is one activation, not a color choice.
    if (symbols.length > 1 && !/\bor\b/i.test(output) && (!shortcut || colors.length > 1)) {
      choices.push({color: symbols[0], symbols, action, detail: text});
    } else if (shortcut) {
      simple.push(action);
    } else {
      // A variable output still has a real activation. Let the engine ask
      // for the result instead of assuming a color.
      for (const color of colors.length ? colors : ['X']) {
        choices.push({color, action, detail: text});
      }
    }
  }
  return [...landManaChoices(simple), ...choices].sort((a, b) => ORDER.indexOf(a.color) - ORDER.indexOf(b.color));
}

// Passive strips remain visible while tapped or summoning sick. Live ability
// text is authoritative, including an empty list after abilities are removed.
export function cardSimpleTapManaColors(card) {
  const lines = permanentAbilityLines(card);
  const choices = landManaChoices(lines.flatMap(line => String(line).split('\n')).map(label => ({
    kind: 'activate_mana_ability', label: label.replace(/^Mana ability:\s*/i, ''),
  })));
  return [...new Set(choices.map(choice => choice.color))];
}
