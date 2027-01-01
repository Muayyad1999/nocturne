//! The tray icon: keeping Nocturne running with its window closed, and the
//! sign that alerts need attention.
//!
//! `general.keep_running_in_tray` is the engine's setting — the core
//! declares it and the Settings screen offers it — and what it changes is
//! the shell's: whether closing the window quits, or only hides it while the
//! engine goes on monitoring, receiving logs and running schedules. Hidden,
//! the window is still where alerts come from as notifications (a click on
//! one brings it back, on Windows as long as it is on the screen), and a
//! tray icon with Show and Quit is what is left of Nocturne on the screen.
//! Starting it again brings the window back too: that is the way back on a
//! desktop that shows no tray icons.
//!
//! The shell learns the setting the way any client does, through the one
//! door: `settings.get` once, then every `settings.changed`.
//!
//! While alerts are firing on a screen channel that is switched on, the tray
//! icon carries a mark and says how many, and so does the taskbar button or
//! the Dock icon where the system has a place for it
//! (`docs/dev/spec-local-alerts.md`, "Tray and badge"). The number is the
//! engine's own, from `alerts.summary`: counting events here would drift from
//! what Monitoring lists the first time one was missed.

use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use nocturne_suite::{App, AppError, Event};
use parking_lot::Mutex;
use serde_json::{Value, json};
use tauri::image::Image;
use tauri::menu::{Menu, MenuEvent, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, WebviewWindow, Wry};
use tokio::sync::broadcast::error::RecvError;
use tokio::time::Instant;

use crate::notify::need_attention;
use crate::rpc;

/// The settings section and key, as the core declares them.
pub const SECTION: &str = "general";
pub const KEY: &str = "keep_running_in_tray";

/// What closing the window does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closing {
    Quit,
    HideToTray,
}

/// The setting, as last heard from the engine.
#[derive(Debug, Default)]
pub struct KeepRunning(AtomicBool);

impl KeepRunning {
    pub fn is_on(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    pub fn closing(&self) -> Closing {
        if self.is_on() {
            Closing::HideToTray
        } else {
            Closing::Quit
        }
    }

    /// Whether this changed it.
    fn set(&self, on: bool) -> bool {
        self.0.swap(on, Ordering::SeqCst) != on
    }
}

/// The setting in a `settings.get` answer, or in the `value` of a
/// `settings.changed` event, which is the whole section.
fn from_section(section: &Value) -> Option<bool> {
    section.get(KEY)?.as_bool()
}

/// Read the setting, then follow it until the engine stops. `apply` is
/// called whenever it changes — first when a stored "on" is read at the
/// start — so the tray icon comes and goes with it.
pub async fn follow(
    app: App,
    keep: Arc<KeepRunning>,
    apply: impl Fn(bool) + Send + Sync + 'static,
) {
    // Subscribed before the first read, so a change in between is not lost.
    let mut events = app.subscribe();
    let shutdown = app.shutdown_token();
    let read = |section: Value| {
        if let Some(on) = from_section(&section)
            && keep.set(on)
        {
            apply(on);
        }
    };
    let ask = || rpc::call(&app, "settings.get", Some(json!({ "section": SECTION })));
    match ask().await {
        Ok(section) => read(section),
        Err(err) => tracing::warn!(
            code = err.code,
            message = %err.message,
            "the tray setting could not be read; closing the window quits"
        ),
    }
    loop {
        let received = tokio::select! {
            biased;
            _ = shutdown.cancelled() => return,
            received = events.recv() => received,
        };
        match received {
            Ok(event) if event.topic == "settings.changed" => {
                if event.payload["section"] == SECTION {
                    read(event.payload["value"].clone());
                }
            }
            Ok(_) => {}
            // Whatever was missed, the setting is what it is now.
            Err(RecvError::Lagged(_)) => {
                if let Ok(section) = ask().await {
                    read(section);
                }
            }
            Err(RecvError::Closed) => return,
        }
    }
}

// ------------------------------------------------------------ how many alerts

/// The number is read at most this often, however fast alerts change.
const READ_EVERY: Duration = Duration::from_secs(1);
/// How soon it is asked for again after it could not be read.
const ASK_AGAIN: Duration = Duration::from_secs(10);

/// Follow how many alerts need attention until the engine stops: `apply` is
/// given the number at the start, and again after everything that can change
/// it, with the moment before it was read: what happened after that is not in
/// it.
///
/// A number that cannot be read is not zero. `apply` is then not called, what
/// is shown stays, and the engine is asked again a little later.
pub fn count_alerts(
    app: &App,
    apply: impl Fn(u64, std::time::Instant) + Send + 'static,
) -> impl Future<Output = ()> + Send + 'static {
    let mut events = app.subscribe();
    let shutdown = app.shutdown_token();
    let app = app.clone();
    async move {
        // When it is read next: at once, for the alerts that were firing
        // when Nocturne was closed.
        let mut due = Some(Instant::now());
        let mut read_at = Instant::now();
        let mut failing = false;
        loop {
            let received = tokio::select! {
                biased;
                _ = shutdown.cancelled() => return,
                // Before the events: while they come faster than they are
                // handled, the number still has to move.
                _ = tokio::time::sleep_until(due.unwrap_or_else(Instant::now)), if due.is_some() => {
                    due = None;
                    let before = std::time::Instant::now();
                    match firing_on_screens(&app).await {
                        Ok(firing) => {
                            failing = false;
                            apply(firing, before);
                        }
                        // A build without monitoring has no alerts.
                        Err(err) if err.code == "unknown_method" => return,
                        Err(err) => {
                            if !failing {
                                tracing::warn!(
                                    code = err.code,
                                    message = %err.message,
                                    "how many alerts need attention could not be read; the tray stays as it was"
                                );
                            }
                            failing = true;
                            due = Some(Instant::now() + ASK_AGAIN);
                        }
                    }
                    read_at = Instant::now();
                    continue;
                }
                received = events.recv() => received,
            };
            let changed = match received {
                Ok(event) => can_change_the_count(&event),
                // Whatever was missed, the number is what it is now.
                Err(RecvError::Lagged(_)) => true,
                Err(RecvError::Closed) => return,
            };
            if changed {
                let next = Instant::now().max(read_at + READ_EVERY);
                due = Some(due.map_or(next, |due| due.min(next)));
            }
        }
    }
}

