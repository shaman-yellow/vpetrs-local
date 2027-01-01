//! When the pet does something on its own, following `Main.EventTimer_Elapsed` and
//! `MainDisplay` of the original.

use serde::{Deserialize, Serialize};

/// Milliseconds between two looks at an idle pet (`LogicInterval`).
pub const IDLE_PERIOD_MS: u32 = 15_000;

/// How eager the pet is: the original's `InteractionCycle` slider (default 200).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Liveliness {
    #[default]
    Calm,
    Normal,
    Lively,
}

impl Liveliness {
    #[must_use]
    pub const fn interaction_cycle(self) -> u32 {
        match self {
            Self::Calm => 200,
            Self::Normal => 90,
            Self::Lively => 30,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Calm => "Calm (like VPet)",
            Self::Normal => "Normal",
            Self::Lively => "Lively",
        }
    }

    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Calm => Self::Normal,
            Self::Normal => Self::Lively,
            Self::Lively => Self::Calm,
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "lively" => Self::Lively,
            "normal" => Self::Normal,
            _ => Self::Calm,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdleChoice {
    Play,
    Stay,
    Move,
    Fidget,
    Pose,
    Nap,
    Talk,
}

/// `idle_loops` is how often the standing animation has repeated since the pet last did
/// something (`CountNomal`): the longer it stands around, the likelier it acts. At `night`
/// it also dozes off more often.
#[must_use]
pub fn idle_choice(roll: u64, liveliness: Liveliness, idle_loops: u32, night: bool) -> IdleChoice {
    idle_choice_with_play(roll, liveliness, idle_loops, night, 0)
}

/// Only divert Stay outcomes. The quotient uses the same roll without reusing its remainder.
#[must_use]
pub fn idle_choice_with_play(roll: u64, liveliness: Liveliness, idle_loops: u32,
    night: bool, play_percent: u64) -> IdleChoice {
    let span = liveliness
        .interaction_cycle()
        .saturating_sub(idle_loops)
        .max(20);
    match roll % u64::from(span) {
        0..=2 => IdleChoice::Move,
        3..=5 => IdleChoice::Fidget,
        6 => IdleChoice::Pose,
        7 => IdleChoice::Nap,
        8..=10 => IdleChoice::Talk,
        11..=16 if night => IdleChoice::Nap,
        _ if (roll / u64::from(span)) % 100 < play_percent => IdleChoice::Play,
        _ => IdleChoice::Stay,
    }
}

/// How many loops an animation is meant to last (`duration` in the pet's settings).
#[must_use]
pub fn loop_duration(name: &str) -> u32 {
    match name.to_ascii_lowercase().as_str() {
        "squat" | "boring" | "sleep" => 20,
        _ => 10,
    }
}

/// Whether an animation that has looped `loops` times ends now (`Rnd.Next(++looptimes) > d`).
#[must_use]
pub fn loops_done(roll: u64, loops: u32, duration: u32) -> bool {
    roll % u64::from(loops.max(1)) > u64::from(duration)
}

/// Night hours, when the pet is sleepy.
#[must_use]
pub const fn is_night(hour: u32) -> bool {
    hour >= 23 || hour < 6
}

/// A greeting that fits the hour.
#[must_use]
pub const fn greeting(hour: u32) -> &'static str {
    match hour {
        6..=10 => "Good morning!",
        11..=14 => "Hi! Have you had lunch?",
        15..=17 => "Good afternoon!",
        18..=22 => "Good evening!",
        _ => "Still up? It's late...",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pet_that_just_did_something_mostly_stays_put() {
        let acted = (0..200)
            .filter(|r| idle_choice(*r, Liveliness::Calm, 0, false) != IdleChoice::Stay)
            .count();
        assert_eq!(acted, 11);
        // After standing around for long, the same slots share only 20 rolls.
        assert_eq!(
            idle_choice(27, Liveliness::Calm, 500, false),
            IdleChoice::Nap
        );
        assert_eq!(
            idle_choice(12, Liveliness::Calm, 0, false),
            IdleChoice::Stay
        );
        assert_eq!(idle_choice(12, Liveliness::Calm, 0, true), IdleChoice::Nap);
    }

    #[test]
    fn leisure_preserves_existing_actions() {
        for night in [false, true] {
            for live in [Liveliness::Calm, Liveliness::Normal, Liveliness::Lively] {
                for loops in [0, 500] {
                    for r in 0..20000_u64 {
                        let base = idle_choice(r, live, loops, night);
                        assert_eq!(idle_choice_with_play(r, live, loops, night, 0), base);
                        let expected = if base == IdleChoice::Stay { IdleChoice::Play } else { base };
                        assert_eq!(idle_choice_with_play(r, live, loops, night, 100), expected);
                    }
                }
            }
        }
        let n = (0..20000_u64).filter(|&r|
            idle_choice_with_play(r, Liveliness::Calm, 0, false, 40) == IdleChoice::Play).count();
        assert_eq!(n, 7560);
    }

    #[test]
    fn loops_end_only_past_their_duration() {
        for roll in 0..100 {
            assert!(!loops_done(roll, 5, 10));
        }
        assert!(loops_done(30, 31, 10));
    }
}
