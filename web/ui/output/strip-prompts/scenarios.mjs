// One entry per decision prompt layout. Omniscience makes spells free.
const OMNI = ["Omniscience"];
const LIB = ["Llanowar Elves", "Lightning Bolt", "Counterspell", "Dark Ritual", "Giant Growth", "Swords to Plowshares",
  "Brainstorm", "Ponder", "Sol Ring", "Hill Giant", "Serra Angel", "Shivan Dragon", "Wrath of God", "Fireball",
  "Birds of Paradise", "Shock", "Duress", "Opt", "Island", "Forest"];
export const SCENARIOS = {
  yesno: { alice: OMNI, hand: ["Temple Garden"], actions: [{ name: "Temple Garden", kind: "play_land" }] },
  modes: { alice: [...OMNI, "Grizzly Bears"], bob: ["Island", "Hill Giant"], hand: ["Izzet Charm"], actions: [{ name: "Izzet Charm" }] },
  modesMulti: { alice: [...OMNI, "Grizzly Bears"], bob: ["Island", "Hill Giant"], hand: ["Cryptic Command"], actions: [{ name: "Cryptic Command" }] },
  creatureType: { alice: OMNI, hand: ["Cavern of Souls"], actions: [{ name: "Cavern of Souls", kind: "play_land" }] },
  color: { alice: OMNI, hand: ["Painter's Servant"], actions: [{ name: "Painter's Servant" }] },
  targets: { alice: [...OMNI, "Grizzly Bears", "Grizzly Bears", "Llanowar Elves"], bob: ["Island", "Hill Giant", "Serra Angel"], hand: ["Coordinated Assault"], actions: [{ name: "Coordinated Assault" }] },
  targetsMulti: { alice: OMNI, bob: ["Island", "Sol Ring", "Hill Giant", "Glorious Anthem"], hand: ["Decimate"], actions: [{ name: "Decimate" }] },
  divided: { alice: OMNI, bob: ["Island", "Hill Giant", "Grizzly Bears"], hand: ["Electrolyze"], actions: [{ name: "Electrolyze" }] },
  sacrifice: { alice: [...OMNI, "Grizzly Bears", "Grizzly Bears", "Llanowar Elves", "Hill Giant"], hand: ["Village Rites"], actions: [{ name: "Village Rites" }] },
  discard: { alice: OMNI, hand: ["Faithless Looting", "Lightning Bolt", "Counterspell", "Shock", "Opt", "Duress", "Island"], actions: [{ name: "Faithless Looting" }] },
  tutor: { alice: OMNI, hand: ["Demonic Tutor"], aliceLibrary: LIB, actions: [{ name: "Demonic Tutor" }] },
  lookTop: { alice: OMNI, hand: ["Impulse"], aliceLibrary: LIB, actions: [{ name: "Impulse" }] },
  scry: { alice: OMNI, hand: ["Preordain"], aliceLibrary: LIB, actions: [{ name: "Preordain" }] },
  number: { alice: OMNI, hand: ["Toxic Deluge"], actions: [{ name: "Toxic Deluge" }] },
  textInput: { alice: OMNI, hand: ["Meddling Mage"], actions: [{ name: "Meddling Mage" }] },
};
Object.assign(SCENARIOS, {
  distribute: { alice: OMNI, bob: ["Island", "Hill Giant", "Grizzly Bears"], hand: ["Electrolyze"], actions: [{ name: "Electrolyze" }],
    steps: [{ option: "Hill Giant", wait: 700 }, { option: "Grizzly Bears", wait: 700 }, { dock: "submit", wait: 1500, shot: "after" }] },
  counters: { alice: ["Swamp", "Swamp", "Swamp", "Swamp", "Hex Parasite"], bob: ["Island", "Ajani Goldmane"], actions: [{ name: "Hex Parasite", kind: "activate_ability" }],
    steps: [{ click: ".desktop-decision-window input, .battlefield-human-action-dock input", wait: 200 }, { key: "Backspace" }, { type: "2", wait: 300 }, { dock: "submit", wait: 1500, shot: "pip" }, { option: "Black mana", wait: 1200 }, { js: "(document.querySelector('.desktop-decision-window')?.innerText||'NONE '+document.querySelector('.battlefield-human-action-dock')?.innerText).slice(0,160).replace(/\\n/g,' | ')" }, { option: "Ajani", wait: 800 }, { dock: "submit", wait: 1500 }, { js: "(document.querySelector('.desktop-decision-window')?.innerText||'NONE '+document.querySelector('.battlefield-human-action-dock')?.innerText).slice(0,160).replace(/\\n/g,' | ')" }, { click: ".desktop-payment-actions__header-probe, .desktop-payment-actions .desktop-decision-window__header", wait: 600 }, { js: "document.querySelector('.desktop-payment-actions') ? 'still paying after header click' : 'CANCELLED by header click'" }, { click: ".desktop-payment-action--pay", wait: 1500 }, { js: "(document.querySelector('.desktop-decision-window')?.innerText||'NONE '+document.querySelector('.battlefield-human-action-dock')?.innerText).slice(0,160).replace(/\\n/g,' | ')" }] },
  waiting: { alice: OMNI, bob: ["Island", "Hill Giant", "Grizzly Bears"], hand: ["Diabolic Edict"], actions: [{ name: "Diabolic Edict" }],
    init: { "ironsmith.followActivePlayer": "false", "ironsmith.goldfishSeats": "[]" },
    steps: [{ option: "Bob", wait: 600 }, { dock: "submit", wait: 2000 }, { passUntilChoice: true, wait: 2000 }, { js: "(document.querySelector('.desktop-decision-window')?.innerText||'NONE '+document.querySelector('.battlefield-human-action-dock')?.innerText).slice(0,160).replace(/\\n/g,' | ')" }] },
});
Object.assign(SCENARIOS, {
  phyrexian: { alice: ["Swamp", "Swamp", "Swamp", "Swamp", "Hex Parasite"], bob: ["Island", "Ajani Goldmane"], actions: [{ name: "Hex Parasite", kind: "activate_ability" }],
    steps: [{ click: ".desktop-decision-window input", wait: 200 }, { key: "Backspace" }, { type: "2", wait: 300 }, { dock: "submit", wait: 1500 }] },
  search: { alice: OMNI, hand: ["Cavern of Souls"], actions: [{ name: "Cavern of Souls", kind: "play_land" }],
    steps: [{ click: ".desktop-decision-window__search input", wait: 200 }, { type: "an", wait: 900 }] },
});
Object.assign(SCENARIOS, {
  attackersEmpty: { alice: ["Plains", "Grizzly Bears", "Grizzly Bears", "Grizzly Bears", "Hill Giant"], bob: ["Island", "Serra Angel"], stopKind: "attackers", maxPasses: 12 },
  attackers: { alice: ["Plains", "Grizzly Bears", "Grizzly Bears", "Grizzly Bears", "Hill Giant", "Llanowar Elves"], bob: ["Island", "Serra Angel"], stopKind: "attackers", maxPasses: 12,
    steps: [{ click: ".game-card[data-card-name='Grizzly Bears']", wait: 700 }, { click: ".game-card[data-card-name='Grizzly Bears']", wait: 700 }, { click: ".game-card[data-card-name='Hill Giant']", wait: 700 }, { click: ".game-card[data-card-name='Llanowar Elves']", wait: 900 }] },
  blockers: { alice: ["Plains", "Grizzly Bears", "Grizzly Bears", "Hill Giant"], bob: ["Island", "Serra Angel", "Craw Wurm", "Craw Wurm"], stopKind: "blockers", maxPasses: 40,
    answers: { attackers: "attackAllIfBob" }, init: { "ironsmith.followActivePlayer": "false", "ironsmith.goldfishSeats": "[]" },
    steps: [{ click: ".game-card[data-card-name='Hill Giant']", wait: 600 }, { click: ".game-card[data-card-name='Serra Angel']", wait: 800 }, { click: ".game-card[data-card-name='Grizzly Bears']", wait: 600 }, { click: ".game-card[data-card-name='Craw Wurm']", wait: 900 }] },
});
Object.assign(SCENARIOS, {
  payment: { alice: ["Plains", "Mountain", "Mountain", "Grizzly Bears"], bob: ["Island", "Hill Giant"], hand: ["Lightning Helix"], actions: [{ name: "Lightning Helix" }],
    steps: [{ option: "Bob", wait: 600 }, { dock: "submit", wait: 2500 }] },
});
Object.assign(SCENARIOS, {
  beginCombat: { alice: ["Plains", "Grizzly Bears"], bob: ["Island"], stopKind: "priority", maxPasses: 0,
    steps: [{ js: "document.querySelector('[data-human-action-dock]')?.innerText.replace(/\\n/g,' | ')" },
      { click: "[data-human-action-dock] .decision-main-button", wait: 2500 },
      { js: "(()=>{const s=window.__ironsmithE2E.runtimeState();return {phase:s.phase,step:s.step,decision:s.decision?.kind,player:s.decision?.player,dock:document.querySelector('[data-human-action-dock]')?.innerText.replace(/\\n/g,' | ')}})()", shot: "stopped" }] },
});