fn can_change_the_count(event: &Event) -> bool {
    match event.topic.as_str() {
        "alerts.changed" => true,
        // Switching a channel off takes its alerts out of the number.
        "monitor.status_changed" => event.payload["what"] == "channel",
        _ => false,
    }
}

/// How many alerts are firing — not acknowledged, not resolved — on a screen
/// channel that is switched on.
async fn firing_on_screens(app: &App) -> Result<u64, AppError> {
    let summary = rpc::call(app, "alerts.summary", Some(json!({}))).await?;
    summary["on_screens"]["firing"].as_u64().ok_or_else(|| {
        AppError::internal("alerts.summary does not say how many alerts the screens have")
    })
}

// -------------------------------------------------------------------- the mark

/// The alert colour, and the dark ring that keeps it off the icon's own: the
/// interface's, as in the browser tab's `ui/public/favicon-alert.svg`.
const ALERT: [u8; 3] = [0xff, 0x6b, 0x6b];
const RING: [u8; 3] = [0x09, 0x0d, 0x18];

/// An icon with the mark that says alerts need attention: a dot in the
/// top-right quarter, where the browser tab's icon has it. Drawn here, from
/// the icon the program already carries, whatever its size: Windows picks
/// the size of the screen's scaling.
pub fn marked(icon: &Image<'_>) -> Image<'static> {
    let (width, height) = (icon.width(), icon.height());
    let mut rgba = icon.rgba().to_vec();
    // The tab's icon is drawn on a grid of 32.
    let unit = f64::from(width.min(height)) / 32.0;
    let centre = (f64::from(width) - 8.0 * unit, 8.0 * unit);
    disc(&mut rgba, width, centre, 7.5 * unit, RING);
    disc(&mut rgba, width, centre, 5.5 * unit, ALERT);
    Image::new_owned(rgba, width, height)
}

/// The dot alone, for the corner of the taskbar button on Windows, which
/// draws overlays at 16 × 16 and has no place for a number.
pub fn overlay() -> Image<'static> {
    const SIZE: u32 = 16;
    let mut rgba = vec![0; (SIZE * SIZE * 4) as usize];
    disc(&mut rgba, SIZE, (8.0, 8.0), 7.5, RING);
    disc(&mut rgba, SIZE, (8.0, 8.0), 5.5, ALERT);
    Image::new_owned(rgba, SIZE, SIZE)
}

/// Lay a filled circle over RGBA pixels, its edge one pixel soft.
fn disc(rgba: &mut [u8], width: u32, (x, y): (f64, f64), radius: f64, colour: [u8; 3]) {
    let width = width as usize;
    for (index, pixel) in rgba.chunks_exact_mut(4).enumerate() {
        let from_x = (index % width) as f64 + 0.5 - x;
        let from_y = (index / width) as f64 + 0.5 - y;
        let cover = (radius + 0.5 - from_x.hypot(from_y)).clamp(0.0, 1.0);
        if cover == 0.0 {
            continue;
        }
        // The colours of an icon are not multiplied by their alpha, so what
        // was there counts for as much as it could be seen.
        let under = f64::from(pixel[3]) / 255.0 * (1.0 - cover);
        let alpha = cover + under;
        for (value, over) in pixel.iter_mut().zip(colour) {
            let mixed = f64::from(over) * cover + f64::from(*value) * under;
            *value = (mixed / alpha).round() as u8;
        }
        pixel[3] = (alpha * 255.0).round() as u8;
    }
}

// ------------------------------------------------------------------- the signs

/// The places a number of alerts can be said in, as the toolkit offers them.
trait Places {
    /// Whether there is a tray icon.
    fn has_icon(&self) -> bool;

    /// The tray icon's picture, with the mark or without it.
    fn draw(&self, marked: bool) -> tauri::Result<()>;

    /// What pointing at the tray icon says, and the first item of its menu.
    fn say(&self, firing: u64) -> tauri::Result<()>;

    /// Show a tray icon that was hidden.
    fn bring_back(&self) -> tauri::Result<()>;

    /// Whether there is a window, whose taskbar button or Dock icon it is.
    fn has_window(&self) -> bool;

    /// The number on the taskbar button or the Dock icon.
    fn badge(&self, firing: u64) -> tauri::Result<()>;

    /// Whether a window that was hidden comes back without its badge.
    fn loses_the_badge(&self) -> bool;
}

/// What the tray icon, and the taskbar button or the Dock icon, say about
/// alerts. Used on the main thread only, where the toolkit is; no lock is
/// held while the toolkit is called.
#[derive(Default)]
pub struct Signs {
    said: Said,
    /// The menu's first item, whose words say the number too.
    show: Mutex<Option<MenuItem<Wry>>>,
}

/// The numbers said so far, and what follows from the next one.
///
/// Without the menu's item, because the tests make one of these. An item
/// goes back to the toolkit when it is dropped, so a test program that can
/// drop one has all of the toolkit in it, and Windows does not start that:
/// it wants version 6 of comctl32, which only the application's own
/// manifest asks for (STATUS_ENTRYPOINT_NOT_FOUND).
#[derive(Default)]
struct Said {
    /// How many alerts need attention, as last read from the engine.
    firing: AtomicU64,
    /// The number the tray icon says; `None` while there is no icon, and
    /// after a change of it was refused.
    on_icon: Mutex<Option<u64>>,
    /// The number on the taskbar button or the Dock icon.
    on_badge: AtomicU64,
    /// This system cannot be given a badge.
    no_badge: AtomicBool,
}

