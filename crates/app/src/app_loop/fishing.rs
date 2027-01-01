//! Local action-pack adapter and an independent short fishing activity.
//! Only eight named directories are indexed. No Windows code is executed.
use super::RuntimeState;
use crate::anim::{ActionState, SegmentPhase};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use vpet_content::{AnimatType, AnimationIndex, GraphType};
use vpet_core::ModeType;
use vpet_render::MenuEntry as Row;

pub(super) const MENU: u32 = 19;
pub(super) const FIRST: u32 = 40;
pub(super) const LAST: u32 = 65;
const WAIT: &str = "Fisher_Wait";
const REEL: &str = "Fisher_Reel";
const LAND: &str = "Fisher_Land";
const MISS: &str = "Fisher_Miss";
// Adapted metadata from YIYuNCU/VPet.Plugin.Fisher (Apache-2.0).
// Fish.psv and docs/csv/fish.csv, see tools/loris/licenses/Fisher.txt.
// Name, min/max grams, preferred bait, depth (0 = any), base sale price.
const SPECIES: [(&str, u32, u32, usize, usize, u64); 30] = [
    ("White minnow", 100, 500, 0, 1, 8),
    ("Crucian carp", 200, 1500, 1, 1, 8),
    ("Grass carp", 1000, 6000, 2, 1, 8),
    ("Common carp", 1000, 8000, 2, 3, 16),
    ("Pond loach", 50, 300, 1, 3, 16),
    ("Mandarin fish", 500, 4000, 4, 3, 36),
    ("Koi", 1000, 10000, 3, 2, 36),
    ("Blossom goldfish", 200, 1000, 3, 1, 60),
    ("Moonlight koi", 3000, 15000, 3, 2, 80),
    ("Blossom guardian", 15000, 40000, 3, 0, 320),
    ("Pale chub", 50, 400, 0, 1, 8),
    ("Chinese hooksnout", 60, 600, 4, 2, 8),
    ("Stone moroko", 10, 80, 0, 1, 8),
    ("Ayu", 80, 500, 2, 1, 16),
    ("Spined loach", 30, 160, 1, 3, 16),
    ("Rainbow trout", 500, 6000, 1, 2, 36),
    ("Masu trout", 200, 2500, 4, 3, 36),
    ("Maple trout", 900, 7000, 1, 2, 60),
    ("Amber spirit", 1200, 9600, 3, 3, 80),
    ("Flame dragon trout", 8000, 26000, 1, 0, 320),
    ("Sardine", 60, 350, 0, 1, 8),
    ("Horse mackerel", 120, 900, 4, 1, 8),
    ("Grey mullet", 300, 3000, 2, 3, 8),
    ("Pufferfish", 200, 1600, 4, 1, 16),
    ("Clownfish", 20, 120, 1, 2, 16),
    ("Sea bream", 500, 6500, 4, 3, 36),
    ("Tuna", 5000, 90000, 4, 2, 36),
    ("Ocean sunfish", 50000, 600000, 2, 1, 60),
    ("Prism flying fish", 200, 1700, 4, 1, 80),
    ("Azure sailfish", 30000, 120000, 4, 0, 320),
];
const SITES: [&str; 3] = ["Loli Lake", "Maple Gorge", "Sunny Coast"];
const BAIT: [&str; 5] = ["Bread", "Worm", "Corn", "Nectar", "Shrimp"];
const DEPTH: [&str; 4] = ["Any", "Shallows", "Midwater", "Deep"];
const PRICES: [u64; 4] = [100, 300, 700, 1500];

pub(super) fn attach(data: &Path, index: &mut AnimationIndex) -> bool {
    use AnimatType::*;
    let root = data.join("fisher-local");
    if !root.is_dir() {
        return false;
    }
    let clips = [
        ("WaitA", WAIT, AStart),
        ("WaitB", WAIT, BLoop),
        ("WaitC", WAIT, CEnd),
        ("ReelA", REEL, AStart),
        ("ReelB", REEL, BLoop),
        ("ReelC", REEL, CEnd),
        ("Land", LAND, Single),
        ("Miss", MISS, Single),
    ];
    let mut candidate = index.clone();
    for (suffix, name, part) in clips {
        let dir = root.join(format!("Fisher{suffix}"));
        let count = candidate.len();
        if !dir.join("info.lps").is_file() || dir.is_symlink() {
            return false;
        }
        candidate.merge_pet_dir("vup", &dir);
        if candidate.len() != count + 1
            || candidate.entries()[count].name != name
            || candidate
                .query(GraphType::Common, Some(name), part, ModeType::Nomal)
                .len()
                != 1
        {
            eprintln!("Fisher: invalid or duplicate clip {suffix}");
            return false;
        }
    }
    *index = candidate;
    eprintln!("Fisher: 8 desktop clips indexed");
    true
}

