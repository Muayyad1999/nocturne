//! Everything there is to answer from, in memory.
//!
//! Two halves. The one with the **records** changes under the door's lock,
//! after the commit and before the answer, so whoever wrote something finds it
//! there. The one with the **readings** is what others say (the inventory, the
//! monitor, the last collections, the map); it follows them, and has no way to
//! write a record.
//!
//! [`now`] is both as they are at this moment. Whoever holds one goes on
//! reading it unchanged while the next is made.

mod draft;
mod listen;
mod load;
mod readings;
mod records;
mod shards;
mod state;
mod view;

use std::sync::Arc;

use nocturne_app::{App, AppBuilder, AppError, AppResult, Event};
use parking_lot::{Mutex, RwLock};
use tokio::sync::broadcast;

pub use draft::{Change, Draft, Mark};
pub use readings::{Readings, Seen};
pub use records::{Entry, Given, NameOf, Records, Register, slot_of, whom_it_names};
pub use state::{State, States, Word};
pub use view::{Patience, View};

/// Both halves, as they were at one moment.
#[derive(Clone)]
pub struct Picture {
    pub records: Arc<Records>,
    pub readings: Arc<Readings>,
    patience: Arc<Patience>,
}

impl Picture {
    /// To ask it: names, places, states. A
    /// [`nocturne_cabling::ident::Names`].
    pub fn view(&self) -> View<'_> {
        View {
            records: &self.records,
            readings: &self.readings,
            patience: &self.patience,
        }
    }
}

/// The two halves as they are, for everybody.
#[derive(Default)]
pub struct Pictures {
    records: RwLock<Arc<Records>>,
    readings: RwLock<Arc<Readings>>,
    /// What this half of the application has heard from the others, not yet
    /// looked at. Taken in the order they stand here.
    events: Mutex<Option<broadcast::Receiver<Event>>>,
    heard: Mutex<listen::Heard>,
    /// The records could not be read when the application started. Held while
    /// they are read after all, so that it is done once.
    unread: Mutex<bool>,
}

impl Pictures {
    /// Put the next records in the place of these. The door does, and nobody
    /// else.
    pub(crate) fn replace(&self, records: Records) {
        *self.records.write() = Arc::new(records);
    }
}

/// Everything as it is at this moment: what the last step wrote, and the
/// inventory as it stands.
pub fn now(app: &App) -> AppResult<Picture> {
    let pictures = app.state::<Pictures>();
    read_after_all(app, &pictures)?;
    listen::catch_up(app, &pictures)?;
    let records = pictures.records.read().clone();
    let readings = pictures.readings.read().clone();
    Ok(Picture {
        records,
        readings,
        patience: Arc::default(),
    })
}

/// "Nothing is written" and "it could not be read" are two answers: until the
/// records have been read once, nobody gets the first.
fn read_after_all(app: &App, pictures: &Pictures) -> AppResult<()> {
    let mut unread = pictures.unread.lock();
    if *unread {
        let records = load::records(app.store()).map_err(|err| {
            AppError::internal(format!("The records of places cannot be read: {err}"))
        })?;
        pictures.replace(records);
        *unread = false;
    }
    Ok(())
}

/// Read the records again: somebody else wrote into the tables.
pub(crate) fn reload(app: &App) -> AppResult<()> {
    app.state::<Pictures>().replace(load::records(app.store())?);
    Ok(())
}

pub fn init(builder: &mut AppBuilder) {
    builder.state(Pictures::default());
    builder.on_start(|app| {
        let pictures = app.state::<Pictures>();
        // Listening first: what happens while the inventory is being read is
        // then read once more, and not missed.
        *pictures.events.lock() = Some(app.subscribe());
        match load::records(app.store()) {
            Ok(records) => pictures.replace(records),
            Err(err) => {
                tracing::error!("the records of places cannot be read: {err}");
                *pictures.unread.lock() = true;
            }
        }
        match Readings::all(app) {
            Ok(readings) => *pictures.readings.write() = Arc::new(readings),
            Err(err) => {
                tracing::error!("the inventory cannot be read for places: {err}");
                pictures.heard.lock().read_all_again();
            }
        }
        app.spawn("places.picture", listen::follow(app.clone()));
    });
}
