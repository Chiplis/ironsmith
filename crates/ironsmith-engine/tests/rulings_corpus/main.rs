//! Data-driven checks for scripts/rulings_corpus.py
#[path = "../rulings/support.rs"]
#[allow(dead_code, unused_imports)]
mod support;
use serde_json::{Value as Json, json};
use std::{
    fs,
    io::{self, BufRead},
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
};
use support::*;
const FIXTURES: &str = "";
#[allow(dead_code)]
struct Case {
    id: usize,
    scenario: String,
    name: String,
    comment: String,
    subject: Subject,
    accessed: std::cell::Cell<bool>,
}
struct Subject {
    def: CardDefinition,
    faces: Vec<CardDefinition>,
}
// Mark probes that never read the subject definition. Reading it is necessary
// for a direct test but does not by itself prove exhaustive card coverage.
impl std::ops::Deref for Case {
    type Target = Subject;
    fn deref(&self) -> &Subject {
        self.accessed.set(true);
        &self.subject
    }
}
fn subject(job: &Json) -> Vec<CardDefinition> {
    if let Some(block) = job["block"].as_str() {
        let name = job["name"].as_str().unwrap();
        return vec![
            ironsmith_compiler_runtime::compile_to_runtime_definition(name, block, false)
                .unwrap_or_else(|e| panic!("catalog unavailable; compile failed: {e:?}")),
        ];
    }
    let route = job["route"].as_str().expect("missing card route");
    assert!(
        route
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    );
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/ui/public/cards")
        .join(format!("{route}.json"));
    let mut data: Json = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let mut defs: Vec<_> = data["artifacts"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .map(|a| {
            ironsmith_runtime_catalog::artifact_materializer::materialize_definition(
                serde_json::from_value(a["payload"]["definition"].take()).unwrap(),
            )
            .unwrap()
        })
        .collect();
    let ids: std::collections::HashMap<_, _> =
        defs.iter().map(|d| (d.card.id, CardId::new())).collect();
    for d in &mut defs {
        d.card.id = ids[&d.card.id];
        d.card.other_face = d.card.other_face.map(|other| ids[&other]);
    }
    let names: Vec<_> = defs.iter().map(|x| x.card.name.as_str()).collect();
    assert_eq!(
        names,
        job["faces"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_str().unwrap())
            .collect::<Vec<_>>(),
        "card mismatch"
    );
    defs
}
fn panic_text(e: Box<dyn std::any::Any + Send>) -> String {
    e.downcast_ref::<String>()
        .cloned()
        .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_else(|| "unknown panic".into())
}
// A stack overflow aborts the process before catch_unwind can run. Keep
// recursive characteristic queries in a separate process and only attribute
// an abort to a case when it is the sole input of that process.
fn isolated(job: &Json, row: &Json) {
    let mut single = job.clone();
    single["cases"] = json!([row]);
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "run_corpus", "--nocapture"])
        .env("RULINGS_SINGLE_CASE", single.to_string())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if output.status.success() {
        let results: Vec<_> = stdout
            .lines()
            .filter(|l| l.starts_with("RULING_RESULT "))
            .collect();
        assert_eq!(
            results.len(),
            1,
            "missing isolated result for {}",
            row["id"]
        );
        println!("{}", results[0]);
    } else {
        let overflow = stderr.contains("stack overflow") || stderr.contains("overflowed its stack");
        let status = if overflow { "failed" } else { "fixture_error" };
        let diagnostic = if overflow {
            "stack overflow in isolated ruling test".to_owned()
        } else {
            format!("isolated test exited {}: {}", output.status, stderr)
        };
        println!(
            "RULING_RESULT {}",
            json!({"id":row["id"],"family":row["family"],
            "scenario":row["scenario"],"status":status,"diagnostic":diagnostic})
        );
    }
}

