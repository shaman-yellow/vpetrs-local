//! An opt-in windowsill garden. Wall time ripens one crop per bed.
//! The existing simulation loop handles tending only while the pet is free.
use super::{RuntimeState, unix_now};
use crate::anim::ActionState;
use serde::{Deserialize, Serialize};
use std::{fs, io::{self, Write}, path::PathBuf};
use vpet_core::ModeType;
use vpet_render::MenuEntry as Row;

pub(super) const MENU: u32 = 19;
pub(super) const FIRST: u32 = 40;
const HARVEST: u32 = 43;
const AUTO: u32 = 44;
const SELL: u32 = 45;
const UPGRADE: u32 = 46;
const COOK: u32 = 47;
const JUICE: u32 = COOK + 2;
const WATER: u32 = 50;
const QUIET: u32 = 51;
pub(super) const LAST: u32 = QUIET;

const CROPS: [&str; 3] = ["Wheat", "Tomato", "Berries"];
const SECONDS: [i64; 3] = [60, 180, 300];
const DISH: [(&str, &str, [u32; 3]); 3] = [
    ("Bread", "面包", [2, 0, 0]),
    ("Tomato Pasta", "番茄意面", [1, 2, 0]),
    ("Fruit Juice", "果汁", [0, 0, 2]),
];

#[derive(Clone, Default, Serialize, Deserialize)]
struct Plot {
    crop: usize,
    ready: i64,
    watered: bool,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Beds {
    plots: [Option<Plot>; 3],
    stock: [u32; 3],
    coins: u32,
    improved: bool,
    auto: bool,
    quiet: bool,
    discovered: [bool; 3],
}

impl Beds {
    fn plant(&mut self, i: usize, now: i64) -> bool {
        let Some(slot) = self.plots.iter_mut().find(|p| p.is_none()) else {
            return false;
        };
        *slot = Some(Plot { crop: i, ready: now.saturating_add(SECONDS[i]), watered: false });
        true
    }

    fn water(&mut self, now: i64) -> usize {
        let mut count = 0;
        for p in self.plots.iter_mut().flatten() {
            if !p.watered && p.ready.saturating_sub(now) >= 5 {
                p.ready -= p.ready.saturating_sub(now) / 5;
                p.watered = true;
                count += 1;
            }
        }
        count
    }

    fn harvest(&mut self, now: i64, tending: bool) -> u32 {
        let mut total = 0;
        let amount = if self.improved { 3 } else { 2 };
        for slot in &mut self.plots {
            let Some(p) = slot else { continue };
            let i = p.crop;
            if now < p.ready.saturating_add(if tending { 45 } else { 0 })
                || self.stock[i] > 9999 - amount
            {
                continue;
            }
            self.discovered[i] = true;
            self.stock[i] += amount;
            total += amount;
            if tending {
                p.watered = false;
                p.ready = now.saturating_add(SECONDS[i]);
            } else {
                *slot = None;
            }
        }
        total
    }

    fn sale(&self) -> u32 {
        self.stock.iter().zip([1, 3, 5]).map(|(n, price)| n.saturating_sub(2) * price).sum()
    }

    fn spend(&mut self, cost: [u32; 3]) -> bool {
        if self.stock.iter().zip(cost).any(|(&n, c)| n < c) {
            return false;
        }
        for (n, c) in self.stock.iter_mut().zip(cost) {
            *n -= c;
        }
        true
    }
}

pub(super) struct Garden {
    path: PathBuf,
    beds: Beds,
    blocked: bool,
    elapsed: f64,
    next_action: i64,
    note: String,
}

impl Garden {
    pub(super) fn load(path: PathBuf) -> Self {
        let result = match fs::read(&path) {
            Ok(buf) => serde_json::from_slice::<Beds>(&buf).ok().filter(|b| {
                b.plots.iter().flatten().all(|p| p.crop < 3)
                    && b.stock.iter().all(|&n| n <= 9999)
            }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Some(Beds::default()),
            _ => None,
        };
        Self {
            path,
            blocked: result.is_none(),
            beds: result.unwrap_or_default(),
            elapsed: 0.0,
            next_action: unix_now().saturating_add(15),
            note: "Free seeds. Water once per planting.".into(),
        }
    }

    fn persist(&self, beds: &Beds) -> io::Result<()> {
        let dir = self.path.parent().ok_or_else(|| io::Error::other("Missing garden directory"))?;
        fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(&serde_json::to_vec(beds).map_err(io::Error::other)?)?;
        tmp.as_file().sync_all()?;
        tmp.persist(&self.path).map_err(|e| e.error)?;
        Ok(())
    }

    fn commit(&mut self, beds: Beds, note: String) -> bool {
        if self.blocked {
            return false;
        }
        if let Err(err) = self.persist(&beds) {
            tracing::warn!("Garden save failed: {err}");
            self.blocked = true;
            return false;
        }
        self.beds = beds;
        self.note = note;
        true
    }

    pub(super) fn summary(&self) -> String {
        if self.blocked {
            return "Save error".into();
        }
        let now = unix_now();
        let mut times = self.beds.plots.iter().flatten().map(|p| p.ready);
        match times.next().map(|t| times.fold(t, i64::min)) {
            None => "Plant".into(),
            Some(t) if t <= now => "Ready!".into(),
            Some(t) => format!("{}s", t.saturating_sub(now)),
        }
    }
}

impl RuntimeState {
    fn dish_id(&self, i: usize) -> Option<String> {
        let (en, zh, _) = DISH[i];
        self.content.foods.all().into_iter()
            .find(|f| f.name.eq_ignore_ascii_case(en) || f.name == zh)
            .map(|f| f.name.clone())
    }

