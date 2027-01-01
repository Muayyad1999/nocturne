//! Steering: the dome behind a lens, the places it remembers, and the motor of
//! the focus.
//!
//! Everything here reads what a device can do and makes the requests for it.
//! Who sends them, and when (again every second while a key is held, twice at
//! the end), is up to whoever has the key and the clock.
//!
//! Every move of a dome carries its own end. A program that died, a cable that
//! was pulled and a laptop that was closed look the same to a camera, and
//! without an end it would turn until somebody walks there.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::ask::{Args, Request, Unasked, question};
use crate::clock::read_lasting;
use crate::failure::Failure;
use crate::fault::Kind;
use crate::media::{Span, lens, span};
use crate::op::{Op, Purpose, Service};
use crate::session::Device;
use crate::xml::Element;

/// The longest a single order may last, unless the device takes nothing
/// shorter. Whoever holds a key sends the next one long before.
const LONGEST: Duration = Duration::from_secs(10);

/// The dome behind a lens, as the device describes it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dome {
    /// The profile every order names.
    pub profile: String,
    pub turns: bool,
    pub zooms: bool,
    /// Whether it can be sent back to a place it was at.
    pub finds_back: bool,
    /// How long one order may last, in seconds, where the device says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lasts: Option<Span>,
    /// `true` when the device did not tell what its motor can do. What the
    /// standard asks of every dome is taken for true then.
    pub unsure: bool,
    across: Span,
    up: Span,
    closer: Span,
}

/// How fast and where to, each from -1 to 1 of what the motor can do. Right,
/// up and closer are positive; an axis at 0 stands still.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Speed {
    #[serde(default)]
    pub pan: f64,
    #[serde(default)]
    pub tilt: f64,
    #[serde(default)]
    pub zoom: f64,
}

/// A move, and when it is over if nothing follows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Push {
    pub request: Request,
    /// Longer than was asked for when the device takes nothing shorter.
    pub ends_after: Duration,
}

/// A place a dome can point to, in the device's own numbers. It is good only
/// for the device that told it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Place {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    /// What the numbers mean, by the standard's own address for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zoom: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zoom_space: Option<String>,
}

/// A place a dome remembers by itself.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    /// The device's own mark for it. Mostly a number, and never to be relied
    /// on to be one.
    pub number: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Some devices list every preset they could have, hundreds of them. One
    /// that was never set mostly has no place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
}

/// Where a dome points and whether it still moves. Many tell neither.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pointing {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
    /// `None` when the device does not say it for every motor it has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stands: Option<bool>,
    /// The device's own words about its motor, when something is wrong.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trouble: Option<String>,
}

impl Dome {
    /// A move that ends by itself.
    ///
    /// All axes the dome has are in it, those that stand still as well: one
    /// that is left out goes on as the order before told it to.
    pub fn push(&self, speed: Speed, lasts: Duration) -> Result<Push, Unasked> {
        let all = [
            ("pan", speed.pan),
            ("tilt", speed.tilt),
            ("zoom", speed.zoom),
        ];
        for (name, value) in all {
            if !(-1.0..=1.0).contains(&value) {
                return Err(self.refuse(format!("{name} must lie between -1 and 1")));
            }
        }
        if all.iter().all(|(_, value)| *value == 0.0) {
            return Err(self.refuse("a move needs a direction; to end one, stop it"));
        }
        if !self.turns && (speed.pan != 0.0 || speed.tilt != 0.0) {
            return Err(self.refuse("this lens cannot be turned"));
        }
        if !self.zooms && speed.zoom != 0.0 {
            return Err(self.refuse("this lens cannot zoom"));
        }
        self.order(speed, lasts)
    }

    /// Stops every axis.
    pub fn stop(&self) -> Result<Request, Unasked> {
        self.make(
            Op::Stop,
            Args::none()
                .with("turning", self.turns)
                .with("zooming", self.zooms),
            Purpose::Use,
        )
    }

    /// The same said as a move without speed, which has to have the same
    /// effect. For the second try: some devices listen to this one only.
    pub fn stand_still(&self) -> Result<Request, Unasked> {
        self.order(Speed::default(), Duration::ZERO)
            .map(|push| push.request)
    }