#[derive(Default, Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Journal {
    site: usize,
    depth: usize,
    bait: usize,
    rod: usize,
    coins: u64,
    stock: [u32; 5],
    bag: [u32; 30],
    value: [u64; 30],
    counts: [u32; 30],
    best: [u32; 30],
    misses: u32,
}
impl Journal {
    fn quote(&self) -> u64 {
        self.value.iter().copied().fold(0, u64::saturating_add)
    }
    fn sell(&mut self, i: usize) {
        self.coins = self.coins.saturating_add(self.value[i]);
        self.value[i] = 0;
        self.bag[i] = 0;
    }
    fn trade(&mut self, id: u32) -> bool {
        match id {
            47 => self.site = (self.site + 1) % 3,
            48 => self.depth = self.depth % 3 + 1,
            49 => self.bait = (self.bait + 1) % 5,
            51 if self.quote() > 0 => {
                for i in 0..30 {
                    self.sell(i)
                }
            }
            52 if self.bait > 0 && self.coins >= 15 && self.stock[self.bait] <= 9994 => {
                self.coins -= 15;
                self.stock[self.bait] += 5;
            }
            53 if self.rod < 4 && self.coins >= PRICES[self.rod] => {
                self.coins -= PRICES[self.rod];
                self.rod += 1;
            }
            56..=65 => {
                let i = self.site * 10 + (id - 56) as usize;
                if self.bag[i] == 0 {
                    return false;
                }
                self.sell(i);
            }
            _ => return false,
        }
        true
    }
    fn weights(&self) -> [usize; 10] {
        let bait = if self.stock[self.bait] > 0 {
            self.bait
        } else {
            0
        };
        std::array::from_fn(|j| {
            let fish = SPECIES[self.site * 10 + j];
            let mut n = [30, 26, 24, 16, 14, 8, 6, 4, 2, 1][j];
            if fish.3 == bait {
                n *= 3
            }
            if fish.4 == 0 || fish.4 == self.depth + 1 {
                n *= 2
            }
            if j >= 6 {
                n = n * (4 + self.rod * 2) / 4
            }
            n
        })
    }
    fn record(&mut self, fish: Option<(usize, u32)>) -> String {
        if let Some((i, g)) = fish {
            self.counts[i] = self.counts[i].saturating_add(1);
            let (_, min, max, _, _, base) = SPECIES[i];
            let price = base * 9 / 10
                + (base * 2 * u64::from(g.saturating_sub(min))) / (10 * u64::from(max - min));
            self.bag[i] = self.bag[i].saturating_add(1);
            self.value[i] = self.value[i].saturating_add(price);
            let record = g > self.best[i];
            self.best[i] = self.best[i].max(g);
            format!(
                "{}  {g} g{}",
                SPECIES[i].0,
                if record { "  New best!" } else { "" }
            )
        } else {
            self.misses = self.misses.saturating_add(1);
            "It got away!".into()
        }
    }
    fn save(&self, path: &Path) -> io::Result<()> {
        let dir = path
            .parent()
            .ok_or_else(|| io::Error::other("Missing parent"))?;
        fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(&serde_json::to_vec(self).map_err(io::Error::other)?)?;
        tmp.as_file().sync_all()?;
        tmp.persist(path).map_err(|e| e.error)?;
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Step {
    #[default]
    Off,
    Wait,
    Bite,
    Pull,
    Strike,
    Closing(&'static str),
    Result,
}
#[derive(Default)]
struct Round {
    step: Step,
    remaining: f64,
    manual: bool,
}
impl Round {
    fn click(&mut self) -> bool {
        if !self.manual {
            return false;
        }
        self.step = match self.step {
            Step::Wait | Step::Pull => Step::Closing(MISS),
            Step::Bite => Step::Closing(REEL),
            Step::Strike => Step::Closing(LAND),
            Step::Closing(_) => return true,
            _ => return false,
        };
        true
    }
    fn elapse(&mut self, dt: f64, success: bool) -> Option<&'static str> {
        self.remaining -= dt;
        if self.remaining > 0.0 {
            return None;
        }
        let mut prompt = None;
        self.step = match (self.step, self.manual) {
            (Step::Wait, true) => {
                self.remaining = 3.5;
                prompt = Some("Bite! Click me to hook!");
                Step::Bite
            }
            (Step::Pull, true) => {
                self.remaining = 3.0;
                prompt = Some("Now! Click to land it!");
                Step::Strike
            }
            (Step::Wait, false) => Step::Closing(REEL),
            (Step::Pull, false) if success => Step::Closing(LAND),
            (Step::Bite | Step::Strike | Step::Pull, _) => Step::Closing(MISS),
            _ => self.step,
        };
        prompt
    }
}

#[derive(Default)]
struct Rest {
    left: u8,
    due: bool,
    playing: Option<String>,
    elapsed: f64,
}

impl Rest {
    fn interval(fast: bool, roll: u64) -> u8 {
        if fast {
            1 + (roll % 2) as u8
        } else {
            3 + (roll % 3) as u8
        }
    }
    fn completed(&mut self) {
        if self.left > 0 {
            self.left -= 1;
            self.due = self.left == 0;
        }
    }
    fn owns(&self, state: &ActionState) -> bool {
        matches!(state, ActionState::IdleFidget { name: Some(n) } if self.playing.as_ref()==Some(n))
    }
}

pub(super) struct Angler {
    pub(super) ready: bool,
    round: Round,
    journal: bool,
    hooked: usize,
    icons: Vec<Option<super::Arc<super::Pixmap>>>,
    auto: f64,
    once: bool,
    rest: Rest,
    cooldown: f64,
    book: Journal,
    path: PathBuf,
    blocked: bool,
}
impl Angler {
    pub(super) fn open(data: &Path, profile: &str, ready: bool) -> Self {
        let id = profile
            .as_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        let path = data.join("fishing").join(format!("waters-{id}.json"));
        let book = match fs::read(&path) {
            Ok(buf) => serde_json::from_slice::<Journal>(&buf)
                .ok()
                .filter(|b| b.site < 3 && b.bait < 5 && b.depth < 3 && b.rod <= 4),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Some(Journal::default()),
            _ => None,
        };
        let mut icons = vec![None; 30];
        if ready && let Ok(base) = data.join("fisher-local").canonicalize() {
            let art = base.join("../../plugin/Art/Fish");
            for (i, icon) in icons.iter_mut().enumerate() {
                *icon = super::load_icon(&art.join(format!("{i:02}.png")), super::ICON_PX)
                    .map(super::Arc::new);
            }
        }
        Self {
            journal: false,
            icons,
            hooked: 0,
            ready,
            round: Round::default(),
            auto: 0.,
            once: false,
            rest: Rest::default(),
            cooldown: 0.,
            blocked: book.is_none(),
            book: book.unwrap_or_default(),
            path,
        }
    }
    fn commit(&mut self, book: Journal) -> bool {
        if let Err(e) = book.save(&self.path) {
            eprintln!("Fishing journal: {e}");
            self.blocked = true;
            self.auto = 0.;
            return false;
        }
        self.book = book;
        true
    }
    pub(super) fn summary(&self) -> String {
        if self.blocked {
            return "Check journal".into();
        }
        if self.once {
            return "Queued".into();
        }
        if self.rest.playing.is_some() {
            return "On break".into();
        }
        if self.auto.is_infinite() {
            return "Auto".into();
        }
        if self.auto > 0. {
            return format!("Auto {} min", (self.auto / 60.).ceil());
        }
        if self.round.step != Step::Off {
            return "Casting".into();
        }
        format!("{}/30", self.book.counts.iter().filter(|&&n| n > 0).count())
    }
}

fn hold_reason(w: &vpet_core::World, visible: bool) -> Option<&'static str> {
    if w.pet.sleeping {
        Some("Sleeping")
    } else if w.pet.mode == ModeType::Ill {
        Some("Ill")
    } else if let Some(work) = &w.active_work {
        Some(work.spec.kind.as_str())
    } else if w.trip.is_some() {
        Some("Travel")
    } else if w.focus.is_some() {
        Some("Focus")
    } else if w.planner.running {
        Some("Schedule")
    } else if !visible {
        Some("Hidden or held")
    } else if w.pet.strength < 20. {
        Some("Low stamina")
    } else if w.pet.strength_food < 20. {
        Some("Hungry")
    } else if w.pet.strength_drink < 20. {
        Some("Thirsty")
    } else {
        None
    }
}

impl RuntimeState {
    fn fishing_hold(&self) -> Option<&'static str> {
        let w = &self.world;
        if !self.fishing.ready || self.fishing.blocked {
            Some("Unavailable")
        } else {
            hold_reason(w, self.shell.visible() && !self.shell.is_dragging())
        }
    }
    fn can_fish(&self) -> bool {
        self.fishing_hold().is_none()
    }
    pub(super) fn fishing_status(&self) -> String {
        if (self.fishing.auto > 0. || self.fishing.once)
            && let Some(reason) = self.fishing_hold()
        {
            return format!("Paused: {reason}");
        }
        self.fishing.summary()
    }

