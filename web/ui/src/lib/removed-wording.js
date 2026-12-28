// Custom-only wording the rules engine no longer reads. Custom mechanics are
// written in Oracle English plus two sanctioned extensions: bracketed
// "do the following: [...]" programs and "Perform the X action as follows"
// named actions. Anything below is rejected with a clear message instead of
// producing card text that cannot compile.
export const REMOVED_WORDING = [
  { label: 'quoted cost programs (Pay the cost "…")', pattern: /\bpay the cost\s*["“]/i },
  { label: 'special actions', pattern: /\bto take a special action\b/i },
  { label: 'persistent rules', pattern: /\bregister a persistent rule\b/i },
  // "Create a real card duplicating ..." is still read; named, random and
  // per-name supplied creations are not.
  { label: 'real-card creation', pattern: /\breal cards?\b(?! duplicating\b)/i },
  { label: 'chosen outside-game cards', pattern: /\bchosen outside game card\b/i },
  { label: 'object links and relationships', pattern: /\b(?:linked (?:to|by|under)|link (?:the|this|it|that)\b[^.\n]*\b(?:relation|relationship)\b|under the [a-z '-]+ relationship\b)/i },
  { label: 'named collections', pattern: /\b(?:from|in|to) the [a-z '-]+ collection\b|\bmaintain the [a-z '-]+ collection\b/i },
  { label: 'object groups', pattern: /\b(?:form|merge) (?:a|the) (?:new )?group\b/i },
  { label: 'custom combat casting', pattern: /\bduring your declare attackers step, any time you could cast an instant, you may cast this (?:spell|card)\b/i },
  // The reminder's own shorthand, or Suspend's full rule written out.
  { label: 'custom timed exile', pattern: /\b(?:rather than cast|if you could begin to cast) this card from your hand, you may pay [^.]+ and exile it with \S+ [a-z][a-z -]* counters? on it\b/i },
  { label: 'casting a permanent from the battlefield', pattern: /\byou may cast this (?:spell|card) from the battlefield for\b/i },
  { label: 'instruction menus', pattern: /\bchoose one instruction\b/i },
  { label: 'shared first-resolution programs', pattern: /\bresolve the first [a-z '-]+ ability you control this turn as follows\b/i },
];

// The first removed construct the text uses, quoted abilities included
// (a granted ability's text is read by the same parser), or null.
export function removedWordingIn(text) {
  const source = String(text || '');
  return REMOVED_WORDING.find(entry => entry.pattern.test(source))?.label ?? null;
}

export function assertSupportedWording(text, subject) {
  const construct = removedWordingIn(text);
  if (construct) {
    throw new Error(`${subject} uses ${construct}, which the rules engine doesn't read. Rewrite it in Oracle wording; only "do the following: [...]" programs and "Perform the X action as follows" are supported beyond Oracle text.`);
  }
}