    /// Goes to a place the dome remembers.
    pub fn go_to(&self, preset: &str) -> Result<Request, Unasked> {
        let args = Args::none().with("preset", preset);
        self.make(Op::GotoPreset, args, Purpose::Use)
    }

    /// Goes back to where it was, as [`Pointing`] or [`Preset`] had it.
    pub fn go_back(&self, place: &Place) -> Result<Request, Unasked> {
        if !self.finds_back && !self.unsure {
            return Err(self.refuse("it cannot be sent to a place by its numbers"));
        }
        let mut args = Args::none();
        if let (Some(x), Some(y)) = (place.x, place.y) {
            args = args.with("x", x).with("y", y);
            if let Some(space) = &place.space {
                args = args.with("space", space.as_str());
            }
        }
        if let Some(zoom) = place.zoom {
            args = args.with("zoom", zoom);
            if let Some(space) = &place.zoom_space {
                args = args.with("zoom_space", space.as_str());
            }
        }
        if args == Args::none() {
            return Err(self.refuse("the place has no numbers"));
        }
        self.make(Op::AbsoluteMove, args, Purpose::Use)
    }

    /// Has the dome remember where it points now. With the mark of a preset it
    /// has, that one is written over; without one it makes a new one and
    /// answers with its mark.
    pub fn save(&self, name: Option<&str>, over: Option<&str>) -> Result<Request, Unasked> {
        let mut args = Args::none();
        if let Some(name) = name {
            args = args.with("name", name);
        }
        if let Some(preset) = over {
            args = args.with("preset", preset);
        }
        self.make(Op::SetPreset, args, Purpose::Change)
    }

    /// Has the dome forget a preset.
    pub fn forget(&self, preset: &str) -> Result<Request, Unasked> {
        let args = Args::none().with("preset", preset);
        self.make(Op::RemovePreset, args, Purpose::Change)
    }

    fn order(&self, speed: Speed, lasts: Duration) -> Result<Push, Unasked> {
        let ends_after = self.ends_after(lasts);
        let mut args = Args::none().lasting("for_s", ends_after);
        if self.turns {
            args = args
                .with("pan", laid(speed.pan, &self.across))
                .with("tilt", laid(speed.tilt, &self.up));
        }
        if self.zooms {
            args = args.with("zoom", laid(speed.zoom, &self.closer));
        }
        Ok(Push {
            request: self.make(Op::ContinuousMove, args, Purpose::Use)?,
            ends_after,
        })
    }

    /// When a move ends: as asked, laid into what the device takes. In whole
    /// seconds, because a device that misreads `PT0.5S` does not say so, it
    /// turns.
    fn ends_after(&self, asked: Duration) -> Duration {
        let mut seconds = asked.min(LONGEST).as_secs_f64().ceil().max(1.0);
        if let Some(takes) = &self.lasts {
            // The least first: a device that takes nothing under five seconds
            // gets five, and a stop when the key goes up.
            seconds = seconds.min(takes.max).max(takes.min.ceil().min(takes.max));
        }
        Duration::from_secs_f64(seconds)
    }

    fn make(&self, op: Op, args: Args, purpose: Purpose) -> Result<Request, Unasked> {
        question(
            op,
            &args.with("profile", self.profile.as_str()),
            purpose,
            None,
        )
    }

    fn refuse(&self, why: impl Into<String>) -> Unasked {
        Unasked::refused("the dome", why)
    }
}

/// A speed from -1 to 1 on the device's own scale.
fn laid(speed: f64, scale: &Span) -> f64 {
    if speed >= 0.0 {
        speed * scale.max
    } else if scale.min < 0.0 {
        -speed * scale.min
    } else {
        // It told only how fast, and means the same the other way.
        speed * scale.max
    }
}

/// The scale every dome has to know.
fn plain() -> Span {
    Span {
        min: -1.0,
        max: 1.0,
        only: Vec::new(),
    }
}

