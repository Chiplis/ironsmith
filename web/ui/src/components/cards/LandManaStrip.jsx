import { ManaSymbol } from '@/lib/mana-symbols';
import { LAND_MANA_COLORS } from '@/lib/land-mana-colors';
import useUiText from '@/i18n/useUiText';

// Each color section becomes a tap button in place when the card opens.
export default function LandManaStrip({ colors, choices = [], open = false, cardName, onChoose }) {
  const ui = useUiText();
  const expanded = open && choices?.length > 0;
  const sections = expanded ? choices : (colors || []).map(color => ({ color }));
  if (!sections.length) return null;
  // The strip paints its own colors under the sections, so while it grows
  // open every pixel of it is already filled, never the board behind it.
  const fill = `linear-gradient(to right, ${sections.map(({ color }, index) => {
    const background = LAND_MANA_COLORS[color].background;
    return `${background} ${(index / sections.length) * 100}% ${((index + 1) / sections.length) * 100}%`;
  }).join(', ')})`;
  return <div className="arena-land-mana-strip" data-open={expanded ? 'true' : undefined}
    style={{ backgroundImage: fill }}
    role={expanded ? 'group' : undefined}
    aria-label={expanded ? ui('Tap {0} for mana', { 0: cardName || '' }) : `Produces ${sections.map(({ color }) => LAND_MANA_COLORS[color].name.toLowerCase()).join(', ')} mana`}>
    {sections.map(({ color, action, amount = 1, symbols, detail }, index) => {
      const backgroundColor = LAND_MANA_COLORS[color].background;
      if (!expanded || !action) return <span key={color} data-mana-color={color}
        aria-label={LAND_MANA_COLORS[color].name} style={{ backgroundColor }} />;
      const icons = symbols || Array(amount).fill(color);
      const label = ui('Add {0} mana', { 0: (amount > 1 ? amount + ' ' : '') + ui(LAND_MANA_COLORS[color].name).toLowerCase() });
      return <button key={index} type="button" data-mana-color={color}
        style={{ backgroundColor, '--mana-amount': icons.length }}
        title={detail} aria-label={symbols || color === 'X' ? detail : detail ? `${label} — ${detail}` : label}
        onPointerDown={event => event.stopPropagation()}
        onClick={event => {
          event.preventDefault();
          event.stopPropagation();
          onChoose?.(action, symbols || color === 'X' ? null : color);
        }}>
        {icons.map((symbol, i) => <ManaSymbol key={i} sym={symbol} size={14} />)}
      </button>;
    })}
  </div>;
}