    fn cancel_fishing_rest(&mut self) {
        if self.fishing.rest.owns(self.anim.state()) {
            let next = if let Some(w) = &self.world.active_work {
                ActionState::Working {
                    graph: w.spec.graph.clone(),
                }
            } else if self.world.pet.sleeping {
                ActionState::Sleeping { waking: false }
            } else {
                ActionState::Idle
            };
            self.anim
                .request_state(next, true, &self.anim_index, &mut self.world);
        }
        self.fishing.rest.playing = None;
    }

    // Use the same unlocked plays as work breaks, without taking over the work timer.
    fn fishing_rest(&mut self, dt: f64) -> bool {
        if self.fishing.rest.playing.is_some() {
            if !self.fishing.rest.owns(self.anim.state()) {
                self.fishing.rest.playing = None;
                return false;
            }
            self.fishing.rest.elapsed += dt;
            if self.fishing.rest.elapsed >= 18.0 {
                self.cancel_fishing_rest();
            }
            return true;
        }
        if !self.fishing.rest.due
            || self.fishing.auto <= 0.
            || !self.leisure.enabled
            || self.fishing.round.step != Step::Off
            || !matches!(self.anim.state(), ActionState::Idle)
            || self.anim.bubble_text().is_some()
        {
            return false;
        }
        self.fishing.rest.due = false;
        self.fishing.rest.left = Rest::interval(self.leisure.fast, self.world.rng.next_u64());
        let mut choices = self.anim.detour_choices(self.world.pet.level, "");
        choices.extend(
            [
                "meowlook", "aside", "yawning", "bubbles", "meow", "squat", "boring",
            ]
            .into_iter()
            .filter(|n| self.has_fidget(n))
            .map(str::to_owned),
        );
        if choices.len() > 1 {
            choices.retain(|n| n != &self.leisure.recent);
        }
        if choices.is_empty() {
            return false;
        }
        let name = choices.swap_remove(self.world.rng.next_index(choices.len()));
        let next = ActionState::IdleFidget {
            name: Some(name.clone()),
        };
        if self
            .anim
            .request_state(next, false, &self.anim_index, &mut self.world)
        {
            eprintln!("Leisure: fishing break={name:?}");
            self.leisure.recent = name.clone();
            self.fishing.rest.playing = Some(name);
            self.fishing.rest.elapsed = 0.;
            return true;
        }
        false
    }
    pub(super) fn fishing_entries(&self) -> Vec<Row> {
        let f = &self.fishing;
        let busy = !self.can_fish()
            || f.round.step != Step::Off
            || !matches!(
                self.anim.state(),
                ActionState::Idle | ActionState::IdleFidget { .. }
            );
        let b = &f.book;
        if f.blocked {
            return vec![Row::info("Check data/fishing and restart.")];
        }
        if f.journal {
            let mut rows = vec![
                Row::item(50, "Back to fishing").subtext(format!("{} coins", b.coins)),
                Row::item(47, "Change water").subtext(SITES[b.site]),
                Row::header("Sell by species").subtext("Held / Best / Value"),
            ];
            for i in b.site * 10..b.site * 10 + 10 {
                let (name, _, _, bait, depth, _) = SPECIES[i];
                let label = if b.counts[i] == 0 {
                    format!("{} / {}", BAIT[bait], DEPTH[depth])
                } else {
                    format!("x{}  {}g  +{}", b.bag[i], b.best[i], b.value[i])
                };
                let mut row = Row::item(56 + (i % 10) as u32, name)
                    .subtext(label)
                    .disabled(b.bag[i] == 0);
                if let Some(icon) = &f.icons[i] {
                    row = row.icon(icon.clone())
                }
                rows.push(row);
            }
            rows.push(Row::info(format!(
                "{} catches   {} missed",
                b.counts.iter().map(|n| u64::from(*n)).sum::<u64>(),
                b.misses
            )));
            return rows;
        }
        let bait = if b.bait == 0 {
            "Bread (free)".to_string()
        } else {
            format!("{} x{}", BAIT[b.bait], b.stock[b.bait])
        };
        let mut rows = vec![
            Row::header(format!("Fishing   {}", f.summary())).subtext(format!("{} coins", b.coins)),
            Row::item(47, "Water").subtext(SITES[b.site]),
            Row::item(48, "Cast depth").subtext(DEPTH[b.depth + 1]),
            Row::item(49, "Bait").subtext(bait),
            Row::item(50, "Journal / Fish bag").subtext(format!(
                "{} held",
                b.bag.iter().map(|n| u64::from(*n)).sum::<u64>()
            )),
            Row::item(51, "Sell all waters")
                .subtext(format!("+{}", b.quote()))
                .disabled(b.quote() == 0),
            Row::item(52, "Buy 5 selected bait")
                .subtext("15 coins")
                .disabled(b.bait == 0 || b.coins < 15 || b.stock[b.bait] > 9994),
            Row::item(53, format!("Rod Lv.{}   Upgrade", b.rod + 1))
                .subtext(
                    PRICES
                        .get(b.rod)
                        .map(|v| format!("{v} coins"))
                        .unwrap_or_else(|| "Max".to_string()),
                )
                .disabled(b.rod >= 4 || b.coins < PRICES[b.rod]),
            Row::separator(),
            Row::item(40, "Cast by hand")
                .subtext("Click on cues")
                .disabled(busy),
            Row::item(41, "One automatic cast")
                .subtext(if busy { "Queue" } else { "" })
                .disabled(f.round.step != Step::Off),
        ];
        for (id, t) in [
            (42, "15 min"),
            (43, "30 min"),
            (44, "60 min"),
            (45, "Unlimited"),
        ] {
            rows.push(Row::item(id, format!("Auto fishing   {t}")).disabled(f.blocked));
        }
        rows.push(
            Row::item(46, "Stop fishing")
                .disabled(!f.once && f.auto == 0. && f.round.step == Step::Off),
        );
        if let Some(reason) = self.fishing_hold() {
            let hint = if f.auto > 0. || f.once {
                "Queued until free"
            } else {
                "Auto will queue"
            };
            rows.push(Row::info(format!("{reason}  -  {hint}")))
        } else if busy && f.round.step == Step::Off {
            rows.push(Row::info("Waiting for idle"))
        } else if b.bait > 0 && b.stock[b.bait] == 0 {
            rows.push(Row::info("Out of bait. Using free bread."))
        }
        rows
    }
    fn abort_cast(&mut self) {
        self.fishing.round = Round::default();
        self.anim.fishing_done = false;
        self.anim.wants_cast = false;
        if matches!(self.anim.state(), ActionState::Angling(_)) {
            let next = if self.world.pet.sleeping {
                ActionState::Sleeping { waking: false }
            } else if let Some(w) = &self.world.active_work {
                ActionState::Working {
                    graph: w.spec.graph.clone(),
                }
            } else {
                ActionState::Idle
            };
            self.anim
                .request_state(next, true, &self.anim_index, &mut self.world);
        }
    }
    pub(super) fn fishing_action(&mut self, id: u32) {
        if id >= 47 {
            if id == 50 {
                self.fishing.journal = !self.fishing.journal
            } else if !self.fishing.blocked {
                let mut book = self.fishing.book.clone();
                if book.trade(id) {
                    self.fishing.commit(book);
                }
            }
            self.redraw_menu(id);
            return;
        }
        self.fishing.journal = false;
        self.close_context_menu();
        self.cancel_fishing_rest();
        self.fishing.rest = Rest::default();
        self.fishing.once = false;
        self.anim.wants_cast = false;
        if id == 46 {
            self.fishing.auto = 0.;
            self.abort_cast();
            return;
        }
        if self.fishing.blocked || !self.fishing.ready {
            return;
        }
        if id == 41 && self.fishing.round.step == Step::Off {
            self.fishing.auto = 0.;
            self.fishing.once = true;
        } else if id >= 42 {
            if self.leisure.enabled {
                self.fishing.rest.left =
                    Rest::interval(self.leisure.fast, self.world.rng.next_u64());
            }
            self.fishing.auto = match id {
                42 => 900.,
                43 => 1800.,
                44 => 3600.,
                _ => f64::INFINITY,
            };
            self.fishing.cooldown = 0.;
        } else if self.can_fish()
            && self.fishing.round.step == Step::Off
            && matches!(
                self.anim.state(),
                ActionState::Idle | ActionState::IdleFidget { .. }
            )
        {
            self.fishing.auto = 0.;
            self.cast(id == 40);
        }
        if id >= 41
            && let Some(reason) = self.fishing_hold()
        {
            self.say(&format!("Fishing queued ({reason})."), 2600);
        }
    }
    fn cast(&mut self, manual: bool) {
        self.anim.fishing_done = false;
        if self.anim.request_state(
            ActionState::Angling(WAIT),
            false,
            &self.anim_index,
            &mut self.world,
        ) {
            let mut b = self.fishing.book.clone();
            let weights = b.weights();
            let mut pick = self.world.rng.next_index(weights.iter().sum());
            let slot = weights
                .iter()
                .position(|&w| {
                    if pick < w {
                        true
                    } else {
                        pick -= w;
                        false
                    }
                })
                .expect("positive weights");
            self.fishing.hooked = b.site * 10 + slot;
            if b.bait != 0 && b.stock[b.bait] > 0 {
                b.stock[b.bait] -= 1;
                if !self.fishing.commit(b) {
                    self.abort_cast();
                    return;
                }
            }
            self.fishing.round = Round {
                step: Step::Wait,
                remaining: 4. + self.world.rng.next_index(6) as f64,
                manual,
            };
            if manual {
                self.say("Wait for the bite...", 2400)
            }
        }
    }
    pub(super) fn fishing_click(&mut self) -> bool {
        matches!(self.anim.state(), ActionState::Angling(_)) && self.fishing.round.click()
    }
    fn fishing_next(&mut self, graph: &'static str) {
        self.anim.request_state(
            ActionState::Angling(graph),
            false,
            &self.anim_index,
            &mut self.world,
        );
        if graph == REEL {
            self.fishing.round.step = Step::Pull;
            self.fishing.round.remaining = 2. + self.world.rng.next_index(4) as f64;
            if self.fishing.round.manual {
                self.say("Hold on...", 1500)
            }
            return;
        }
        self.fishing.round.step = Step::Result;
        if !self.fishing.round.manual && self.fishing.auto > 0. {
            self.fishing.rest.completed();
        }
        let fish = if graph == LAND {
            let i = self.fishing.hooked;
            let (_, min, max, _, _, _) = SPECIES[i];
            let weight = min + self.world.rng.next_index((max - min + 1) as usize) as u32;
            Some((i, weight))
        } else {
            None
        };
        let mut book = self.fishing.book.clone();
        let msg = book.record(fish);
        if !self.fishing.commit(book) {
            self.say("Could not save catch.", 3000);
        } else {
            self.say(&msg, 3200);
        }
    }
    pub(super) fn fishing_tick(&mut self, dt: f64) {
        if !self.fishing.ready {
            return;
        }
        let requested = std::mem::take(&mut self.anim.wants_cast);
        let finished = std::mem::take(&mut self.anim.fishing_done);
        let step = self.fishing.round.step;
        if !self.can_fish() {
            if self.fishing.rest.playing.is_some() {
                self.cancel_fishing_rest();
            }
            if step != Step::Off {
                self.abort_cast()
            }
            return;
        }
        if self.desktop_menu.is_some() && !finished {
            return;
        }
        if self.fishing_rest(dt) {
            return;
        }
        let playing = matches!(self.anim.state(), ActionState::Angling(_));
        let idle = matches!(self.anim.state(), ActionState::Idle);
        if step == Step::Off {
            if !idle || self.anim.bubble_text().is_some() {
                return;
            }
            if self.fishing.once {
                self.fishing.once = false;
                self.cast(false);
            } else if self.fishing.auto > 0. {
                self.fishing.auto = (self.fishing.auto - dt).max(0.);
                self.fishing.cooldown -= dt;
                if self.fishing.cooldown <= 0. && self.fishing.auto > 0. {
                    self.cast(false)
                }
            } else if requested {
                self.cast(false)
            }
            return;
        }
        if !playing {
            if let Step::Closing(next) = step
                && finished
                && idle
            {
                self.fishing_next(next);
            } else {
                self.abort_cast();
                self.fishing.cooldown = 4.;
            }
            return;
        }
        self.fishing.auto = (self.fishing.auto - dt).max(0.);
        if step == Step::Result {
            return;
        }
        if matches!(
            self.anim.active_clip().map(|c| c.phase),
            Some(SegmentPhase::BLoop { .. })
        ) {
            let success = step == Step::Pull
                && !self.fishing.round.manual
                && self.fishing.round.remaining <= dt
                && self.world.rng.next_index(100)
                    < (88 + 5 * self.fishing.book.rod - 5 * (self.fishing.hooked % 10)).min(98);
            if let Some(line) = self.fishing.round.elapse(dt, success) {
                self.fishing.round.remaining = (self.fishing.round.remaining
                    + 0.25 * self.fishing.book.rod as f64
                    - 0.15 * (self.fishing.hooked % 10) as f64)
                    .max(1.5);
                self.say(line, (self.fishing.round.remaining * 1000.) as u32)
            }
            if matches!(self.fishing.round.step, Step::Closing(_)) {
                self.anim.end_fishing_loop()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim::{AdvanceViewport, InteractionController};
    use vpet_core::World;
    fn mock() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        for action in ["Wait", "Reel", "Land", "Miss"] {
            for (suffix, part) in [
                ("A", "A_Start"),
                ("B", "B_Loop"),
                ("C", "C_End"),
                ("", "Single"),
            ] {
                if matches!(action, "Land" | "Miss") != suffix.is_empty() {
                    continue;
                }
                let dir = tmp
                    .path()
                    .join("fisher-local")
                    .join(format!("Fisher{action}{suffix}"));
                fs::create_dir_all(&dir).unwrap();
                fs::write(dir.join("info.lps"),format!("pnganimation#Fisher_{action}:|animat#{part}:|graph#Common:|mode#Nomal:|loop#false:|")).unwrap();
                for n in 0..2 {
                    fs::write(dir.join(format!("_{n}_100.png")), []).unwrap();
                }
            }
        }
        tmp
    }
    #[test]
    fn decode_local_pack_when_configured() {
        let Some(data) = std::env::var_os("VPET_DATA_DIR").map(PathBuf::from) else {
            return;
        };
        if !data.join("fisher-local").is_dir() {
            return;
        }
        let mut idx = AnimationIndex::default();
        assert!(attach(&data, &mut idx), "Invalid local action pack");
        for entry in idx.entries() {
            let clip =
                vpet_render::decode_animation_source(&entry.name, &entry.source, 64).unwrap();
            assert!(!clip.frames.is_empty());
        }
    }
    #[test]
    fn missing_clip_is_atomic() {
        let temp = mock();
        fs::remove_file(temp.path().join("fisher-local/FisherLand/info.lps")).unwrap();
        let mut idx = AnimationIndex::default();
        assert!(!attach(temp.path(), &mut idx));
        assert!(idx.is_empty());
    }
    #[test]
    fn chain_and_interrupt() {
        let temp = mock();
        let mut idx = AnimationIndex::default();
        assert!(attach(temp.path(), &mut idx));
        assert_eq!(idx.len(), 8);
        let mut world = World::new("test", "Test", 134);
        world.pet.mode = ModeType::Happy;
        let mut ctrl = InteractionController::new(200, false);
        let advance = |c: &mut InteractionController, w: &mut World| {
            c.advance(
                200,
                Some(&[100, 100]),
                &mut (0, 0),
                AdvanceViewport {
                    bounds: (1600, 900),
                    sprite_logical: (200, 200),
                    output_name: "test",
                },
                &idx,
                w,
            )
        };
        for graph in [WAIT, REEL] {
            assert!(ctrl.request_state(ActionState::Angling(graph), false, &idx, &mut world));
            assert_eq!(ctrl.active_clip().unwrap().phase, SegmentPhase::AStart);
            for _ in 0..5 {
                advance(&mut ctrl, &mut world);
            }
            assert!(matches!(
                ctrl.active_clip().unwrap().phase,
                SegmentPhase::BLoop {
                    remaining_loops: None
                }
            ));
            ctrl.end_fishing_loop();
            advance(&mut ctrl, &mut world);
            assert_eq!(ctrl.active_clip().unwrap().phase, SegmentPhase::CEnd);
            advance(&mut ctrl, &mut world);
            assert!(std::mem::take(&mut ctrl.fishing_done));
            assert_eq!(ctrl.state(), &ActionState::Idle);
        }
        for graph in [LAND, MISS] {
            assert!(ctrl.request_state(ActionState::Angling(graph), false, &idx, &mut world));
            assert_eq!(
                ctrl.active_clip().unwrap().phase,
                SegmentPhase::Single { looped: false }
            );
            advance(&mut ctrl, &mut world);
            assert_eq!(ctrl.state(), &ActionState::Idle);
        }
        ctrl.request_state(ActionState::Angling(WAIT), false, &idx, &mut world);
        ctrl.on_drag_start(&idx, &mut world);
        assert!(!ctrl.fishing_done);
        assert!(matches!(ctrl.state(), ActionState::Raised { .. }));
    }
    #[test]
    fn economy() {
        let mut b = Journal::default();
        for site in 0..3 {
            assert_eq!(b.site, site);
            assert!(b.weights().iter().all(|&v| v > 0));
            for j in 0..10 {
                let i = site * 10 + j;
                b.record(Some((i, SPECIES[i].2)));
            }
            assert!(b.trade(47));
        }
        assert!(b.trade(56));
        assert!(!b.trade(56));
        assert_eq!(b.best[0], SPECIES[0].2);
        assert!(b.trade(51));
        assert!(!b.trade(51));
        assert_eq!(b.counts, [1; 30]);
        let free = b.weights();
        assert!(b.trade(49));
        assert_eq!(free, b.weights());
        assert!(b.trade(52));
        assert_ne!(free, b.weights());
        assert!(b.trade(53));
        assert_eq!(b.rod, 1);
        assert_eq!(b.bag, [0; 30]);
    }
    #[test]
    fn work_holds_fishing_without_changing_the_session() {
        use vpet_core::{WorkKind, WorkSession, WorkSpec};
        let mut w = World::new("test", "Test", 1);
        w.pet.strength = 80.;
        w.pet.strength_food = 80.;
        w.pet.strength_drink = 80.;
        for kind in [WorkKind::Work, WorkKind::Study, WorkKind::Play] {
            w.active_work = Some(WorkSession::new(WorkSpec {
                name: "Test".into(),
                graph: "test".into(),
                kind,
                time_mins: 5,
                money_base: 1.,
                strength_food: 0.,
                strength_drink: 0.,
                feeling: 0.,
                finish_bonus: 0.,
            }));
            assert_eq!(hold_reason(&w, true), Some(kind.as_str()));
            assert_eq!(w.active_work.as_ref().unwrap().remaining_secs, 300.);
            w.active_work = None;
            assert_eq!(hold_reason(&w, true), None);
        }
        w.pet.sleeping = true;
        assert_eq!(hold_reason(&w, true), Some("Sleeping"));
        w.pet.sleeping = false;
        w.pet.strength = 10.;
        assert_eq!(hold_reason(&w, true), Some("Low stamina"));
    }
    #[test]
    fn rest_cadence_and_ownership() {
        for seed in 0..60 {
            assert!((3..=5).contains(&Rest::interval(false, seed)));
            assert!((1..=2).contains(&Rest::interval(true, seed)));
        }
        let mut r = Rest {
            left: 3,
            ..Rest::default()
        };
        r.completed();
        r.completed();
        assert!(!r.due);
        r.completed();
        assert!(r.due);
        r.playing = Some("aside".into());
        assert!(r.owns(&ActionState::IdleFidget {
            name: Some("aside".into())
        }));
        assert!(!r.owns(&ActionState::IdleFidget {
            name: Some("other".into())
        }));
        assert!(!r.owns(&ActionState::Working {
            graph: "work".into()
        }));
        assert!(!r.owns(&ActionState::Idle));
    }
    #[test]
    fn manual_cues() {
        let mut r = Round {
            manual: true,
            step: Step::Wait,
            remaining: 1.,
        };
        assert!(r.elapse(1., false).is_some());
        assert!(r.click());
        assert_eq!(r.step, Step::Closing(REEL));
        r.step = Step::Pull;
        assert!(r.elapse(4., false).is_some());
        assert!(r.click());
        assert_eq!(r.step, Step::Closing(LAND));
        r.step = Step::Wait;
        assert!(r.click());
        assert_eq!(r.step, Step::Closing(MISS));
        r.step = Step::Bite;
        r.elapse(4., false);
        assert_eq!(r.step, Step::Closing(MISS));
    }
    #[test]
    fn auto_results() {
        for success in [true, false] {
            let mut r = Round {
                step: Step::Pull,
                ..Round::default()
            };
            assert!(!r.click());
            r.elapse(1., success);
            assert_eq!(r.step, Step::Closing(if success { LAND } else { MISS }));
        }
    }
    #[test]
    fn journal_separate_and_protected() {
        let temp = tempfile::tempdir().unwrap();
        let open = |user| Angler::open(temp.path(), user, true);
        let mut a = open("p1");
        a.book.record(Some((3, 200)));
        a.book.record(Some((3, 180)));
        a.book.record(None);
        a.book.save(&a.path).unwrap();
        assert_eq!(open("p1").book.best[3], 200);
        assert_eq!(open("p1").book.misses, 1);
        assert_eq!(open("p2").book, Journal::default());
        fs::write(&a.path, "broken").unwrap();
        assert!(open("p1").blocked);
    }
}