/// Out of the several scales a motor may have, the one its orders are read by
/// when they do not name one: the one the profile sets, else the plain one.
fn scale<'e>(spaces: &'e Element, name: &str, set: Option<&str>) -> Option<&'e Element> {
    let all = || spaces.each(name);
    all()
        .find(|space| set.is_some() && space.said("URI") == set)
        .or_else(|| {
            all().find(|space| {
                let uri = space.said("URI").unwrap_or("");
                uri.ends_with("/VelocityGenericSpace")
            })
        })
        .or_else(|| all().next())
}

fn dome(profile: &str, config: Option<&Element>, options: Option<&Element>) -> Dome {
    let options = options.map(|answer| answer.find("PTZConfigurationOptions").unwrap_or(answer));
    let spaces = options.and_then(|options| options.child("Spaces"));
    let set = |name: &str| config.and_then(|config| config.said(name));
    let turn = spaces.and_then(|spaces| {
        scale(
            spaces,
            "ContinuousPanTiltVelocitySpace",
            set("DefaultContinuousPanTiltVelocitySpace"),
        )
    });
    let zoom = spaces.and_then(|spaces| {
        scale(
            spaces,
            "ContinuousZoomVelocitySpace",
            set("DefaultContinuousZoomVelocitySpace"),
        )
    });
    let range = |space: Option<&Element>, name: &str| {
        span(space.and_then(|space| space.child(name))).unwrap_or_else(plain)
    };
    Dome {
        profile: profile.to_owned(),
        turns: spaces.is_none() || turn.is_some(),
        zooms: spaces.is_none() || zoom.is_some(),
        finds_back: spaces.is_some_and(|spaces| {
            spaces.child("AbsolutePanTiltPositionSpace").is_some()
                || spaces.child("AbsoluteZoomPositionSpace").is_some()
        }),
        lasts: options
            .and_then(|options| options.child("PTZTimeout"))
            .and_then(lasts),
        unsure: spaces.is_none(),
        across: range(turn, "XRange"),
        up: range(turn, "YRange"),
        closer: range(zoom, "XRange"),
    }
}

fn lasts(range: &Element) -> Option<Span> {
    let part = |name: &str| Some(read_lasting(range.said(name)?)?.as_secs_f64());
    let (min, max) = (part("Min")?, part("Max")?);
    // Nothing under a second is a range anybody could steer in.
    (max >= 1.0 && min <= max).then(|| Span {
        min,
        max,
        only: Vec::new(),
    })
}

fn place(vector: &Element) -> Option<Place> {
    let number = |path: &str, name: &str| -> Option<f64> {
        let number: f64 = vector.child(path)?.attribute(name)?.trim().parse().ok()?;
        number.is_finite().then_some(number)
    };
    let space = |path: &str| {
        let space = vector.child(path)?.attribute("space")?;
        (!space.is_empty()).then(|| space.to_owned())
    };
    let place = Place {
        x: number("PanTilt", "x"),
        y: number("PanTilt", "y"),
        space: space("PanTilt"),
        zoom: number("Zoom", "x"),
        zoom_space: space("Zoom"),
    };
    (place.x.is_some() || place.zoom.is_some()).then_some(place)
}

pub(crate) fn presets(answer: &Element) -> Vec<Preset> {
    answer
        .each("Preset")
        // One without a mark cannot be gone to.
        .filter_map(|preset| {
            Some(Preset {
                number: preset
                    .attribute("token")
                    .filter(|token| !token.is_empty())?
                    .to_owned(),
                name: preset.said("Name").map(str::to_owned),
                place: preset.child("PTZPosition").and_then(place),
            })
        })
        .collect()
}

/// `IDLE`, `MOVING`, `UNKNOWN`.
fn moves(word: &str) -> Option<bool> {
    match word.to_ascii_uppercase().as_str() {
        "IDLE" => Some(false),
        "MOVING" => Some(true),
        _ => None,
    }
}

pub(crate) fn pointing(answer: &Element) -> Pointing {
    let told = answer.child("PTZStatus").unwrap_or(answer);
    let axes: Vec<Option<bool>> = ["PanTilt", "Zoom"]
        .iter()
        .filter_map(|axis| told.said(&format!("MoveStatus/{axis}")).map(moves))
        .collect();
    let stands = if axes.contains(&Some(true)) {
        Some(false)
    } else if axes.is_empty() || axes.contains(&None) {
        None
    } else {
        Some(true)
    };
    Pointing {
        place: told.child("Position").and_then(place),
        stands,
        trouble: trouble(told),
    }
}