    pub(super) fn farm_entries(&self) -> Vec<Row> {
        if self.farm.blocked {
            return vec![Row::header("Farm unavailable"), Row::info("Check data/garden-v1.json and restart.")];
        }
        let b = &self.farm.beds;
        let now = unix_now();
        let known = b.discovered.iter().filter(|x| **x).count();
        let mut rows = vec![Row::header(format!("Garden   Found {known}/3")).subtext(format!("{} farm coins", b.coins))];
        for (i, slot) in b.plots.iter().enumerate() {
            let text = match slot {
                None => "Empty".into(),
                Some(p) if p.ready <= now => format!("{}  Ready!", CROPS[p.crop]),
                Some(p) => format!("{} {} {}s", CROPS[p.crop],
                    if p.watered { "wet" } else { "dry" }, p.ready.saturating_sub(now)),
            };
            rows.push(Row::info(format!("Bed {}", i + 1)).subtext(text));
        }
        let full = b.plots.iter().all(Option::is_some);
        for (i, crop) in CROPS.iter().enumerate() {
            rows.push(Row::item(FIRST + i as u32, format!("Plant {crop}"))
                .subtext(format!("{} min   Stored {}", SECONDS[i] / 60, b.stock[i])).disabled(full));
        }
        rows.push(Row::item(WATER, "Water dry beds").subtext("-20% time")
            .disabled(!b.plots.iter().flatten().any(|p| !p.watered && p.ready.saturating_sub(now) >= 5)));
        rows.push(Row::item(HARVEST, "Harvest ripe crops")
            .disabled(!b.plots.iter().flatten().any(|p| p.ready <= now)));
        rows.push(Row::toggle(AUTO, "Auto garden", b.auto).subtext("Plant, water, pick"));
        rows.push(Row::toggle(QUIET, "Mute garden chatter", b.quiet));
        rows.push(Row::separator());
        let sale = b.sale();
        rows.push(Row::item(SELL, "Sell surplus").subtext(format!("Keep 2 each   +{sale}")).disabled(sale == 0));
        rows.push(Row::item(UPGRADE, "Compost (+1 yield)")
            .subtext(if b.improved { "Owned" } else { "20 coins" })
            .disabled(b.improved || b.coins < 20));
        rows.push(Row::header("Kitchen to backpack"));
        for (i, &(name, _, cost)) in DISH.iter().enumerate() {
            let recipe = cost.iter().zip(CROPS).filter(|(n, _)| **n > 0)
                .map(|(n, crop)| format!("{n} {crop}")).collect::<Vec<_>>().join(" + ");
            let enough = b.stock.iter().zip(cost).all(|(&n, c)| n >= c);
            let label = match self.dish_id(i) {
                None => "Missing food",
                Some(id) if self.world.inventory.count(&id) >= 9999 => "Stack full",
                _ => "",
            };
            rows.push(Row::item(COOK + i as u32, name)
                .subtext(if label.is_empty() { recipe } else { label.into() })
                .disabled(!label.is_empty() || !enough));
        }
        rows.push(Row::info(self.farm.note.clone()));
        rows
    }

    pub(super) fn farm_action(&mut self, id: u32) {
        if self.farm.blocked { return; }
        let mut b = self.farm.beds.clone();
        let now = unix_now();
        let note = match id {
            FIRST..=42 => {
                let i = (id - FIRST) as usize;
                if !b.plant(i, now) { return; }
                format!("Planted {}.", CROPS[i])
            }
            QUIET => {
                b.quiet = !b.quiet;
                "Garden chatter updated.".into()
            }
            WATER => {
                let count = b.water(now);
                if count == 0 { return; }
                format!("Watered {count} beds.")
            }
            HARVEST => {
                let n = b.harvest(now, false);
                if n == 0 {
                    self.farm.note = "Nothing picked. Check storage.".into();
                    return;
                }
                format!("Picked {n}. Choose new seeds.")
            }
            AUTO => {
                b.auto = !b.auto;
                if b.auto {
                    self.farm.next_action = now.saturating_add(15);
                    "I'll tend all beds when idle.".into()
                } else {
                    "Manual harvest.".into()
                }
            }
            SELL if b.sale() > 0 => {
                let value = b.sale();
                b.coins = b.coins.saturating_add(value);
                b.stock = b.stock.map(|n| n.min(2));
                format!("Earned {value} farm coins.")
            }
            UPGRADE if !b.improved && b.coins >= 20 => {
                b.coins -= 20;
                b.improved = true;
                "Each bed now yields 3.".into()
            }
            COOK..=JUICE => {
                let i = (id - COOK) as usize;
                let Some(name) = self.dish_id(i) else { return };
                if self.world.inventory.count(&name) >= 9999 || !b.spend(DISH[i].2) {
                    return;
                }
                let old = self.farm.beds.clone();
                if self.farm.commit(b, format!("{} added to backpack.", DISH[i].0)) {
                    self.world.inventory.add(&name, 1);
                    if let Err(err) = self.save_store.save_world(&self.world) {
                        tracing::warn!("Kitchen save failed: {err}");
                        self.world.inventory.consume(&name, 1);
                        self.farm.commit(old, "Save failed. Cooking cancelled.".into());
                    }
                    self.sync_tray();
                }
                return;
            }
            _ => return,
        };
        self.farm.commit(b, note);
    }

