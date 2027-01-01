//! Who waits for whom at one device.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use nocturne_drivers::camera::Kind;
use nocturne_drivers::web::Make;
use nocturne_drivers::web::spec::Pace;
use parking_lot::Mutex;
use serde_json::json;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::Instant;

use super::Lane;
use super::http::Kept;
use crate::app::App;
use crate::error::{AppError, AppResult};
use crate::model::Device;

/// A connection nobody used for so long is closed: a camera has few, and the
/// next one to want it is the recorder.
const IDLE: Duration = Duration::from_secs(5);

/// The lanes of every device that was asked something.
#[derive(Default)]
pub(crate) struct Lanes(Mutex<HashMap<String, Arc<OfDevice>>>);

/// How wide the lanes of one device are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Width {
    questions: usize,
    gap: Duration,
    streams: usize,
}

impl Width {
    fn of(make: Option<&Make>) -> Width {
        let pace = make.map_or_else(Pace::default, |make| make.api.pace);
        let most = make.and_then(|make| make.limits.streams).unwrap_or(1) as usize;
        // A camera films for a recorder, and the last stream is the one that
        // recorder needs when it connects again. A recorder has nobody behind
        // it who would need one.
        let kept = usize::from(make.is_none_or(|make| make.kind != Kind::Recorder));
        Width {
            questions: pace.at_once.max(1) as usize,
            gap: Duration::from_millis(u64::from(pace.gap_ms)),
            streams: most.saturating_sub(kept).max(1),
        }
    }
}

struct OfDevice {
    width: Width,
    questions: Arc<Semaphore>,
    streams: Arc<Semaphore>,
    events: Arc<Semaphore>,
    /// When the next question may begin.
    next: Mutex<Instant>,
    /// Connections that were asked something and stay open for a moment.
    kept: Mutex<Vec<Kept>>,
}

/// Somebody's place in a lane, until it is dropped.
pub(crate) struct Turn {
    of: Arc<OfDevice>,
    lane: Lane,
    _place: OwnedSemaphorePermit,
}

impl Drop for Turn {
    fn drop(&mut self) {
        if self.lane == Lane::Question {
            // The pause is between the end of one and the start of the next.
            let mut next = self.of.next.lock();
            *next = (*next).max(Instant::now() + self.of.width.gap);
        }
    }
}

impl Lanes {
    fn of(&self, device: &Device, make: Option<&Make>) -> Arc<OfDevice> {
        let width = Width::of(make);
        let mut all = self.0.lock();
        // A device that got another type has other limits. Whoever holds a
        // place in the old lanes keeps it until they are done.
        if let Some(lanes) = all.get(&device.id).filter(|lanes| lanes.width == width) {
            return lanes.clone();
        }
        let lanes = Arc::new(OfDevice {
            width,
            questions: Arc::new(Semaphore::new(width.questions)),
            streams: Arc::new(Semaphore::new(width.streams)),
            events: Arc::new(Semaphore::new(1)),
            next: Mutex::new(Instant::now()),
            kept: Mutex::default(),
        });
        all.insert(device.id.clone(), lanes.clone());
        lanes
    }

    /// Waits for the turn of a question; a stream has room or has none, and
    /// whoever wants a stop goes ahead.
    pub async fn enter(
        &self,
        device: &Device,
        make: Option<&Make>,
        lane: Lane,
    ) -> AppResult<Option<Turn>> {
        let of = self.of(device, make);
        let full = |what: String| {
            Err(AppError::conflict(what)
                .with_details(json!({"reason": "full", "device_id": device.id})))
        };
        let place = match lane {
            Lane::Now => return Ok(None),
            Lane::Question => {
                let Ok(place) = of.questions.clone().acquire_owned().await else {
                    return full(format!("`{}` takes no more questions", device.name));
                };
                let start = {
                    let mut next = of.next.lock();
                    let start = (*next).max(Instant::now());
                    *next = start + of.width.gap;
                    start
                };
                tokio::time::sleep_until(start).await;
                place
            }
            Lane::Stream => match of.streams.clone().try_acquire_owned() {
                Ok(place) => place,
                Err(_) => {
                    return full(format!(
                        "{} streams of `{}` are open here, and it serves no more to Nocturne",
                        of.width.streams, device.name
                    ));
                }
            },
            Lane::Events => match of.events.clone().try_acquire_owned() {
                Ok(place) => place,
                Err(_) => {
                    return full(format!("the events of `{}` are listened to", device.name));
                }
            },
        };
        Ok(Some(Turn {
            of,
            lane,
            _place: place,
        }))
    }

    /// A connection that fits, where one is open and still good.
    pub fn take(
        &self,
        device: &Device,
        make: Option<&Make>,
        fits: impl Fn(&Kept) -> bool,
    ) -> Option<Kept> {
        let of = self.of(device, make);
        let mut kept = of.kept.lock();
        kept.retain(|one| one.since.elapsed() < IDLE);
        let at = kept.iter().position(fits)?;
        Some(kept.swap_remove(at))
    }

    /// Leaves a connection open for the next question.
    pub fn keep(&self, app: &App, device: &Device, make: Option<&Make>, connection: Kept) {
        let of = self.of(device, make);
        {
            let mut kept = of.kept.lock();
            kept.retain(|one| one.since.elapsed() < IDLE);
            if kept.len() >= of.width.questions {
                return;
            }
            kept.push(connection);
        }
        let of = Arc::downgrade(&of);
        app.spawn("idle connection", async move {
            tokio::time::sleep(IDLE).await;
            if let Some(of) = of.upgrade() {
                of.kept.lock().retain(|one| one.since.elapsed() < IDLE);
            }
        });
    }

    /// Closes what is open and idle: the device is gone, or it is another one.
    pub fn forget(&self, device_id: &str) {
        self.0.lock().remove(device_id);
    }
}