/// Some fill the place for an error with a word for "none".
fn trouble(told: &Element) -> Option<String> {
    let words = told.said("Error")?;
    let none = ["none", "no error", "ok", "noerror", "0"];
    (!none.contains(&words.to_ascii_lowercase().as_str())).then(|| words.to_owned())
}

/// The motor of a lens's focus.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FocusMotor {
    /// The lens, by the device's own mark.
    pub source: String,
    /// The places it can be put to, in the device's own numbers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub places: Option<Span>,
    /// How far one step may go.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<Span>,
    /// How fast it can run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speeds: Option<Span>,
    /// `true` when the camera focuses by itself, and may undo the next moment
    /// what a hand did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by_itself: Option<bool>,
}

/// A run of the focus and what ends it. The standard gives this move no end of
/// its own, so the two are never apart.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub start: Request,
    pub stop: Request,
}

/// Where the focus stands. Written down before it is moved by hand, it can be
/// put back there.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FocusAt {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stands: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trouble: Option<String>,
}

impl FocusMotor {
    /// One step, from -1 to 1 of the widest the device takes. Which of the two
    /// is nearer the standard does not say.
    pub fn step(&self, by: f64) -> Result<Request, Unasked> {
        let Some(steps) = &self.steps else {
            return Err(Unasked::refused(
                "the focus",
                if self.speeds.is_some() {
                    "takes no single steps, it only runs until it is stopped"
                } else {
                    "takes no single steps"
                },
            ));
        };
        self.within(by)?;
        self.go("by", laid(by, steps))
    }

    /// Runs, from -1 to 1 of the highest speed, until it is stopped.
    pub fn run(&self, speed: f64) -> Result<Run, Unasked> {
        let Some(speeds) = &self.speeds else {
            return Err(Unasked::refused("the focus", "does not run"));
        };
        self.within(speed)?;
        Ok(Run {
            start: self.go("speed", laid(speed, speeds))?,
            stop: self.stop()?,
        })
    }

    pub fn stop(&self) -> Result<Request, Unasked> {
        let args = Args::none().with("source", self.source.as_str());
        question(Op::StopFocus, &args, Purpose::Use, None)
    }

    /// To a place, in the device's own numbers, as [`FocusAt`] had it.
    pub fn put(&self, place: f64) -> Result<Request, Unasked> {
        match &self.places {
            None => Err(Unasked::refused(
                "the focus",
                "cannot be put to a place by its number",
            )),
            Some(places) if !places.holds(place) => Err(Unasked::refused(
                "the focus",
                format!("goes from {}, and not to {place}", places.says()),
            )),
            Some(_) => self.go("to", place),
        }
    }

    fn within(&self, part: f64) -> Result<(), Unasked> {
        if part != 0.0 && (-1.0..=1.0).contains(&part) {
            return Ok(());
        }
        Err(Unasked::refused(
            "the focus",
            "is moved by a part of its way, from -1 to 1 and not 0",
        ))
    }

    fn go(&self, how: &str, number: f64) -> Result<Request, Unasked> {
        let args = Args::none()
            .with("source", self.source.as_str())
            .with(how, number);
        question(Op::Move, &args, Purpose::Use, None)
    }
}

pub(crate) fn focus_at(answer: &Element) -> FocusAt {
    // Which of the elements around it a device leaves out is its own affair.
    let told = answer
        .at("Status/FocusStatus20")
        .or_else(|| answer.child("Status"))
        .unwrap_or(answer);
    FocusAt {
        place: told
            .said("Position")
            .and_then(|place| place.parse().ok())
            .filter(|place: &f64| place.is_finite()),
        stands: told.said("MoveStatus").and_then(moves).map(|moves| !moves),
        trouble: trouble(told),
    }
}

