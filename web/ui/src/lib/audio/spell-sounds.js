// Keep overlapping spells in one tuning. The paper, wood and scattered
// transients carry the action even on speakers with little bass.
const D = 146.83, G = 196, A = 220, C = 261.63;
const triggerNotes = [[D * 2, A * 4], [A, D * 4], [G, G * 4]];
export const TRIGGER_TAKES = triggerNotes.length;

export function spellSound(m, key, index, take = 0) {
  const { room, hit, swell, body, pluck, random, pick } = m;
  const speed = .92 + .02 * ((index + take * 4) % 9);
  const soft = { high: 3900 };
  // A close cluster of fragments spreads out and becomes quieter as it falls.
  const scatter = (at, span, gain, ...materials) => {
    for (let i = 0; i < 16; i++) {
      const t = ((i + random()) / 16) ** 1.65;
      hit(pick(...materials), at + t * span, gain * (1 - t) * random(.38, 1),
        random(.77, 1.79), random(-.72, .72), soft);
    }
  };

  // Sympathetic strings bloom after the attack. Slight detuning gives the
  // resonance motion without sliding the pitch of the whole sound.
  const halo = (at, hz, gain, life) => {
    pluck(at, hz, gain, life, -.28, 51);
    pluck(at + 19, hz * 1.004, gain * .72, life * .92, .3, 79);
    pluck(at + 61, hz * 1.5, gain * .48, life * .78, .14, 97);
  };

  if (key === 'from_table_to_stack' || key === 'flash_instant_stack'
    || /^spec_.*_(stack_?effect|stack|stack_start)$/.test(key)
    || /^spec_spell_[a-z0-9]+$/.test(key)) {
    // A page whips over, a deep wooden strike, then a trail of sparks.
    const at = 198 / speed;
    room(1350 / speed, .282, .24, 790);
    hit(pick('fabric0', 'fabric2', 'fabric3'), at - 61, .52, -.91 * speed, -.23);
    hit(pick('slide3', 'page0', 'slide5'), at - 27, .68, .89 * speed, .16);
    swell('rumble', at + 7, .44, 1.13 * speed, 1.18);
    hit('plank0', at, .56, .73 * speed, -.06, soft);
    hit('rip', at + 17, .34, 1.4 * speed, .21);
    swell('air', at + 48, .243, 1.08 * speed, 1.22);
    hit('leather', at + 13, .74, speed, .13);
    body(at, 94 * speed, .42, 86, .15);
    halo(at - 29, pick(D, A, G), .102, 242);
    pluck(at + 73, A * 3, .047, 188, .34, 60);
    pluck(at + 141, D * 6, .036, 153, -.34, 39);
    scatter(at + 14, 501, .244, 'grit1', 'stick1', 'grit0', 'step1');
    swell('breeze', at + 286, .075, 1.31, 1.04);
  } else if (key === 'flash_effect' || /_trigger$/.test(key)) {
    // A small struck charm. Stay short enough for several simultaneous triggers.
    room(872 / speed, .159, .236, 568);
    const [root, overtone] = triggerNotes[take];
    hit('fabric1', 67, .44, 1.33 * speed, -.18);
    hit('stick1', 86, .409, .86 * speed, .03, soft);
    hit('glass1', 104, .077, .76 * speed, .14, soft);
    swell('air', 144, .159, 1.57 * speed);
    halo(70, root, .091, 155);
    pluck(132, overtone, .047, 143, .29, 24);
    scatter(124, 312, .114, 'grit0', 'step0');
  } else if (key === 'walker_prep_ability_gotostack' || /^spec_.*_ability$/.test(key)) {
    room(1110 / speed, .222, .227, 662);
    hit('snap', 81, .54, .89 * speed, -.15);
    hit('wood1', 144, .85, .76 * speed, .08, soft);
    pluck(137, A, .127, 155, -.2);
    halo(152, D * 2, .055, 197);
    swell('breeze', 226, .128, 1.52 * speed);
  } else if (/^(?:spec_)?walker_.*(?:stack_abil_|_ability\d+$)/.test(key)) {
    room(1630 / speed, .262, .27, 940);
    hit('book1', 145, .72, .76 * speed);
    hit('rock0', 196, .36, .82 * speed, -.28, soft);
    swell('rumble', 245, .5, .67 * speed);
    pluck(159, D, .21, 265, -.24);
    halo(212, C, .076, 294);
    scatter(217, 537, .14, 'wood0', 'grit1');
  } else if (/^card_region_change_fly_.*_settle$|^spec_spell_.*_resolve$/.test(key)) {
    const at = 126 / speed;
    room(1320 / speed, .208, .25, 755);
    hit('fabric1', at - 24, .33, .82 * speed, -.17);
    hit('book2', at, .36, .78 * speed, .09, soft);
    if (key.endsWith('_blue_settle')) {
      swell('air', at + 80, .32, .72 * speed, 1.34);
      scatter(at + 7, 397, .225, 'grit1', 'step0', 'grit0');
      halo(at, A * 2, .047, 204);
      pluck(at + 135, D * 2, .058, 171, .29, 33);
    } else if (key.endsWith('_red_settle')) {
      hit('rip', at + 20, .28, 1.24 * speed, .18);
      swell('rumble', at + 90, .43, 1.08 * speed);
      scatter(at, 580, .25, 'stick1', 'grit1', 'stick0');
    } else if (key.endsWith('_black_settle')) {
      swell('rumble', at + 120, .53, .61 * speed, 1.2);
      hit('close', at + 19, .47, .59 * speed, .07, soft);
      pluck(at + 18, D / 2, .24, 217, -.13);
      swell('air', at + 234, .11, -.55 * speed);
    } else if (key.endsWith('_green_settle')) {
      hit('grit0', at + 17, .42, .85 * speed, -.28);
      swell('breeze', at + 147, .245, 1.25 * speed, 1.18);
      scatter(at + 7, 412, .177, 'stick0', 'step1', 'grit0');
      pluck(at + 43, G, .095, 138, .2);
    } else if (key.endsWith('_white_settle')) {
      halo(at + 4, D * 2, .081, 239);
      hit('glass0', at + 19, .179, .67 * speed, .12, soft);
      pluck(at + 92, D * 4, .039, 165, -.35, 24);
      swell('breeze', at + 223, .08, 1.16 * speed);
    } else {
      hit('rock1', at + 18, .22, .93 * speed, .18, soft);
      scatter(at + 51, 345, .14, 'wood1', 'grit1');
      pluck(at + 24, D, .117, 165, -.18);
    }
  } else if (key === 'instant_counter' || key === 'instant_exile_a_card') {
    const counter = key === 'instant_counter';
    const at = counter ? 229 : 344;
    room(1510 / speed, counter ? .28 : .213, .241, 848);
    hit('fabric2', at - 26, .5, -.86 * speed, -.19);
    swell('rumble', at - 58, .48, -.91 * speed, 1.27);
    if (counter) {
      hit('close', at, .86, .72 * speed);
      hit('rip', at + 12, .45, 1.22 * speed, .21);
      swell('silk', at - 92, .174, -.84 * speed);
      hit('snap', at + 4, .57, .76 * speed, .14);
      body(at, 92, .41, 85, .22);
      scatter(at + 32, 508, .205, 'grit1', 'stick1', 'grit0');
    } else {
      halo(49, A * 2, .069, 149);
      pluck(186, G, .13, 136, -.27);
      hit('fabric2', at, .42, .76 * speed);
      swell('breeze', at + 126, .132, .98 * speed, 1.38);
    }
  } else if (key === 'walker_generic_counter_add') {
    // A token landing on the mat sits under the planeswalker's ability.
    room(460 / speed, .139, .106, 258);
    hit('chip0', 43, .63, .72 * speed, -.08, soft);
    hit('stick0', 62, .35, .87 * speed, .1, soft);
    pluck(66, D * 2, .045, 87, .14, 18);
  } else if (key === 'ability_transform') {
    room(1420 / speed, .224, .227, 840);
    hit('page0', 126, .67, -.83 * speed, -.26);
    hit('fabric2', 171, .49, speed, .16);
    hit('book1', 255, .68, .84 * speed);
    swell('rumble', 278, .48, .94 * speed);
    halo(224, G, .09, 199);
    scatter(274, 393, .17, 'stick1', 'grit1');
  } else if (key === 'combat_buff_haste') {
    room(839 / speed, .185, .159, 460);
    hit('snap', 65, .62, 1.22 * speed, -.16);
    hit('fabric3', 133, .58, 1.16 * speed, .21);
    scatter(143, 273, .191, 'stick1', 'grit1');
  } else if (key === 'combat_debuff_generic') {
    room(929 / speed, .19, .213, 597);
    hit('grit0', 85, .37, .72 * speed, -.17);
    hit('thud0', 138, .59, .77 * speed, .12);
    pluck(142, D / 2, .153, 164, -.12);
    swell('rumble', 183, .27, .92 * speed);
  } else if (key === 'basicloc_place_flying') {
    room(926 / speed, .164, .158, 403);
    hit(pick('fabric2', 'fabric3'), random(86, 120), .51, -.94 * speed, -.24);
    hit('page0', random(189, 237), .51, speed, .24);
    swell('air', 268, .27, 1.08 * speed, 1.18);
  } else if (key === 'combat_creature_deth_gen' || key === 'combat_boardclear_fumigate') {
    const sweep = key === 'combat_boardclear_fumigate';
    room((sweep ? 2210 : 1380) / speed, sweep ? .323 : .269, .239, sweep ? 1120 : 729);
    hit('leather', 125, .73, .76 * speed, -.14);
    hit('plank1', 165, .82, .79 * speed, .18, soft);
    body(151, 85 * speed, .51, 145, .23);
    swell('rumble', 266, .71, .68 * speed);
    scatter(179, sweep ? 735 : 429, .33, 'wood0', 'grit0', 'stick0');
    if (sweep) {
      hit('thud1', 394, .59, .64 * speed);
      swell('breeze', 786, .16, .64, 1.33);
    }
  } else if (key === 'generic_buff') {
    room(1280 / speed, .187, .234, 767);
    hit('leather', 122, .52, 1.12 * speed);
    swell('breeze', 222, .138, 1.31 * speed);
    pluck(121, G, .163, 173, -.22);
    halo(170, D * 2, .061, 224);
    scatter(212, 325, .077, 'grit1', 'step1');
  } else if (key === 'ability_hexproof' || key === 'shield_etb') {
    room(1220 / speed, .179, .246, 820);
    hit('wood0', 127, .52, .67 * speed, .15, soft);
    hit('glass1', 142, .22, .78 * speed, -.18, soft);
    swell('air', 182, .16, -.92 * speed);
    halo(98, A, .086, 199);
  } else {
    return false;
  }
  return true;
}
