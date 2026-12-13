import { mixer } from './foley.js';
import { manaSound } from './mana-sounds.js';
import { spellSound } from './spell-sounds.js';
import { cardSound } from './card-sounds.js';

// Color the gesture with a material. Only the public event label and coarse
// acoustic bins are needed, including for sounds without a named event.
function material(key, brightness, pick) {
  if (/island|blue|water|snow|ice_|rain|puddle|frost|splash|crystal/.test(key)) return 'water';
  if (/red|mountain|dragon|fire|ember|lava|torch|flame/.test(key)) return 'fire';
  if (/forest|green|leaves|wood|grass|tree|plant|elf/.test(key)) return 'grove';
  if (/black|swamp|demon|dead|grave|zombie|ghost|bone|dark|skull|curse/.test(key)) return 'shadow';
  if (/white|plane$|plains|gold|angel|sun|heal|holy|light_|protect/.test(key)) return 'sun';
  if (/metal|construct|artifact|armor|shield|sword|hammer|steel/.test(key)) return 'iron';
  if (/earth|stone|rock|sand|golem|dust|desert|land_/.test(key)) return 'earth';
  return brightness < 2 ? pick('shadow', 'earth', 'grove', 'iron')
    : pick('water', 'sun', 'fire', 'iron', 'grove');
}

// Short contact, a sustained texture, then a resonant detail. The level and
// timing of each part depend on the action that excited the material.
const palette = {
  water:  ['glass0', 'silk', 'shine', 1.2],
  fire:   ['cut1', 'air', 'grit1', .85],
  grove:  ['stick0', 'breeze', 'grit1', .79],
  shadow: ['plank0', 'growl', 'bronze', .54],
  sun:    ['coin', 'shine', 'bell1', 1.46],
  iron:   ['steel0', 'bronze', 'plate1', .98],
  earth:  ['rock0', 'rumble', 'grit0', .73],
};