impl Device {
    /// The dome behind a lens. The answer stays the same until the device is
    /// set up anew, so it may be kept.
    pub async fn dome(&self, number: u32) -> Result<Dome, Failure> {
        if !self.has(Service::Ptz).await? {
            return Err(self.lacks(Service::Ptz));
        }
        let lenses = self.lenses().await?;
        let source = lens(&lenses, number)?;
        let (_, answer) = self.media(Op::GetProfiles2, Args::none()).await?;
        let found = answer.each("Profiles").find_map(|profile| {
            let part = |old: &str, new: &str| {
                profile
                    .child(old)
                    .or_else(|| profile.at(&format!("Configurations/{new}")))
            };
            let shows = part("VideoSourceConfiguration", "VideoSource")
                .and_then(|picture| picture.said("SourceToken"));
            let dome = part("PTZConfiguration", "PTZ")?;
            // Without a word about the lens it can only be the one there is.
            let is_own = shows.is_none_or(|shows| shows == source.name);
            is_own.then_some(())?;
            Some((profile.attribute("token")?.to_owned(), dome.clone()))
        });
        let Some((profile, config)) = found else {
            return Err(Failure::Absent(format!("lens {number} has no dome")));
        };
        let options = match config.attribute("token") {
            Some(token) => {
                let args = Args::none().with("configuration", token);
                self.answer(Op::GetPtzOptions, args, Purpose::Read).await
            }
            None => Err(Failure::Absent("it has no mark".to_owned())),
        };
        match options {
            Ok(options) => Ok(dome(&profile, Some(&config), Some(&options))),
            // It answered, only not this; it can be moved all the same.
            // A line that broke, or a login, has told nothing about the motor.
            Err(Failure::Absent(_) | Failure::NotAllowed { .. }) => {
                Ok(dome(&profile, Some(&config), None))
            }
            Err(Failure::Fault(fault)) if fault.kind != Kind::NeedsLogin => {
                Ok(dome(&profile, Some(&config), None))
            }
            Err(failure) => Err(failure),
        }
    }

    /// Where the dome points now.
    pub async fn pointing(&self, dome: &Dome) -> Result<Pointing, Failure> {
        let args = Args::none().with("profile", dome.profile.as_str());
        let answer = self.answer(Op::GetPtzStatus, args, Purpose::Read).await?;
        Ok(pointing(&answer))
    }

    /// The places the dome remembers, in the device's order.
    pub async fn presets(&self, dome: &Dome) -> Result<Vec<Preset>, Failure> {
        let args = Args::none().with("profile", dome.profile.as_str());
        let answer = self.answer(Op::GetPresets, args, Purpose::Read).await?;
        Ok(presets(&answer))
    }

    /// The motor of a lens's focus.
    pub async fn focus_motor(&self, number: u32) -> Result<FocusMotor, Failure> {
        if !self.has(Service::Imaging).await? {
            return Err(self.lacks(Service::Imaging));
        }
        let lenses = self.lenses().await?;
        let source = &lens(&lenses, number)?.name;
        let args = || Args::none().with("source", source.as_str());
        let answer = self
            .answer(Op::GetMoveOptions, args(), Purpose::Read)
            .await?;
        let range = |path: &str| span(answer.at(&format!("MoveOptions/{path}")));
        let motor = FocusMotor {
            source: source.clone(),
            places: range("Absolute/Position"),
            steps: range("Relative/Distance"),
            speeds: range("Continuous/Speed"),
            by_itself: None,
        };
        if motor.places.is_none() && motor.steps.is_none() && motor.speeds.is_none() {
            return Err(Failure::Absent(format!(
                "the focus of lens {number} has no motor"
            )));
        }
        // A hand on the focus is worth little while the camera has its own;
        // not to know it is no reason to do without the motor.
        let settings = self
            .answer(Op::GetImagingSettings, args(), Purpose::Read)
            .await;
        let by_itself = settings.ok().and_then(|settings| {
            let mode = settings.said("ImagingSettings/Focus/AutoFocusMode")?;
            Some(mode.eq_ignore_ascii_case("AUTO"))
        });
        Ok(FocusMotor { by_itself, ..motor })
    }

    /// Where the focus stands now.
    pub async fn focus_at(&self, motor: &FocusMotor) -> Result<FocusAt, Failure> {
        let args = Args::none().with("source", motor.source.as_str());
        let answer = self.answer(Op::GetFocusStatus, args, Purpose::Read).await?;
        Ok(focus_at(&answer))
    }
}