impl Said {
    fn firing(&self) -> u64 {
        self.firing.load(Ordering::SeqCst)
    }

    /// The number as the engine has it now: say it wherever it is not said.
    fn count(&self, places: &impl Places, firing: u64) {
        self.firing.store(firing, Ordering::SeqCst);
        self.paint(places);
        if self.on_badge.load(Ordering::SeqCst) != firing {
            self.badge(places);
        }
    }

    /// Bring the tray icon up to the number, if there is an icon and it does
    /// not say it already.
    fn paint(&self, places: &impl Places) {
        if !places.has_icon() {
            return;
        }
        let (before, now) = (*self.on_icon.lock(), self.firing());
        if before == Some(now) {
            return;
        }
        let painted = || -> tauri::Result<()> {
            // Only when the mark comes or goes, not for every number: on
            // Linux an icon is a file, written anew each time.
            if before.map(|count| count > 0) != Some(now > 0) {
                places.draw(now > 0)?;
            }
            places.say(now)
        };
        let said = match painted() {
            Ok(()) => Some(now),
            // Refused while Windows' taskbar is restarting, for one: not
            // taken as done, so that the next look tries again.
            Err(err) => {
                tracing::warn!(%err, "the tray icon could not be changed");
                None
            }
        };
        *self.on_icon.lock() = said;
    }

    /// Show the tray icon that is there, and say the number on it.
    ///
    /// It appears without the number, and takes it once it is there: what an
    /// icon says as it appears is its name to Windows, which a screen reader
    /// goes on reading out in front of everything it says later. One that
    /// came back with "3 alerts need attention" was still called that when
    /// none was left.
    fn appear(&self, places: &impl Places) -> tauri::Result<()> {
        if let Err(err) = places.say(0) {
            // It costs the name, not the icon.
            tracing::warn!(%err, "the tray icon's words could not be changed");
        }
        places.bring_back()?;
        *self.on_icon.lock() = None;
        self.paint(places);
        Ok(())
    }

    /// Put the number on the taskbar button or the Dock icon.
    fn badge(&self, places: &impl Places) {
        if !places.has_window() || self.no_badge.load(Ordering::SeqCst) {
            return;
        }
        let now = self.firing();
        self.on_badge.store(now, Ordering::SeqCst);
        // tao unwraps what Windows answers when it is asked for its taskbar,
        // and a Windows that runs without one must cost the badge, not the
        // program.
        match catch_unwind(AssertUnwindSafe(|| places.badge(now))) {
            Ok(Ok(())) => {}
            Ok(Err(err)) => tracing::warn!(%err, "the taskbar's count could not be changed"),
            Err(_) => {
                self.no_badge.store(true, Ordering::SeqCst);
                tracing::warn!("this system has no taskbar to put a count on");
            }
        }
    }

    /// Put back what may have been lost while the window was away.
    fn put_back(&self, places: &impl Places) {
        self.paint(places);
        if places.loses_the_badge() {
            self.badge(places);
        }
    }
}

impl Signs {
    /// The window came to the front, or left it.
    ///
    /// On Windows the mark belongs to the taskbar button, and the button to a
    /// window that is shown: a window that was hidden in the tray comes back
    /// with a new button and no mark. The button is made by the taskbar, a
    /// moment after the window hears of its focus, so what is put on it then
    /// can be lost as well; once the person turns to another window, which is
    /// when the mark is needed, it is there.
    pub fn window_changed(&self, handle: &AppHandle) {
        self.said.put_back(&self.toolkit(handle));
    }

    fn toolkit<'a>(&self, handle: &'a AppHandle) -> Toolkit<'a> {
        Toolkit {
            handle,
            show: self.show.lock().clone(),
        }
    }
}

/// The places there really are.
struct Toolkit<'a> {
    handle: &'a AppHandle,
    /// The menu's first item, once there is a menu.
    show: Option<MenuItem<Wry>>,
}

impl Toolkit<'_> {
    fn window(&self) -> Option<WebviewWindow> {
        self.handle.get_webview_window(crate::MAIN_WINDOW)
    }
}

impl Places for Toolkit<'_> {
    fn has_icon(&self) -> bool {
        self.handle.tray_by_id(TRAY).is_some()
    }

    fn draw(&self, marked: bool) -> tauri::Result<()> {
        match (self.handle.tray_by_id(TRAY), picture(self.handle, marked)) {
            (Some(icon), Some(picture)) => icon.set_icon(Some(picture)),
            _ => Ok(()),
        }
    }

    fn say(&self, firing: u64) -> tauri::Result<()> {
        let product = crate::product(self.handle);
        if let Some(icon) = self.handle.tray_by_id(TRAY) {
            icon.set_tooltip(Some(caption(&product, firing)))?;
        }
        match &self.show {
            Some(show) => show.set_text(show_text(&product, firing)),
            None => Ok(()),
        }
    }

    fn bring_back(&self) -> tauri::Result<()> {
        match self.handle.tray_by_id(TRAY) {
            Some(icon) => icon.set_visible(true),
            None => Ok(()),
        }
    }

    fn has_window(&self) -> bool {
        self.window().is_some()
    }

    fn badge(&self, firing: u64) -> tauri::Result<()> {
        match self.window() {
            Some(window) => put_badge(&window, firing),
            None => Ok(()),
        }
    }

    fn loses_the_badge(&self) -> bool {
        cfg!(windows)
    }
}