    pub(super) fn farm_tick(&mut self, dt: f64) {
        if self.farm.blocked || (!self.farm.beds.auto && self.desktop_menu.is_none()) {
            return;
        }
        self.farm.elapsed += dt;
        if self.farm.elapsed < 1.0 { return; }
        self.farm.elapsed = 0.0;
        if let Some(menu) = &self.desktop_menu {
            if menu.active_submenu == Some(MENU) {
                self.redraw_menu(menu.hovered_item_id.unwrap_or(0));
            }
            return;
        }
        if !self.farm.beds.auto || !self.shell.visible() || self.shell.is_dragging()
            || self.world.active_work.is_some() || self.world.trip.is_some()
            || self.world.focus.is_some() || self.world.planner.running
            || self.world.pet.sleeping || self.world.pet.mode == ModeType::Ill
            || self.anim.bubble_text().is_some() || !matches!(self.anim.state(), ActionState::Idle)
        {
            return;
        }
        let now = unix_now();
        if now < self.farm.next_action { return; }
        let mut b = self.farm.beds.clone();
        let n = b.harvest(now, true);
        let line = if n > 0 {
            format!("Picked {n} and sowed fresh seeds!")
        } else if b.plots.iter().any(Option::is_none) {
            // Prefer missing crops, then the smallest pantry stack.
            let mut priority = b.stock;
            for p in b.plots.iter().flatten() {
                priority[p.crop] += 10000;
            }
            let mut planted = 0;
            while let Some(i) = (0..3).min_by_key(|&i| priority[i]) {
                if !b.plant(i, now) { break; }
                priority[i] += 10000;
                planted += 1;
            }
            format!("I planted {planted} empty beds!")
        } else if b.water(now) > 0 {
            "A little water for my plants!".to_owned()
        } else {
            return;
        };
        if self.farm.commit(b, line.clone()) {
            self.farm.next_action = now.saturating_add(45);
            self.anim.request_state(
                ActionState::IdleFidget { name: Some("squat".to_owned()) },
                false, &self.anim_index, &mut self.world,
            );
            if !self.farm.beds.quiet {
                self.say(&line, 3500);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn water_once() {
        let mut b = Beds::default();
        b.plant(0, 0);
        assert_eq!(b.water(10), 1);
        assert_eq!(b.water(11), 0);
        assert_eq!(b.harvest(49, false), 0);
        assert_eq!(b.harvest(50, false), 2);
        assert_eq!(b.discovered, [true, false, false]);
    }

    #[test]
    fn manual_harvest() {
        let mut b = Beds::default();
        for i in 0..3 { assert!(b.plant(i, 0)); }
        assert!(!b.plant(0, 1));
        assert_eq!(b.harvest(59, false), 0);
        assert_eq!(b.harvest(60, false), 2);
        assert_eq!(b.harvest(60, false), 0);
        assert_eq!(b.stock, [2, 0, 0]);
        assert!(b.plant(2, 61));
    }

    #[test]
    fn one_batch_and_grace() {
        let mut b = Beds::default();
        b.plant(1, 0);
        assert_eq!(b.harvest(224, true), 0);
        assert_eq!(b.harvest(225, true), 2);
        assert_eq!(b.harvest(90000, true), 2);
        assert_eq!(b.harvest(90000, true), 0);
        assert_eq!(b.stock, [0, 4, 0]);
    }

    #[test]
    fn reserves_and_recipes() {
        let mut b = Beds { stock: [4, 1, 6], ..Beds::default() };
        assert_eq!(b.sale(), 22);
        assert!(!b.spend(DISH[1].2));
        assert!(b.spend(DISH[0].2));
        assert_eq!(b.stock, [2, 1, 6]);
    }

    #[test]
    fn save_roundtrip_and_invalid_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("garden-v1.json");
        let mut g = Garden::load(path.clone());
        let mut b = Beds::default();
        b.plant(0, 30);
        assert!(g.commit(b, String::new()));
        assert_eq!(Garden::load(path.clone()).beds.plots[0].as_ref().unwrap().ready, 90);
        fs::write(&path, b"broken").unwrap();
        assert!(!Garden::load(path.clone()).commit(Beds::default(), String::new()));
        assert_eq!(fs::read(path).unwrap(), b"broken");
    }
}