fn execute(job: Json, child: bool) {
    let faces = catch_unwind(AssertUnwindSafe(|| subject(&job))).map_err(panic_text);
    for row in job["cases"].as_array().unwrap() {
        if !child && row["family"] == "staticbuff" && row["scenario"] == "counts" {
            isolated(&job, row);
            continue;
        }
        let mut accessed = false;
        let (status, diagnostic) = match &faces {
            Err(msg) => ("fixture_error", msg.clone()),
            Ok(defs) => {
                let c = Case {
                    id: row
                        .get("fixture_id")
                        .unwrap_or(&row["id"])
                        .as_u64()
                        .unwrap() as usize,
                    scenario: row["scenario"].as_str().unwrap().into(),
                    name: job["name"].as_str().unwrap().into(),
                    comment: row["comment"].as_str().unwrap().into(),
                    subject: Subject {
                        def: defs[0].clone(),
                        faces: defs.clone(),
                    },
                    accessed: Default::default(),
                };
                let result = catch_unwind(AssertUnwindSafe(|| {
                    dispatch(row["family"].as_str().unwrap(), &c)
                }));
                accessed = c.accessed.get();
                match result {
                    // Some setups reach a format decision that has no executable
                    // action in the draft API. A successful setup is never a pass.
                    Ok(()) if c.scenario.starts_with("unsupported:") => {
                        ("unsupported", c.scenario["unsupported:".len()..].to_owned())
                    }
                    Ok(()) => ("passed", String::new()),
                    Err(e) => ("failed", panic_text(e)),
                }
            }
        };
        println!(
            "RULING_RESULT {}",
            json!({"id":row["id"],"family":row["family"],"scenario":row["scenario"],"status":status,"diagnostic":diagnostic,"subject_accessed":accessed})
        );
    }
}
#[test]
#[ignore = "Run via python3 scripts/rulings_corpus.py with a local snapshot"]
fn run_corpus() {
    if let Ok(input) = std::env::var("RULINGS_SINGLE_CASE") {
        return execute(serde_json::from_str(&input).unwrap(), true);
    }
    let f = fs::File::open(std::env::var("RULINGS_PLAN").unwrap()).unwrap();
    let lines = std::sync::Mutex::new(io::BufReader::new(f).lines());
    // A stuck payment search can exhaust memory before the other workers
    // finish. Exit the test process, leaving unreported checks missing so
    // the Python runner can reconcile them and support a focused retry.
    let limit = std::env::var("RULINGS_TIMEOUT_SECONDS")
        .map(|s| s.parse::<u64>().unwrap())
        .unwrap_or(60);
    let active = std::sync::Mutex::new(std::collections::HashMap::new());
    let (finished, wait) = std::sync::mpsc::channel::<()>();
    std::thread::scope(|s| {
        let running = &active;
        s.spawn(move || {
            while let Err(std::sync::mpsc::RecvTimeoutError::Timeout) =
                wait.recv_timeout(std::time::Duration::from_secs(1))
            {
                for (start, name) in running.lock().unwrap().values() {
                    if std::time::Instant::elapsed(start).as_secs() >= limit {
                        eprintln!("Ruling job exceeded {limit}s for {name}");
                        std::process::exit(124);
                    }
                }
            }
        });
        let input = &lines;
        let workers = std::env::var("RULINGS_WORKERS")
            .map(|s| s.parse::<std::num::NonZeroUsize>().expect("positive RULINGS_WORKERS").get())
            .unwrap_or(6);
        for i in 0..std::thread::available_parallelism().unwrap().get().min(workers) {
            let worker = finished.clone();
            s.spawn(move || {
                let _worker = worker;
                loop {
                    let Some(line) = input.lock().unwrap().next() else {
                        break;
                    };
                    let job: Json = serde_json::from_str(&line.unwrap()).unwrap();
                    running
                        .lock()
                        .unwrap()
                        .insert(i, (std::time::Instant::now(), job["name"].clone()));
                    execute(job, false);
                    running.lock().unwrap().remove(&i);
                }
            });
        }
        drop(finished);
    });
}

// Family registry
macro_rules! families {
    ($($name:ident),+ $(,)?) => {
        $(mod $name;)+
        fn dispatch(family: &str, c: &Case) {
            match family {
                $(stringify!($name) => $name::run(c),)+
                _ => panic!("Unknown family {family}"),
            }
        }
    };
}