/// The number, from the engine to the main thread, where it is shown.
pub fn show_count(
    handle: &AppHandle,
    signs: &Arc<Signs>,
    firing: u64,
    read_at: std::time::Instant,
) {
    let (main, signs) = (handle.clone(), signs.clone());
    let _ = handle.run_on_main_thread(move || {
        signs.said.count(&signs.toolkit(&main), firing);
        let window = main.get_webview_window(crate::MAIN_WINDOW);
        let state = main.try_state::<Arc<crate::State>>();
        if let (Some(window), Some(state)) = (window, state) {
            state.attention.count(&window, firing, read_at);
        }
    });
}

/// The tray icon's picture.
fn picture(handle: &AppHandle, with_mark: bool) -> Option<Image<'static>> {
    let plain = handle.default_window_icon()?;
    Some(if with_mark {
        marked(plain)
    } else {
        plain.clone().to_owned()
    })
}

/// What pointing at the tray icon says.
fn caption(product: &str, firing: u64) -> String {
    if firing == 0 {
        product.to_string()
    } else {
        format!("{product} — {}", need_attention(firing, false))
    }
}

/// The menu's first item. It says the number too, because on Linux a tray
/// icon has no words of its own to point at: the indicator library offers
/// none.
fn show_text(product: &str, firing: u64) -> String {
    format!("Show {}", caption(product, firing))
}

/// Windows' taskbar has no number, only a small picture on the button.
#[cfg(windows)]
fn put_badge(window: &WebviewWindow, firing: u64) -> tauri::Result<()> {
    window.set_overlay_icon((firing > 0).then(overlay))
}

/// The number on the Dock icon — on Linux through `libunity`, where it is
/// installed and the dock reads it.
#[cfg(not(windows))]
fn put_badge(window: &WebviewWindow, firing: u64) -> tauri::Result<()> {
    window.set_badge_count((firing > 0).then(|| i64::try_from(firing).unwrap_or(i64::MAX)))
}

// --------------------------------------------------------------------- the icon

/// The tray icon's id. Each edition has its own: on Linux the icon is a file
/// named after it, and with one name the editions, which may run side by
/// side, would take each other's picture away.
const TRAY: &str = if cfg!(feature = "isp") {
    "nocturne-isp"
} else {
    "nocturne"
};
/// The ids of its menu's items.
const SHOW: &str = "tray.show";
const QUIT: &str = "tray.quit";

/// What the tray menu's two items do. Registered once, on the application's
/// builder: one given to the icon's builder joins the application-wide
/// handlers anyway, once more each time an icon is made.
pub fn on_menu(handle: &AppHandle, event: &MenuEvent) {
    match event.id().as_ref() {
        SHOW => {
            crate::bring_forward(handle);
        }
        QUIT => handle.exit(0),
        _ => {}
    }
}

/// Put the tray icon up, or take it down.
pub fn keep_in_tray(handle: &AppHandle, signs: &Arc<Signs>, on: bool) {
    let (main, signs) = (handle.clone(), signs.clone());
    // On the main thread itself, so that a failure inside the toolkit is
    // caught here (see `put_up`) and does not unwind through the event loop.
    let _ = handle.run_on_main_thread(move || {
        if on {
            put_up(&main, &signs);
        } else {
            take_down(&main);
        }
    });
}

fn put_up(handle: &AppHandle, signs: &Signs) {
    // Made once and then only shown and hidden. An icon made a second time
    // under the same name was never seen on Linux: libayatana-appindicator
    // does not take the first one's objects off the session bus when it is
    // dropped, so the second cannot be put there ("an object is already
    // exported"), and the panel is left with an icon whose menu does not
    // answer.
    if handle.tray_by_id(TRAY).is_some() {
        match signs.said.appear(&signs.toolkit(handle)) {
            Ok(()) => tracing::info!("the tray icon is up: closing the window hides it"),
            Err(err) => tracing::warn!(%err, "the tray icon could not be shown again"),
        }
        return;
    }
    // On Linux the icon is drawn by libayatana-appindicator, which is opened
    // when the first icon is made — and a library that is not there is a
    // panic in there, not an error. The packages depend on it; a build run
    // elsewhere may not have it, and that must cost the icon, not the
    // program.
    let made = catch_unwind(AssertUnwindSafe(|| make(handle)));
    match made {
        Ok(Ok(show)) => {
            tracing::info!("the tray icon is up: closing the window hides it");
            *signs.show.lock() = Some(show);
            *signs.said.on_icon.lock() = Some(0);
            signs.said.paint(&signs.toolkit(handle));
        }
        Ok(Err(err)) => tracing::warn!(
            %err,
            "no tray icon; closing the window still hides it, and starting Nocturne again brings it back"
        ),
        Err(_) => tracing::warn!(
            "no tray icon: the system's indicator library (libayatana-appindicator3) could not be \
             loaded; closing the window still hides it, and starting Nocturne again brings it back"
        ),
    }
}

/// Make the tray icon as it is while nothing fires, whatever the number: it
/// is given that once it is there (see `Said::appear`). Answers the menu's
/// item whose words follow the number.
fn make(handle: &AppHandle) -> tauri::Result<MenuItem<Wry>> {
    let product = crate::product(handle);
    let show = MenuItem::with_id(handle, SHOW, show_text(&product, 0), true, None::<&str>)?;
    let quit = MenuItem::with_id(handle, QUIT, format!("Quit {product}"), true, None::<&str>)?;
    let menu = Menu::with_items(handle, &[&show, &quit])?;
    let mut icon = TrayIconBuilder::with_id(TRAY)
        .menu(&menu)
        .tooltip(caption(&product, 0))
        // A click on a menu-bar icon opens its menu on macOS. On Windows a
        // click on the icon brings the window back and the right button
        // opens the menu; on Linux the indicator only ever opens the menu.
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_tray_icon_event(|icon, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                crate::bring_forward(icon.app_handle());
            }
        });
    if let Some(picture) = picture(handle, false) {
        icon = icon.icon(picture);
    }
    icon.build(handle)?;
    Ok(show)
}