function score(m, sound, key) {
  const { room, hit, swell, body, pluck, pick, random } = m;
  const { brightness, rise, length, bank } = sound;
  const anonymous = !key || /^\d+$/.test(key);
  const color = material(key, brightness, pick);
  const [contact, bed, detail, tuning] = palette[color];
  const speed = random(.9, 1.11);
  const pitch = speed * [.7, .86, 1, 1.14, 1.32][brightness];
  const duration = [205, 415, 765, 1460, 2750, 4480, 5520][length] / speed;
  const t = Math.min(duration * .34, [29, 100, 308, 645][rise] / speed);
  const heavy = brightness <= 1;
  const dark = color === 'shadow' || color === 'earth';
  const impact = () => pick('thud0', 'punch1', 'wood1', 'plank1');
  const edge = () => pick('cut0', 'steel1', 'snap', 'fold');
  const glass = () => pick('glass0', 'glass1', 'plate0', 'ring1');
  const glint = () => pick('coin', 'chip0', 'chip1', 'latch');
  const hiss = () => pick('silk', 'dust', 'breeze');
  const airLevel = [0, .113, .155, .21, .32][brightness];
  const root = 124 * tuning * random(.96, 1.04);
  const tick = (at, level) => hit(glint(), at, level, pitch, random(-.38, .38));
  const accent = (at, level) => {
    hit(contact, at, level, speed * tuning, random(-.3, .3));
    hit(detail, at + 30, .39 * level, pitch, .45);
  };
  const flash = (at, level) => {
    swell('air', at - 45, level, speed, 1.15);
    if (airLevel) swell('dust', at + 104, airLevel, 1.21, 1.08);
    hit(edge(), at, .61 * level, pitch, -.12);
    swell(hiss(), at + 40, .46 * level, pitch * 1.1, 1.4);
  };

  if (/^basicloc_place_impact/.test(key)) {
    room(1080 / speed, .26, .105, 550);
    hit('page0', 132, 1, speed, .015);
    hit('place1', 121, .21, speed);
    hit('pack', 210, .133, speed, .1);
    swell('dust', 329, .06, .81, .32);
  } else if (/victory|defeat|^eom_|fanfare|match_found/.test(key)) {
    const minor = /defeat|loss/.test(key);
    room(4800 / speed, .33, .32, 1750);
    swell('rumble', 1030, .62, .31);
    swell('breeze', 2440, .144, .71);
    swell('shine', 2830, .135, .62);
    for (const [i, note] of (minor ? [1, .75, .6, .5] : [.5, .75, 1, 1.25, 1.5]).entries()) {
      const at = 240 + [0, 450, 840, 1610, 2180][i] / speed;
      hit('bell1', at, .63, note * speed, (i % 2 ? .4 : -.4));
      swell('bronze', at + 440, .4, note * .84, 1.3);
      body(at, 146.83 * note, .44, 295, .025);
    }
  } else if (key === 'ui_phasebutton_startturn' || key === 'combat_phasechange_opponent') {
    const own = key === 'ui_phasebutton_startturn';
    room(1210 / speed, .174, .25, 763);
    hit('page0', 90, .65, .84 * speed, -.15);
    hit('book1', 116, .55, .77 * speed);
    pluck(114, own ? 146.83 : 110, .146, 218, -.18);
    pluck(210, own ? 220 : 146.83, .092, 177, .19, 38);
  } else if (key === 'ui_phaseladder_click' || key === 'basicloc_hightlight_on_selection') {
    room(276 / speed, .116, .088, 145);
    hit(key === 'ui_phaseladder_click' ? 'stick1' : 'chip0', 33, .64, .87 * speed, -.06, { high: 3800 });
    hit('fold', 42, .34, 1.42 * speed, .12);
  } else if (key === 'ui_phasebutton_begincombat') {
    room(803 / speed, .213, .197, 546);
    hit('leather', 104, .57, speed);
    hit('book0', 134, .83, .78 * speed, .13);
    body(117, 97 * speed, .47, 103, .22);
    hit('plank1', 256, .32, .81 * speed, -.24, { high: 2300 });
  } else if (/^tap_|^basicloc_generic_click|button|_click|rollover|_select|deselect|hightlight|manawheel|_cancel|_touch/.test(key)
    || (anonymous && length <= 1 && !heavy)) {
    const soft = /rollover|hover/.test(key);
    room(Math.min(duration, 640), soft ? .09 : .165, .13, 230);
    const at = Math.min(t, 54);
    hit(/paper|book|rug/.test(key) ? 'page2' : contact, at, .62, pitch * 1.26, -.08, { high: 7100 });
    hit(pick('stick1', 'step1', 'chip2'), at + 6, heavy ? .87 : .26, speed, .14);
    if (!soft) tick(at + 11, .34);
  } else if (/^ui_|^basicloc_|_browser|_cardpack|mulligan|^match_making/.test(key) ||
    (bank === 'GLOBAL_UI' && anonymous && length < 4)) {
    const out = /close|off|out|discard|remove|back/.test(key);
    room(Math.min(duration, 2250), .175, .19, 460);
    swell(out ? 'air' : 'silk', t, .23, 1.18 * speed);
    hit(out ? 'close' : 'open', t + 3, .47, speed, -.08);
    hit(pick('page2','slide5','latch'), t + 10, .58, pitch, .12);
    if (length >= 3) {
      hit(glass(), t + 105, .26, pitch * (out ? .68 : 1.31), .46);
      swell('shine', t + 192, .087, 1.19 * pitch);
    }
  } else if (/dice|coin_flip/.test(key)) {
    room(650, .24, .16);
    hit(pick('dice0', 'dice1', 'dice2'), 85, 1, speed, -.22);
    hit('stick0', 215, .4, 1.12, .24);
    tick(274, .16);
  } else if (/^mana_|^energy_|landfall|_mana_|counter_add/.test(key)) {
    room(935 / speed, .265, .32, 720);
    swell('rumble', 118, .37, 1.36);
    swell('dust', 122, .152 * pitch, 1.23, .9);
    hit('plate0', 57, .45, .72 * speed, -.18);
    hit(glass(), 84, .23, .91 * speed, .46);
    body(43, 194 * speed, .58, 94, -.19);
    hit('bell0', 62, .27, .81 * pitch, -.35);
    swell('shine', 135, .135, 1.19, 1.1);
  } else if (/combat_|attacktype|damage|impact|_hit|death|deth|destroy|sacrifice|smash|stomp|break|explode/.test(key)
    || (anonymous && length <= 2 && heavy)) {
    if (/target_draw|draw_choice/.test(key)) {
      const start = key.endsWith('_start');
      room(532 / speed, start ? .132 : .114, .144, 312);
      hit(start ? 'slide3' : 'page2', 69, .52, 1.16 * speed, -.13);
      hit(start ? 'stick1' : 'place0', 84, .49, 1.14 * speed, .12, { high: 3800 });
      if (start) pluck(66, 293.66, .051, 95, .17, 23);
      return;
    }
    if (key === 'combat_phasechange') {
      room(452 / speed, .12, .119, 258);
      hit('page0', 92, .76, 1.07 * speed, -.15);
      hit('place0', 113, .27, speed, .11);
      return;
    }
    if (/declare|_return|_rise|attacker_fly/.test(key)) {
      const retreat = /_return|undeclare/.test(key);
      room(686 / speed, .187, .177, 425);
      hit('fabric3', 93, .47, (retreat ? -.94 : 1.15) * speed, -.18);
      hit('leather', 126, .78, speed, .13);
      if (!retreat) hit(key.includes('defend') ? 'wood1' : 'plank0', 161, .48, .86 * speed, -.12);
      return;
    }
    if (key === 'combat_attacker_hit' || key === 'combat_player_hit') {
      const player = key === 'combat_player_hit';
      room(860 / speed, player ? .325 : .306, .21, 501);
      hit(player ? 'thud0' : 'wood1', 42, .88, .81 * speed, -.12);
      hit('punch1', 55, .82, .86 * speed, .17);
      hit(player ? 'leather' : 'snap', 69, .56, .86 * speed);
      body(38, (player ? 77 : 103) * speed, .57, 109, .41);
      swell('rumble', 113, .43, 1.07 * speed);
      if (!player) hit('grit0', 141, .29, .82 * speed, -.29);
      return;
    }
    const big = /death|deth|destroy|sacrifice|boardclear|explode/.test(key);
    const at = big ? 165 : 30;
    room(big ? 1900 / speed : 910 / speed, big ? .385 : .356, .32, big ? 950 : 510);
    if (big) flash(at - 45, .38);
    hit(impact(), at, 1, speed, -.28);
    hit('punch0', at + 18, .84, .89, .39);
    body(at - 10, random(75, 106), .65, big ? 170 : 98, .72);
    swell('dust', at + 89, .27 * pitch, 1.27, 1.33);
    hit('rip', at + 22, .46, 1.36 * pitch, .54);
    accent(at + 15, heavy ? .44 : .78);
    swell('rumble', at + 160, .87, 1.03, 1.3);
    hit(edge(), at + 12, .42 * pitch, pitch, -.67);
    if (big) {
      for (let i = 0; i < 4; i++) hit(pick('rock0','plank0','grit1','stick1'), at + random(100, 560),
        .29 / (i + 1), random(.52, 1.26), random(-.74, .74));
      swell(bed, at + 541, .18, .58);
    }
  } else if (key === 'land_basic_forest') {
    room(4000 / speed, .215, .235, 980);
    hit('book2', 101, .64, .85 * speed);
    hit('grit0', 148, .51, .97, .16);
    swell('breeze', 1010, .157, .49 * speed, 1.28);
    swell('air', 1420, .106, .27 * speed, .82);
    swell('breeze', 2360, .089, -.44, 1.41, .14);
    for (const [i, at] of [270, 374, 660, 1256, 1593, 2120, 2790].entries()) {
      hit(pick('grit0', 'grit1', 'fabric2'), at / speed, .28 / (i + 1), random(.64, 1.17), random(-.61, .61));
    }
  } else if (key === 'instant_heal') {
    room(2380 / speed, .219, .31, 1140);
    swell('air', 322, .194, -.81 * speed);
    for (const [i, note] of [1, 1.5, 2].entries()) {
      const at = [220, 352, 532][i] / speed;
      body(at, 220 * note, .35 / (1 + i), 219, -.028);
      hit('glass1', at, .172 / (1 + i), .75 * note, i % 2 ? .33 : -.33, { high: 3100 });
    }
    swell('shine', 619, .07, .84 * speed, 1.12);
  } else if (/^land_|^amb_|^ambient|^battlefield|_loop_|^weather/.test(key)
    || (anonymous && (bank.startsWith('BAT_') || bank.endsWith('_BAT') || length === 6))) {
    // Short environmental vignettes. Avoid a persistent loop at the table.
    const land = key.startsWith('land_');
    const size = land ? 4070 / speed : duration;
    room(size, land ? .223 : .175, .29, 1100);
    if (land) {
      hit('book2', 108, .32, .9);
      hit(detail, 1120 / speed, .53, 1.1 * speed, .18);
      hit('grit0', 136, .39, 1.22, .38);
    }
    for (let i = 0; i < 3; i++) {
      const at = size * (.16 + i * .30);
      const pan = i % 2 ? .37 : -.37;
      swell(bed, at, .25, random(.45, .82), .72, pan);
      swell('breeze', at + 102, dark ? .076 : .16, random(.5, 1.13), .84, -pan);
      if (brightness > 0) swell('dust', at, airLevel, .84 * pitch, .87, pan);
      if (color === 'water') {
        for (let j = 0; j < 5; j++) hit(glass(), at + j * 65, .108 / (j + 1), random(.75, 1.7), random(-.7, .7));
      } else if (color === 'grove' || color === 'fire') {
        hit(pick('grit1','fabric2','grit0'), at, .19, speed, pan);
        hit('stick1', at + 242, .13, pitch, -.53);
      } else {
        hit(detail, at, .22, pitch * .69, pan);
      }
    }
  } else if (/^pet_|sparky|raptor|tinybones|goblin_|^npe_|^vo_|merfolk_|^elf_|_pet_/.test(key)) {
    // Wordless little gestures: one breath, a chirp and a rustling answer.
    room(duration, .183, .087, 320);
    for (let i = 0; i < (length < 3 ? 1 : 3); i++) {
      const at = i === 0 ? t : duration * (i === 1 ? .47 : .69);
      const vowel = pitch * random(.72, 1.38);
      hit(pick('creak0', 'creak1','fold'), at, .32, vowel, .12);
      swell('air', at + 36, .28, speed * 1.4, .61);
      hit(pick('step0', 'snap', 'grit1'), at + 47, .25, pitch, -.12);
      if (i === 0) swell('growl', at + 77, .165, vowel * .98);
    }
  } else if (/^c_type|creature|^nicolbolas|_roar|beast|dragon/.test(key)) {
    const small = /bird|faerie|insect|cat|mouse|rabbit|bat_|frog/.test(key);
    const at = Math.min(t + 42, 416);
    room(Math.max(910, Math.min(duration, 3720)), .29, .207, 730);
    hit(impact(), at, .67, speed);
    hit('fabric2', at - 45, .4, speed, -.39);
    if (!small) body(at, root, .37, 137, .15);
    if (/beast|dragon|dinosaur|wolf|bear|demon|_roar/.test(key)) {
      const throat = random(.37, .58);
      swell('growl', at + 232, .32, throat, .76);
      hit('grit0', at + 146, .29, throat, .17);
      swell('air', at + 398, .21, .59, 1.24);
    } else {
      hit(pick('grit1', 'step0', 'fabric1'), at + 181, .28, speed, .26);
      swell('breeze', at + 284, .133, 1.13 * speed, 1.16);
      if (/elf|faerie|wizard|cleric|spirit|angel/.test(key)) {
        pluck(at + 46, 220, .13, 175, -.13, 38);
        pluck(at + 127, 440, .075, 205, .22, 73);
      }
    }
    if (length >= 4) swell(dark ? 'rumble' : 'air', at + 962, .11, .59);
  } else if (/artifact|equipment|treasure|armor|vehicle|construct|_shield/.test(key)) {
    room(Math.min(duration, 3300), .254, .29, 811);
    hit('latch', t - 25, .33, pitch, .1);
    hit('plate0', t, .92, .76 * pitch, -.19);
    hit(pick('steel0','steel1','ring1'), t + 67, .45, speed, .32);
    hit('coin', t + 128, .46, 1.29, .41);
    swell('dust', t + 236, .163, .81, 1.02);
    body(t, 142 * speed, .49, 142);
    swell('bronze', t + 558, .28, .85 * pitch);
    if (length >= 4) hit('coin', t + 1004, .28, .74, -.4);
  } else if (/cycling|shuff|mill_|flip_|discard|_to_hand/.test(key)) {
    room(Math.max(720, Math.min(duration, 2310)), .243, .246, 594);
    hit('fan', 215, .65, .91 * speed, -.36);
    hit('fabric2', 149, .35, .89, .4);
    for (let i = 0; i < 4; i++) hit(pick('slide6','place1','page2'), t * .4 + 54 * i, .24, random(.71, 1.3), .1 * i);
    body(205, 118 * speed, .5, 135, -.13);
    swell('rumble', 546, .41, .68, 1.18);
    hit('plate1', 538, .24, 1.17, .49);
  } else {
    // Magic: a rising bed, a point of contact and a pitched release. Change
    // direction and cadence with the action, even on shared sample groups.
    const sink = /counter$|_exile|^exile|drain|debuff|_stop|_out$/.test(key);
    const bright = /heal|life_up|level_up|buff|protect|_gain|_emblem|_ward/.test(key);
    const fly = /stack|_fly|_projectile|_flash|_cast|region_change/.test(key);
    const at = sink ? 441 : bright ? 364 : t;
    const span = sink || bright ? 2700 : fly ? Math.min(duration, 1450) : duration;
    room(span, fly ? .204 : .253, .293, Math.min(1460, span * .52));
    swell(bed, at + 84, .26, pitch, 1.03);
    if (sink) hit('bell1', at, .55, -.83, -.33);
    flash(at, heavy ? .19 : .374);
    accent(at + 3, .61);
    if (heavy || sink || bright) {
      body(at, root, .51, 133, sink ? .7 : .11);
      swell('rumble', at + 67, .47, .79);
    }
    if (span > 650) {
      hit(glass(), at + 57, .27, tuning * .95, .57);
      swell(bright ? 'shine' : bed, at + (sink ? 160 : 377), .19, (sink ? 1.1 : .6) * speed, 1.18);
    }
    if (!sink && (bright || span > 1850)) {
      for (let i = 0; i < 3; i++) {
        const note = [1, 1.5, 2][i];
        hit(heavy ? 'bell0' : 'glass1', at + 165 + i * 149, .19 / (i + 1), note * tuning, (i % 2 ? -.6 : .6));
      }
      swell(bright ? 'dust' : 'breeze', at + 856, .141, .98);
      if (bright) swell('dust', at + 151, .215, 1.27);
    }
    if (span > 3200) {
      swell(bed, .54 * span, .225, .52, 1.25);
      hit(detail, .61 * span, .18, .84, .39);
      swell('rumble', .68 * span, .16, .41);
    }
  }
}

export function renderSound(bank, sound, event = sound.events[0] || '', take = 0) {
  const key = event.toLowerCase().replace(/^sfx_/, '');
  const m = mixer(bank, sound.index + take);
  if (spellSound(m, key, sound.index, take) || cardSound(m, key) || manaSound(m, key)) return m.finish();
  score(m, sound, key);
  return m.finish(sound.brightness);
}
