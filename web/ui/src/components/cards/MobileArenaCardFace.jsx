import { useLayoutEffect, useRef } from 'react';
import useUiText from '@/i18n/useUiText';
import { permanentManaColors } from '@/lib/land-mana-colors';
import LandManaStrip from './LandManaStrip';
import LoadingCardArt from './LoadingCardArt';
import BattlefieldGroupBadge from './BattlefieldGroupBadge';
import { cardArtCropUrl } from '@/lib/card-image-variants';
import { cardArtColors } from '@/lib/card-art-colors';
import { arenaFrameColor, arenaPermanentKind } from '@/lib/mobile-arena';

// A crowded tile can be narrower than its badges, especially as a pile grows.
// Measure the untransformed row so fitting it never triggers another layout.
function IndicatorRow({ children }) {
  const ref = useRef(null);
  useLayoutEffect(() => {
    const row = ref.current;
    const face = row.parentElement;
    const observer = new ResizeObserver(() => {
      const width = face.clientWidth - 2; // one pixel of frame padding on each edge
      const needed = row.offsetWidth;
      row.style.transform = width > 0 && needed > width ? `scaleX(${width / needed})` : '';
    });
    observer.observe(face);
    observer.observe(row);
    return () => observer.disconnect();
  }, []);
  return <div className="arena-permanent-indicators" ref={ref}>{children}</div>;
}

export default function MobileArenaCardFace({ card, name, artUrl, pending, primary, manaChoices, manaStripOpen, onManaChoice, chosenValues, children }) {
  const ui = useUiText();
  const kind = arenaPermanentKind(card);
  const manaColors = manaStripOpen && manaChoices?.length
    ? manaChoices.map(choice => choice.color) : permanentManaColors(card, manaChoices);
  const statKind = kind === 'planeswalker' ? 'loyalty' : kind === 'battle' ? 'defense' : null;
  const liveCounter = statKind && (card.counters || []).find?.(counter => String(counter.kind).toLowerCase() === statKind);
  const statistic = statKind ? { label: card[statKind] ?? liveCounter?.amount ?? 0, title: statKind } : primary;
  const token = Boolean(card.is_token || card.token);
  const nameSick = card.summoning_sick === true;
  const chapters = [...new Set(String(card.oracle_text || '').match(/^(?:I|II|III|IV|V|VI)(?=\s*[—,])/gm) || [])];
  return <>
    <div className="arena-permanent" data-kind={kind} data-mana-strip={manaColors.length ? "true" : undefined} data-token={token || undefined}
      style={{ '--arena-frame': arenaFrameColor(card) }}>
      {!token && <div className="arena-permanent-name" data-summoning-sick={nameSick || undefined}
        title={nameSick ? `${name || card.name} — ${ui('Summoning sickness')}` : name || card.name}>{name || card.name}</div>}
      {chosenValues}
      <div className="arena-permanent-art" data-summoning-sick={nameSick || undefined}>
        <LoadingCardArt src={cardArtCropUrl(artUrl)} sourceKey={artUrl} pending={pending}
          colors={cardArtColors(card)} variant="battlefield" alt="" draggable={false} />
        {card.tapped && <span className="arena-tapped-mark" aria-label={ui('Tapped')}>
          <svg viewBox="0 0 32 32" aria-hidden="true">
            <path d="M5 23C5 13 11 9 20 9V4L30 13L20 22V17C12 17 8 20 6 27Z" />
          </svg>
        </span>}
      </div>
      <IndicatorRow>
        {kind === 'saga' && chapters.length > 0 && <span className="arena-saga-chapters" aria-label={ui('Saga chapters')}>{chapters.map(chapter => <span key={chapter}>{chapter}</span>)}</span>}
        {manaColors.length > 0 && <LandManaStrip colors={manaColors} choices={manaChoices} open={manaStripOpen}
          cardName={name || card.name} onChoose={onManaChoice} />}
        {children}
        {statistic && <span className={kind === 'creature'
          ? ['arena-permanent-pt', 'battlefield-pt-badge',
            card.pt_modified_by_effect && 'battlefield-pt-badge--modified',
            card.summoning_sick && 'battlefield-pt-badge--summoning-sick'].filter(Boolean).join(' ')
          : 'arena-permanent-stat'}
          data-summoning-sick={kind === 'creature' && card.summoning_sick === true ? 'true' : undefined}
          data-modified={kind === 'creature' && card.pt_modified_by_effect === true ? 'true' : undefined}
          title={kind === 'creature' && card.summoning_sick ? 'Summoning sickness' : statistic.title}
          aria-label={kind === 'creature' && card.summoning_sick ? `${statistic.title || 'Power/toughness'} — summoning sickness` : statistic.title}>{statistic.label}</span>}
      </IndicatorRow>
    </div>
    <BattlefieldGroupBadge count={card.count} />
  </>;
}