fn take_down(handle: &AppHandle) {
    if let Some(icon) = handle.tray_by_id(TRAY) {
        match icon.set_visible(false) {
            Ok(()) => tracing::info!("the tray icon is down: closing the window quits"),
            Err(err) => tracing::warn!(%err, "the tray icon could not be hidden"),
        }
    }
    // Hidden with nothing left to bring it back but a second start: the
    // setting was turned off from somewhere other than this window.
    let hidden = handle
        .get_webview_window(crate::MAIN_WINDOW)
        .is_some_and(|window| !window.is_visible().unwrap_or(true));
    if hidden {
        crate::bring_forward(handle);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;
    use crate::testing::{flood, raise, rpc, save_builtin, without_monitoring};
    use nocturne_suite::AppConfig;
    use tokio::sync::mpsc;

    async fn next(changes: &mut mpsc::UnboundedReceiver<bool>) -> bool {
        tokio::time::timeout(Duration::from_secs(5), changes.recv())
            .await
            .expect("the shell heard about the setting")
            .expect("the channel is open")
    }

    async fn set(app: &App, value: serde_json::Value) {
        app.rpc(
            "settings.set",
            json!({ "section": "general", "value": value }),
        )
        .await
        .expect("settings.set");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_setting_the_settings_screen_saves_is_what_closing_the_window_does() {
        let app = nocturne_suite::start(AppConfig::in_memory()).unwrap();
        let keep = Arc::new(KeepRunning::default());
        let (sender, mut changes) = mpsc::unbounded_channel();
        let follower = tokio::spawn(follow(app.clone(), keep.clone(), move |on| {
            let _ = sender.send(on);
        }));
        assert_eq!(
            keep.closing(),
            Closing::Quit,
            "off unless somebody turns it on"
        );

        // What the Settings screen sends.
        set(&app, json!({ "keep_running_in_tray": true })).await;
        assert!(next(&mut changes).await);
        assert_eq!(keep.closing(), Closing::HideToTray);

        // Another key of the same section changes nothing here…
        set(&app, json!({ "theme": "day" })).await;
        set(&app, json!({ "keep_running_in_tray": false })).await;
        // …so the next thing heard is the switch going off.
        assert!(!next(&mut changes).await);
        assert_eq!(keep.closing(), Closing::Quit);

        app.shutdown();
        tokio::time::timeout(Duration::from_secs(5), follower)
            .await
            .expect("following stops with the engine")
            .unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_setting_saved_in_an_earlier_session_holds_from_the_start() {
        let app = nocturne_suite::start(AppConfig::in_memory()).unwrap();
        set(&app, json!({ "keep_running_in_tray": true })).await;

        let keep = Arc::new(KeepRunning::default());
        let (sender, mut changes) = mpsc::unbounded_channel();
        tokio::spawn(follow(app.clone(), keep.clone(), move |on| {
            let _ = sender.send(on);
        }));
        assert!(
            next(&mut changes).await,
            "the tray icon is put up at the start"
        );
        assert_eq!(keep.closing(), Closing::HideToTray);
        app.shutdown();
    }

    // ------------------------------------------------------ how many alerts

    /// Everything `count_alerts` was told, in order.
    fn counted(app: &App) -> Arc<Mutex<Vec<u64>>> {
        let counts = Arc::new(Mutex::new(Vec::new()));
        let heard = counts.clone();
        tokio::spawn(count_alerts(app, move |firing, _| {
            heard.lock().push(firing)
        }));
        counts
    }

    #[tokio::test(start_paused = true)]
    async fn the_tray_and_badge_count_firing_alerts_on_enabled_screen_channels() {
        let app = nocturne_suite::start(AppConfig::in_memory()).unwrap();
        // One has been firing since before the shell was started.
        let old = raise(&app, "critical", json!({})).await;
        let counts = counted(&app);
        // The number after everything so far: the last one said, a second on.
        let now = async || {
            tokio::time::sleep(READ_EVERY * 2).await;
            *counts.lock().last().expect("a number")
        };
        assert_eq!(now().await, 1);

        let second = raise(&app, "high", json!({})).await;
        assert_eq!(now().await, 2);
        // Under the channel's floor: no screen has it, and no sign counts it.
        raise(&app, "low", json!({})).await;
        assert_eq!(now().await, 2);

        // The person switches the channel off, and on again.
        save_builtin(&app, json!({"enabled": false})).await;
        assert_eq!(now().await, 0, "a channel that is off has no sign");
        save_builtin(&app, json!({"enabled": true})).await;
        assert_eq!(now().await, 2);

        // Somebody has one; the other is over.
        rpc(
            &app,
            "alerts.ack",
            json!({"id": old["id"], "note": "on it"}),
        )
        .await;
        assert_eq!(now().await, 1);
        rpc(&app, "alerts.resolve", json!({"id": second["id"]})).await;
        assert_eq!(now().await, 0);
    }

    #[tokio::test(start_paused = true)]
    async fn the_number_is_read_at_most_once_a_second_and_never_left_behind() {
        let app = nocturne_suite::start(AppConfig::in_memory()).unwrap();
        let counts = counted(&app);
        tokio::time::sleep(READ_EVERY * 2).await;
        assert_eq!(*counts.lock(), [0]);

        // A building loses power: two hundred alerts in four seconds.
        let started = Instant::now();
        for _ in 0..200 {
            raise(&app, "critical", json!({})).await;
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let seconds = started.elapsed().as_secs() as usize;
        tokio::time::sleep(READ_EVERY * 2).await;
        let counts = std::mem::take(&mut *counts.lock());
        assert!(
            (4..=seconds + 3).contains(&counts.len()),
            "read {} times in {seconds} seconds: {counts:?}",
            counts.len()
        );
        assert_eq!(counts.last(), Some(&200), "the last word is the right one");
    }

    #[tokio::test(start_paused = true)]
    async fn events_the_shell_missed_have_the_number_read_again() {
        let app = nocturne_suite::start(AppConfig::in_memory()).unwrap();
        let counts = counted(&app);
        tokio::time::sleep(READ_EVERY * 2).await;
        assert_eq!(*counts.lock(), [0]);
        // None of these can change the number. What was missed might have.
        flood(&app);
        tokio::time::sleep(READ_EVERY * 2).await;
        assert_eq!(*counts.lock(), [0, 0]);
    }

    #[tokio::test]
    async fn the_number_comes_with_a_moment_from_before_it_was_read() {
        let mut builder = nocturne_app::AppBuilder::new(AppConfig::in_memory()).unwrap();
        let asked = Arc::new(Mutex::new(None));
        let noted = asked.clone();
        // An engine that says when it was asked.
        builder.router.add(
            "alerts.summary",
            move |_: App, _: nocturne_app::NoParams| {
                let noted = noted.clone();
                async move {
                    *noted.lock() = Some(std::time::Instant::now());
                    Ok(json!({"on_screens": {"firing": 0, "worst": null}}))
                }
            },
        );
        let app = builder.build();
        let (said, mut heard) = mpsc::unbounded_channel();
        tokio::spawn(count_alerts(&app, move |_, read_at| {
            let _ = said.send(read_at);
        }));
        let read_at = tokio::time::timeout(Duration::from_secs(5), heard.recv()).await;
        let read_at = read_at.expect("it is read at the start").unwrap();
        assert!(read_at <= asked.lock().expect("the engine was asked"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_number_that_cannot_be_read_is_not_shown_as_zero() {
        let app = nocturne_suite::start(AppConfig::in_memory()).unwrap();
        raise(&app, "critical", json!({})).await;
        let counts = counted(&app);
        tokio::time::sleep(READ_EVERY * 2).await;
        assert_eq!(*counts.lock(), [1]);

        // The table of alerts is out of the engine's reach, so the summary is
        // an error, whatever else it is worked out from.
        let store = |change: &str| app.store().with(|conn| conn.execute_batch(change)).unwrap();
        store("ALTER TABLE monitor_alerts RENAME TO out_of_reach");
        let refused = app.rpc("alerts.summary", json!({})).await;
        refused.expect_err("the summary cannot be read");
        app.publish("alerts.changed", &json!({}));
        tokio::time::sleep(READ_EVERY * 5).await;
        assert_eq!(*counts.lock(), [1], "not read is not zero");

        // Asked again without waiting for the next alert.
        store("ALTER TABLE out_of_reach RENAME TO monitor_alerts");
        tokio::time::sleep(ASK_AGAIN).await;
        assert_eq!(*counts.lock(), [1, 1]);
    }

    /// A panic in the engine is an answer like any other refusal. Were it the
    /// end of the counting, the tray would say the same number for ever.
    #[tokio::test(start_paused = true)]
    async fn a_count_the_engine_died_over_is_asked_for_again() {
        let mut builder = nocturne_app::AppBuilder::new(AppConfig::in_memory()).unwrap();
        let asked = Arc::new(AtomicU64::new(0));
        let times = asked.clone();
        builder.router.add(
            "alerts.summary",
            move |_: App, _: nocturne_app::NoParams| {
                let first = times.fetch_add(1, Ordering::SeqCst) == 0;
                async move {
                    assert!(!first, "a fault in the engine");
                    Ok(json!({"on_screens": {"firing": 2, "worst": "high"}}))
                }
            },
        );
        let app = builder.build();
        let counts = counted(&app);
        tokio::time::sleep(READ_EVERY * 2).await;
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        assert!(counts.lock().is_empty(), "not read is not zero");
        tokio::time::sleep(ASK_AGAIN).await;
        assert_eq!(*counts.lock(), [2]);
    }

    #[tokio::test]
    async fn a_build_without_monitoring_has_no_alerts_to_count() {
        let (said, mut heard) = mpsc::unbounded_channel();
        let app = without_monitoring();
        tokio::time::timeout(
            Duration::from_secs(5),
            count_alerts(&app, move |firing, _| {
                let _ = said.send(firing);
            }),
        )
        .await
        .expect("it ends by itself, rather than asking for ever");
        assert_eq!(heard.recv().await, None, "and makes no number up");
    }

    #[test]
    fn the_tray_says_how_many_alerts_need_attention_and_nothing_when_none_does() {
        for (firing, caption_is) in [
            (0, "Nocturne"),
            (1, "Nocturne — 1 alert needs attention"),
            (2, "Nocturne — 2 alerts need attention"),
        ] {
            assert_eq!(caption("Nocturne", firing), caption_is);
            // Linux has no words at the icon itself: the menu says it too.
            assert_eq!(show_text("Nocturne", firing), format!("Show {caption_is}"));
        }
        assert_eq!(
            caption("Nocturne ISP", 3),
            "Nocturne ISP — 3 alerts need attention",
            "by the name the edition has in its other words"
        );
    }

    // -------------------------------------------------------------- the mark

    fn pixel(image: &Image<'_>, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * image.width() + x) * 4) as usize;
        image.rgba()[at..at + 4].try_into().expect("four bytes")
    }

    #[test]
    fn the_marked_icons_differ_from_the_plain_ones_only_in_their_mark() {
        // The program's own icon at every size a system may hand it out in,
        // and one that is not square.
        let icons: [(&str, Image<'_>); 6] = [
            ("32", png(include_bytes!("../icons/32x32.png"))),
            ("64", png(include_bytes!("../icons/64x64.png"))),
            ("30", png(include_bytes!("../icons/Square30x30Logo.png"))),
            ("71", png(include_bytes!("../icons/Square71x71Logo.png"))),
            ("256", png(include_bytes!("../icons/128x128@2x.png"))),
            ("wide", Image::new_owned(vec![0x40; 40 * 24 * 4], 40, 24)),
        ];
        for (name, plain) in icons {
            let marked = marked(&plain);
            let (width, height) = (plain.width(), plain.height());
            assert_eq!((marked.width(), marked.height()), (width, height), "{name}");

            let mut changed = 0;
            for y in 0..height {
                for x in 0..width {
                    if pixel(&plain, x, y) == pixel(&marked, x, y) {
                        continue;
                    }
                    changed += 1;
                    // The quarter, and not one pixel beside it.
                    assert!(
                        x >= width / 2 && y < height.div_ceil(2),
                        "{name}: the mark reaches ({x}, {y}) of {width} × {height}"
                    );
                }
            }
            assert!(changed > 0, "{name}: there is no mark");

            // A dot in the alert colour, and a dark ring round it.
            let unit = f64::from(width.min(height)) / 32.0;
            let (x, y) = (f64::from(width) - 8.0 * unit, 8.0 * unit);
            let at = |x: f64, y: f64| pixel(&marked, x as u32, y as u32);
            assert_eq!(at(x, y), [0xff, 0x6b, 0x6b, 0xff], "{name}: the dot");
            let [red, _, _, alpha] = at(x, y + 6.5 * unit);
            assert!(red < 0x60 && alpha == 0xff, "{name}: the ring is {red:#x}");
        }
    }

    #[test]
    fn the_overlay_is_the_mark_alone() {
        let overlay = overlay();
        assert_eq!((overlay.width(), overlay.height()), (16, 16));
        assert_eq!(pixel(&overlay, 8, 8), [0xff, 0x6b, 0x6b, 0xff]);
        // Round: what is behind it on the taskbar button shows at its corners.
        for (x, y) in [(0, 0), (15, 0), (0, 15), (15, 15)] {
            assert_eq!(pixel(&overlay, x, y), [0, 0, 0, 0]);
        }
    }

    fn png(bytes: &[u8]) -> Image<'static> {
        Image::from_bytes(bytes).expect("an icon that can be read")
    }

    // ------------------------------------------------------------- the signs

    /// Stands in for the tray icon and the taskbar button: writes down what
    /// they are told, in order, and can refuse.
    #[derive(Default)]
    struct Told {
        /// "Keep running in the tray" is off.
        no_icon: bool,
        /// The number came before the window was made.
        no_window: Cell<bool>,
        /// Windows' taskbar is restarting and takes no change of an icon.
        restarting: Cell<bool>,
        /// There is no taskbar at all, which is a panic in the toolkit.
        no_taskbar: bool,
        /// As on Windows, where the badge goes with the button.
        loses_the_badge: bool,
        said: RefCell<Vec<String>>,
    }

    impl Told {
        fn since(&self) -> Vec<String> {
            self.said.take()
        }

        fn change_the_icon(&self, what: String) -> tauri::Result<()> {
            if self.restarting.get() {
                return Err(std::io::Error::other("the taskbar is restarting").into());
            }
            self.said.borrow_mut().push(what);
            Ok(())
        }
    }

    impl Places for Told {
        fn has_icon(&self) -> bool {
            !self.no_icon
        }

        fn draw(&self, marked: bool) -> tauri::Result<()> {
            self.change_the_icon(if marked { "marked" } else { "plain" }.into())
        }

        fn say(&self, firing: u64) -> tauri::Result<()> {
            self.change_the_icon(format!("says {firing}"))
        }

        fn bring_back(&self) -> tauri::Result<()> {
            self.said.borrow_mut().push("is back".into());
            Ok(())
        }

        fn has_window(&self) -> bool {
            !self.no_window.get()
        }

        fn badge(&self, firing: u64) -> tauri::Result<()> {
            self.said.borrow_mut().push(format!("badge {firing}"));
            assert!(!self.no_taskbar, "what the toolkit does without a taskbar");
            Ok(())
        }

        fn loses_the_badge(&self) -> bool {
            self.loses_the_badge
        }
    }

    /// With an icon that was put up while nothing was firing.
    fn at_rest() -> Said {
        let said = Said::default();
        *said.on_icon.lock() = Some(0);
        said
    }

    #[test]
    fn every_sign_follows_the_number_and_the_mark_is_drawn_only_when_it_comes_or_goes() {
        let (said, places) = (at_rest(), Told::default());
        for (firing, told) in [
            (1, vec!["marked", "says 1", "badge 1"]),
            (2, vec!["says 2", "badge 2"]),
            // Read again after a change that was not one of the number.
            (2, vec![]),
            (1, vec!["says 1", "badge 1"]),
            (0, vec!["plain", "says 0", "badge 0"]),
        ] {
            said.count(&places, firing);
            assert_eq!(places.since(), told, "{firing} firing");
        }
    }

    #[test]
    fn a_change_the_taskbar_refused_is_made_at_the_next_look() {
        let (said, places) = (at_rest(), Told::default());
        places.restarting.set(true);
        said.count(&places, 3);
        assert_eq!(places.since(), ["badge 3"], "the icon took nothing");

        // The taskbar is there again, and the number is what it was.
        places.restarting.set(false);
        said.count(&places, 3);
        assert_eq!(places.since(), ["marked", "says 3"]);

        // Or the person comes to the window before the next number.
        places.restarting.set(true);
        said.count(&places, 0);
        places.since();
        places.restarting.set(false);
        said.put_back(&places);
        assert_eq!(places.since(), ["plain", "says 0"]);
    }

    #[test]
    fn a_window_that_comes_back_with_a_new_taskbar_button_gets_its_mark_again() {
        let said = at_rest();
        let windows = Told {
            loses_the_badge: true,
            ..Told::default()
        };
        said.count(&windows, 2);
        windows.since();
        said.put_back(&windows);
        assert_eq!(windows.since(), ["badge 2"]);

        // A Dock icon is the application's, whatever becomes of its window.
        let dock = Told::default();
        said.put_back(&dock);
        assert!(dock.since().is_empty());
    }

    #[test]
    fn a_system_without_a_taskbar_costs_the_badge_and_not_the_program() {
        let said = at_rest();
        let places = Told {
            no_taskbar: true,
            loses_the_badge: true,
            ..Told::default()
        };
        said.count(&places, 1);
        assert_eq!(places.since(), ["marked", "says 1", "badge 1"]);
        // Asked once. The tray icon goes on without it.
        said.count(&places, 2);
        said.put_back(&places);
        assert_eq!(places.since(), ["says 2"]);
    }

    #[test]
    fn what_is_not_there_yet_is_told_the_number_once_it_is() {
        let said = Said::default();
        let places = Told {
            no_icon: true,
            no_window: Cell::new(true),
            ..Told::default()
        };
        // Alerts were firing when Nocturne was started: the number is read
        // before the window is made.
        said.count(&places, 2);
        assert!(places.since().is_empty());
        places.no_window.set(false);
        said.count(&places, 2);
        assert_eq!(places.since(), ["badge 2"]);

        // "Keep running in the tray" is turned on: the icon is made plain,
        // and says the number at once (`put_up`).
        *said.on_icon.lock() = Some(0);
        said.paint(&Told::default());
        assert_eq!(*said.on_icon.lock(), Some(2));
    }

    #[test]
    fn a_tray_icon_appears_by_the_programs_name_and_says_the_number_after_it() {
        let (said, places) = (at_rest(), Told::default());
        said.count(&places, 3);
        places.since();
        said.appear(&places).unwrap();
        assert_eq!(places.since(), ["says 0", "is back", "marked", "says 3"]);

        // All resolved while it was hidden.
        said.count(&places, 0);
        places.since();
        said.appear(&places).unwrap();
        assert_eq!(places.since(), ["says 0", "is back", "plain", "says 0"]);

        // Words the taskbar would not take cost nobody the icon, and the
        // number is said at the next look.
        said.count(&places, 1);
        places.since();
        places.restarting.set(true);
        said.appear(&places).unwrap();
        assert_eq!(places.since(), ["is back"]);
        places.restarting.set(false);
        said.put_back(&places);
        assert_eq!(places.since(), ["marked", "says 1"]);
    }

    /// What the window does with one kind of event. Only a real window
    /// manager can send one (that was done by hand: `docs/dev/spec-desktop.md`,
    /// "Closing" and "Validation"), so what is done with it is read from the
    /// source.
    fn handler(event: &str) -> &'static str {
        let shell = include_str!("lib.rs");
        let handler = shell
            .split(event)
            .nth(1)
            .unwrap_or_else(|| panic!("the window does not hear of `{event}`"));
        &handler[..handler.find("WindowEvent::").unwrap_or(handler.len())]
    }

    /// What `closing` decides is carried out in the close handler, which must
    /// not quietly go back to quitting whatever the setting says.
    #[test]
    fn the_close_handler_asks_the_setting_and_hides_instead_of_closing() {
        let handler = handler("WindowEvent::CloseRequested");
        for needed in [
            ".closing()",
            "Closing::HideToTray",
            "prevent_close()",
            // A hidden window is not in front, whatever it hears afterwards.
            "attention.focus_changed(&main, false)",
            ".hide()",
        ] {
            assert!(
                handler.contains(needed),
                "the close handler no longer does `{needed}`:\n{handler}"
            );
        }
    }

    /// The focus is how the shell knows whether the person is looking. What
    /// is shown, when a request is taken back and when the mark is put on a
    /// new taskbar button all follow from it.
    #[test]
    fn coming_to_the_window_and_leaving_it_reach_the_attention_and_the_signs() {
        let handler = handler("WindowEvent::Focused(focused)");
        for needed in [
            "attention.focus_changed(&main, *focused)",
            "signs.window_changed(&handle)",
        ] {
            assert!(
                handler.contains(needed),
                "a change of the window's focus no longer does `{needed}`:\n{handler}"
            );
        }
    }

    /// Each of the three followers is started, and drives what it is for.
    #[test]
    fn the_shell_follows_the_alerts_the_setting_and_the_number_from_its_start() {
        let shell = include_str!("lib.rs");
        let start = &shell[shell.find("\nfn start(").expect("the shell starts")..];
        let start = &start[..start.find("\n}").expect("a function ends")];
        for (follower, drives) in [
            ("notify::watch(", "MainWindow {"),
            // By the edition's own name, which the count is titled with.
            ("notify::watch(", "product(handle),"),
            ("tray::follow(", "tray::keep_in_tray("),
            ("tray::count_alerts(", "tray::show_count("),
        ] {
            let started = start.split("tauri::async_runtime::spawn(");
            let mut ours = started.filter(|spawned| spawned.starts_with(follower));
            let spawned = ours
                .next()
                .unwrap_or_else(|| panic!("nothing starts `{follower}`:\n{start}"));
            assert!(spawned.contains(drives), "{follower} {drives}:\n{spawned}");
        }

        // The number ends a request for attention too, not only the signs.
        let tray = include_str!("tray.rs");
        let shown = &tray[tray.find("\npub fn show_count(").expect("it is shown")..];
        let shown = &shown[..shown.find("\n}").expect("a function ends")];
        for needed in ["said.count(", "attention.count(&window, firing, read_at)"] {
            assert!(shown.contains(needed), "`{needed}`:\n{shown}");
        }
    }
}
