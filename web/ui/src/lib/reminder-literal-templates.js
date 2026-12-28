// A literal declaration layout is explicit source syntax, not an inferred
// action operand. Only the complete configured line may name this definition.
const escape = value => String(value).replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
const outsideQuotation = (text, offset) => (text.slice(0, offset).match(/["“”]/g) || []).length % 2 === 0;

export function hasLiteralTemplate(definition) {
  return !!String(definition.template || '').trim() && !/[{}]/.test(definition.template);
}

export function literalTemplatePattern(definition) {
  const template = String(definition.template || '').trim();
  if (/[\r\n]/.test(template)) throw new Error('A literal declaration layout must fit on one line.');
  const parts = template.split(/([ \t]+|[—–-])/).filter(Boolean);
  const suffix = parts.map((part, index) => {
    if (/^[ \t]+$/.test(part)) {
      const adjacentDash = /^[—–-]$/.test(parts[index - 1] || '') || /^[—–-]$/.test(parts[index + 1] || '');
      return adjacentDash ? '[ \\t]*' : '[ \\t]+';
    }
    if (/^[—–-]$/.test(part)) return '[ \\t]*[—–-][ \\t]*';
    return escape(part);
  }).join('');
  const separator = /^[—–-]/.test(template) ? '[ \\t]*' : '[ \\t]+';
  return new RegExp(`(^[ \\t]*)${escape(definition.keyword)}(?![a-z])${separator}${suffix}[ \\t]*\\.?[ \\t]*$`, 'gim');
}

// A worded layout whose meaning is an instruction ("perform for azure") is an
// action clause and may appear inside an ability. A dashed layout, or one that
// means a whole ability, still has to be the complete line.
const WHOLE_ABILITY = /^(?:When|Whenever|At|As|If|During|This|Enchant|You may (?:cast|pay)|Any time|\{|[^."“\n]*:)/i;
function inlineActionPattern(definition) {
  const template = String(definition.template || '').trim();
  if (/[—–-]/.test(template) || WHOLE_ABILITY.test(String(definition.expansion || definition.reminder || '').trim())) return null;
  const clause = `${definition.keyword} ${template}`.split(/\s+/).map(escape).join('[ \\t]+');
  return new RegExp(`(^|[,.;]\\s*then\\s+|[,.:;•—–]\\s*|\\bthen\\s+)(you may\\s+)?${clause}(?:[ \\t]+again)?(?=[ \\t]*(?:[.;]|,\\s*then\\b|$))`, 'gim');
}
// A cost's instructions are declared separately; never perform them as effects.
const paymentBefore = (text, offset) => /\b(?:as an additional cost|rather than|cost)\b[^.\n]*$/i.test(text.slice(0, offset));
function expandInlineActions(text, definition) {
  const pattern = inlineActionPattern(definition);
  if (!pattern) return text;
  const body = String(definition.expansion).trim().replace(/[.!?]+$/, '');
  const steps = body.split(/("[^"\n]*"|“[^”\n]*”)/g).map((part, index) => index % 2 ? part : part.replace(/[.!?]/g, ';')).join('');
  return text.replace(pattern, (match, prefix, optional, offset) => {
    if (!outsideQuotation(text, offset + prefix.length) || paymentBefore(text, offset + prefix.length)) return match;
    const lead = /^[,.;]\s*then\s+$/i.test(prefix) ? '. Then ' : prefix;
    return lead + (optional ? `You may do the following: ${steps}` : body);
  });
}

export function hasLiteralDeclaration(text, definition) {
  return expandLiteralDeclarations(text, definition) !== String(text);
}

export function expandLiteralDeclarations(text, definition) {
  const before = String(text);
  const lines = before.replace(literalTemplatePattern(definition), (match, prefix, offset) =>
    outsideQuotation(before, offset) ? prefix + String(definition.expansion).trim() : match);
  return expandInlineActions(lines, definition);
}