families! {
    abilitiescost,
    accessory,
    accumulate,
    accumulated,
    activecondition,
    adventure,
    adventuresmore,
    affiliation,
    affiliationcards,
    affinitytags,
    afterdeath,
    aldera,
    alderb,
    alderc,
    alderd,
    aldere,
    alderf,
    alliances,
    alteredstats,
    alternate,
    alternativeprices,
    amass,
    ambusher,
    animate,
    animatedlands,
    announce,
    armor,
    arrivals,
    arrivalsmany,
    arrivalswitch,
    ascend,
    ascension,
    assist,
    attachedthings,
    attack,
    attackentry,
    attackevents,
    attire,
    aura,
    auraexit,
    autospells,
    awaken,
    awakenplus,
    baseline,
    battalion,
    battlefieldcombat,
    battles,
    beecha,
    beechb,
    beechc,
    beechd,
    beeche,
    beechf,
    blanking,
    blink,
    blockevents,
    boast,
    books,
    bookwork,
    borrowed,
    boundaries,
    brawl,
    cascade,
    cases,
    castingrates,
    castwatch,
    cedara,
    cedarb,
    cedarc,
    cedard,
    cedare,
    cedarf,
    cedarg,
    celebration,
    chains,
    changecopy,
    changing,
    changingcombat,
    channel,
    channeling,
    choicesordered,
    chosen,
    chroma,
    cipher,
    circle,
    clash,
    cmdsetup,
    color,
    colorshifts,
    combat,
    combatcosts,
    combatoptions,
    combatredirect,
    combatvalues,
    commander,
    commanderzone,
    companion,
    consume,
    controllerchoice,
    controllingmind,
    controlturn,
    convert,
    convoke,
    copied,
    copiedforms,
    copyingthings,
    costchoice,
    costmore,
    counterchoice,
    counterloss,
    counters,
    countersadded,
    coven,
    craft,
    crime,
    cycle,
    damagememory,
    damaging,
    deadlines,
    delay,
    delve,
    delveexile,
    demonstrate,
    denial,
    departing,
    destiny,
    detain,
    dice,
    dilemma,
    discardcast,
    discount,
    distributed,
    distribution,
    divining,
    divinity,
    dogwooda,
    dogwoodb,
    dogwoodc,
    dogwoodd,
    dogwoode,
    dogwoodf,
    domain,
    doubles,
    doubling,
    draftactions,
    drafted,
    drain,
    draworder,
    drawreplace,
    dungeon,
    duplicate,
    dusk,
    dyingreturn,
    earthwork,
    echoes,
    echoing,
    elma,
    elmb,
    elmc,
    elmd,
    elme,
    elmf,
    emerge,
    enchanted,
    enchantments,
    endure,
    energy,
    enrage,
    enteringmore,
    entersif,
    escape,
    evaluate,
    evasion,
    evoke,
    excessdamage,
    exclusions,
    exilecast,
    exilehideaway,
    expend,
    experience,
    explore,
    extraattack,
    facedown,
    federation,
    fieldcounts,
    fight,
    filtering,
    fira,
    firb,
    firc,
    fird,
    fire,
    firf,
    firstdraw,
    fixedx,
    flashback,
    flavor,
    floating,
    foretold,
    forked,
    formidable,
    freecast,
    freemana,
    fuse,
    gates,
    gear,
    giant,
    gift,
    ginkgoa,
    ginkgob,
    ginkgoc,
    ginkgod,
    ginkgoe,
    ginkgof,
    gods,
    grants,
    grapple,
    gravecast,
    gravechoices,
    gravecount,
    gravepermissions,
    graves,
    groupchoice,
    guarded,
    hands,
    handsizes,
    hardchoices,
    healing,
    hidden,
    hiddenchoices,
    hideaway,
    hollya,
    hollyb,
    hollyc,
    hollyd,
    hollye,
    hollyf,
    hollyg,
    hurtmore,
    identity,
    images,
    imprint,
    impulse,
    incidental,
    invalid,
    investigate,
    ivya,
    ivyb,
    ivyc,
    ivyd,
    ivye,
    ivyf,
    junipera,
    juniperb,
    juniperc,
    juniperd,
    junipere,
    juniperf,
    kane,
    kelpa,
    kelpb,
    kelpc,
    kelpd,
    kelpe,
    kelpf,
    kicker,
    landbase,
    landfall,
    lands,
    landturns,
    landwake,
    lastseen,
    laurela,
    laurelb,
    laurelc,
    laureld,
    laurele,
    laurelf,
    layers,
    lesson,
    lethal,
    levels,
    library,
    libraryevents,
    libraryreveal,
    licid,
    lifegain,
    lifelock,
    lifemath,
    lifereset,
    lifeshift,
    limited,
    linkedentry,
    linkedexile,
    linkedpermission,
    linkedreturn,
    locks,
    losttarget,
    loyalty,
    machines,
    madness,
    madnesscost,
    manaeffects,
    manaforms,
    manaobjects,
    manaoffers,
    manavalue,
    manifest,
    manifested,
    manufactors,
    maplea,
    mapleb,
    maplec,
    mapled,
    maplee,
    maplef,
    masks,
    mastery,
    menacecombat,
    mergedcards,
    midcast,
    mill,
    milled,
    mimic,
    mirror,
    mirroredtargets,
    mirrorforms,
    mirrorvalues,
    modal,
    modes,
    modified,
    monarch,
    monstrous,
    moreartifacts,
    mourn,
    multiillegal,
    multiplayer,
    myriad,
    negation,
    negotiation,
    negotiations,
    nutmega,
    nutmegb,
    nutmegc,
    nutmegd,
    nutmege,
    nutmegf,
    oaka,
    oakb,
    oakc,
    oakd,
    oake,
    oakf,
    offspring,
    oncast,
    opposed,
    ordering,
    otherface,
    outsidecards,
    overwrites,
    painter,
    paradox,
    partners,
    passage,
    paymentmix,
    paymentwindows,
    permanent,
    permanenttype,
    persist,
    phasing,
    physicalcard,
    piloting,
    pinea,
    pineb,
    pinec,
    pined,
    pinee,
    pinef,
    planarcost,
    planeswalker,
    plot,
    polymorphs,
    precast,
    prepare,
    price,
    prices,
    primal,
    priority,
    prioritycost,
    processor,
    proliferate,
    protectdamage,
    proto,
    pumps,
    quincea,
    quinceb,
    quincec,
    quinced,
    quincee,
    quincef,
    quotes,
    rallying,
    randompicks,
    rebirth,
    redirect,
    redirectcopy,
    redirection,
    reducedprices,
    reeda,
    reedb,
    reedc,
    reedd,
    reede,
    reedf,
    reflex,
    relics,
    repartee,
    replicate,
    reroll,
    returner,
    returning,
    reveal,
    revealed,
    revealedcost,
    revealorder,
    revenants,
    revivalmore,
    revolt,
    riot,
    roleplay,
    roles,
    sacrifices,
    saddle,
    saga,
    schooling,
    scions,
    searchcontrols,
    season,
    secondlife,
    secret,
    selection,
    selfreturn,
    selftarget,
    sequence,
    setvalues,
    sharedtypes,
    shield,
    shielded,
    shrines,
    silenced,
    simultaneous,
    skirmish,
    snowy,
    speed,
    spellaccess,
    spellclone,
    spellsums,
    spellwatch,
    spentmana,
    spiritlink,
    split,
    sprucea,
    spruceb,
    sprucec,
    spruced,
    sprucee,
    sprucef,
    stackmoves,
    staticbuff,
    staticcount,
    stickerkick,
    stolen,
    stow,
    strikehit,
    strikemore,
    substantial,
    support_targets,
    surge,
    survival,
    suspect,
    suspend,
    suspendlater,
    takencontrol,
    tapping,
    targetingmore,
    targetsleft,
    targettriggers,
    terrains,
    thymea,
    thymeb,
    thymec,
    thymed,
    thymee,
    thymef,
    timingwindows,
    tokencopy,
    tokenrules,
    tokensmore,
    totalcost,
    totalvalue,
    trades,
    transcribe,
    transformtrigger,
    transientview,
    trap,
    travel,
    tribal,
    tributes,
    triggercopy,
    turncounts,
    turnphases,
    turns,
    twins,
    typing,
    typings,
    unblocked,
    unbroken,
    untapping,
    upkeep,
    valiance,
    valuedstats,
    variables,
    verifycritical,
    villain,
    vote,
    walkers,
    war,
    warding,
    xcosts,
    xzones,
    zerochoice,
}
