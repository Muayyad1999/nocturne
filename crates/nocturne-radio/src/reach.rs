//! How the ends of links are reached, as the change engine answers it.
//!
//! This feature never works a reach out for itself and never guesses one: a
//! build without `changes.reach`, or one where it fails, leaves the reach
//! `unknown` and says why.

use std::collections::HashMap;
use std::time::Duration;

use nocturne_app::App;
use nocturne_app::util::now_ms;
use tokio::sync::Mutex;
use tokio::time::Instant;

use crate::air::Spot;
use crate::calls::{self, Gap};
use crate::model::{Reach, ReachValue};

/// How long the list goes by an answer. Every answer is a walk through the
/// stored tables of all devices on the way, the list asks for two a row, and
/// an open screen asks for the list twice a minute. The page of one link
/// always asks anew.
const GOOD_FOR: Duration = Duration::from_secs(60);

/// The answers of the last minute.
#[derive(Default)]
pub struct Reaches {
    known: Mutex<HashMap<Spot, (Instant, ReachValue)>>,
}

impl Reaches {
    /// How the ends of a page of links are reached, in the order asked. The
    /// sentences say what could not be found out.
    pub async fn of(
        &self,
        app: &App,
        spots: &[Option<(Spot, String)>],
    ) -> (Vec<ReachValue>, Vec<String>) {
        let mut asking = Asking::default();
        let mut values = Vec::with_capacity(spots.len());
        for spot in spots {
            let Some((spot, name)) = spot else {
                values.push(ReachValue::Unknown);
                continue;
            };
            let known = self.known.lock().await.get(spot).copied();
            let value = match known {
                Some((at, value)) if at.elapsed() < GOOD_FOR => value,
                _ => match asking.reach(app, spot).await {
                    Ok(reach) => {
                        self.keep(spot, reach.reach).await;
                        reach.reach
                    }
                    Err(gap) => {
                        asking.missed(name, &gap);
                        ReachValue::Unknown
                    }
                },
            };
            values.push(value);
        }
        (values, asking.sentences())
    }

    pub async fn keep(&self, spot: &Spot, value: ReachValue) {
        let mut known = self.known.lock().await;
        known.retain(|_, (at, _)| at.elapsed() < GOOD_FOR);
        known.insert(spot.clone(), (Instant::now(), value));
    }
}

/// The questions behind one answer. Once the change engine turns out to be
/// missing, or to be stuck, it is not asked again: a page of a hundred links
/// would otherwise wait for it two hundred times.
#[derive(Default)]
pub struct Asking {
    silent: Option<Gap>,
    /// The devices it gave no answer about, and why.
    missed: Vec<(String, String)>,
}

impl Asking {
    pub async fn reach(&mut self, app: &App, spot: &Spot) -> Result<Reach, Gap> {
        if let Some(gap) = &self.silent {
            return Err(gap.clone());
        }
        let answer = calls::reach(app, &spot.device_id, &spot.interface).await;
        if let Err(gap) = &answer
            && (gap.is_absent() || gap.is_stuck())
        {
            self.silent = Some(gap.clone());
        }
        answer
    }

    fn missed(&mut self, name: &str, gap: &Gap) {
        self.missed.push((name.to_string(), gap.sentence()));
    }

    fn sentences(self) -> Vec<String> {
        if let Some(gap) = &self.silent {
            return vec![format!(
                "how the devices are reached is not known: {}",
                gap.sentence()
            )];
        }
        match self.missed.as_slice() {
            [] => Vec::new(),
            [(name, why)] => vec![format!("how {name} is reached is not known: {why}")],
            [(name, why), rest @ ..] => vec![format!(
                "how {name} and {} more are reached is not known: {why}",
                rest.len()
            )],
        }
    }
}

/// A reach nobody could tell, and why.
pub fn unknown(why: String) -> Reach {
    Reach {
        reach: ReachValue::Unknown,
        via: None,
        evidence: Vec::new(),
        not_seen: vec![why],
        last_test: None,
        as_of: now_ms(),
    }
}
