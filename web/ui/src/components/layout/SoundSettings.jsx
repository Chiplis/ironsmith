import { useEffect, useMemo, useState, useSyncExternalStore } from 'react';
import useUiText from '@/i18n/useUiText';
import { Button } from '@/components/ui/button';
import { Slider } from '@/components/ui/slider';
import {
  DEFAULT_VOLUME, getVolume, previewSound, setVolume, subscribeVolume, toggleMute,
} from '@/lib/audio/player';

const gestures = [
  ['Hover', 'ui_hovercard'], ['Pick up', 'ui_deckbuilding_card_pickup'],
  ['Drag', 'basicloc_place_whoosh'], ['Release', 'ui_deckbuilding_card_place'],
  ['Tap', 'combat_tap'], ['Untap', 'combat_untap'],
  ['Draw', 'basicloc_draw_card_1st'], ['Cast', 'from_table_to_stack'],
];

function SoundLibrary({ inputClass, muted }) {
  const ui = useUiText();
  const [library, setLibrary] = useState(null);
  const [query, setQuery] = useState('');
  const [index, setIndex] = useState(0);
  useEffect(() => {
    import('@/lib/audio/library').then(setLibrary).catch(() => setLibrary(false));
  }, []);
  const results = useMemo(() => {
    if (!library) return [];
    return library.variants(query) || library.searchSounds(query);
  }, [library, query]);
  const sound = results[index];
  function step(offset) {
    const i = (index + offset + results.length) % results.length;
    setIndex(i);
    if (!muted) previewSound(results[i].index, library.previewEvent(results[i], query));
  }
  if (library === false) return <span>{ui('Sound library unavailable')}</span>;
  return (
    <div className="grid min-w-0 gap-2 pt-2 text-[13px]">
      <div className="grid grid-cols-4 gap-1">
        {gestures.map(([name, key]) => (
          <Button key={key} size="xs" variant={query === key ? 'default' : 'outline'}
            className="min-w-0 px-1" aria-pressed={query === key} disabled={!library}
            onClick={() => {
              const pool = library.variants(key);
              const next = query === key ? (index + 1) % pool.length : 0;
              setQuery(key);
              setIndex(next);
              if (!muted) previewSound(pool[next].index, key);
            }}>
            {ui(name)}
          </Button>
        ))}
      </div>
      <input type="search" value={query} className={inputClass}
        aria-label={ui('Search sounds')} placeholder={ui('Event, bank or ID')}
        onChange={e => { setQuery(e.target.value); setIndex(0); }} />
      {sound ? <>
        <div className="break-all text-[#e7d9bc]">{sound.events.map(e => e.replace(/^sfx_/, '').replaceAll('_', ' ')).join(' · ') || ui('Unassigned')}</div>
        <div className="flex justify-between text-muted-foreground tabular-nums">
          <span>{sound.bank} · {sound.media}</span><span>{index + 1} / {results.length}</span>
        </div>
        <div className="flex gap-2">
          <Button size="sm" variant="outline" disabled={results.length < 2} onClick={() => step(-1)}>{ui('Previous')}</Button>
          <Button size="sm" className="flex-1" disabled={muted} onClick={() => step(0)}>{ui('Preview')}</Button>
          <Button size="sm" variant="outline" disabled={results.length < 2} onClick={() => step(1)}>{ui('Next')}</Button>
        </div>
      </> : <span>{library ? ui('No matching sounds') : '…'}</span>}
    </div>
  );
}

export default function SoundSettings({ inputClass, labelClass }) {
  const ui = useUiText();
  const volume = useSyncExternalStore(subscribeVolume, getVolume, () => DEFAULT_VOLUME);
  const [open, setOpen] = useState(false);
  return (
    <div className="grid min-w-0 gap-2" data-sound-settings="">
      <div className="flex items-center justify-between">
        <span className={labelClass}>{ui('Sound effects')} · {volume}%</span>
        <Button key={volume ? "mute" : "unmute"} size="sm" variant="ghost" onClick={toggleMute}>
          {volume ? ui('Mute') : ui('Unmute')}
        </Button>
      </div>
      <Slider aria-label={ui('Sound effects')} min={0} max={100} step={1}
        value={[volume]} onValueChange={([value]) => setVolume(value)} />
      <details onToggle={e => setOpen(e.currentTarget.open)}>
        <summary className="cursor-pointer text-[13px] text-[#d8bf7a]">{ui('Sound library')}</summary>
        {open && <SoundLibrary inputClass={inputClass} muted={!volume} />}
      </details>
    </div>
  );
}
