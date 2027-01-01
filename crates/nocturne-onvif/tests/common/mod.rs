//! A device made of answers: it says what it was told to say, checks the login
//! the way a camera does, and writes down everything it was asked.
#![allow(dead_code)] // every test file uses another part of it

pub mod shelf;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, TimeDelta, TimeZone, Utc};
use nocturne_onvif::{
    Address, Call, Fill, NoAnswer, Now, Op, Reached, Reply, Request, Secrets, Sign, Token, xml,
};
use zeroize::Zeroizing;

pub const USER: &str = "operator";
pub const PASSWORD: &str = "Right & <proper> \"one\"";

/// An answer other projects recorded.
pub fn recorded(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/recorded/{name}.xml", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|why| panic!("{path}: {why}"))
}

/// An answer written here, in the words of the schema.
pub fn message(inside: &str) -> Vec<u8> {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
         <s:Envelope xmlns:s=\"http://www.w3.org/2003/05/soap-envelope\" \
         xmlns:tt=\"http://www.onvif.org/ver10/schema\" \
         xmlns:tds=\"http://www.onvif.org/ver10/device/wsdl\" \
         xmlns:trt=\"http://www.onvif.org/ver10/media/wsdl\" \
         xmlns:tr2=\"http://www.onvif.org/ver20/media/wsdl\" \
         xmlns:timg=\"http://www.onvif.org/ver20/imaging/wsdl\" \
         xmlns:tptz=\"http://www.onvif.org/ver20/ptz/wsdl\" \
         xmlns:tev=\"http://www.onvif.org/ver10/events/wsdl\" \
         xmlns:tse=\"http://www.onvif.org/ver10/search/wsdl\" \
         xmlns:wsnt=\"http://docs.oasis-open.org/wsn/b-2\" \
         xmlns:wsa=\"http://www.w3.org/2005/08/addressing\" \
         xmlns:ter=\"http://www.onvif.org/ver10/error\">\
         <s:Body>{inside}</s:Body></s:Envelope>"
    )
    .into_bytes()
}

pub fn fault(code: &str, said: &str) -> Vec<u8> {
    message(&format!(
        "<s:Fault><s:Code><s:Value>s:Sender</s:Value><s:Subcode><s:Value>ter:{code}</s:Value>\
         </s:Subcode></s:Code><s:Reason><s:Text xml:lang=\"en\">{said}</s:Text></s:Reason></s:Fault>"
    ))
}

/// How the device checks who asks.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Login {
    /// By nothing at all.
    Open,
    Digest,
    Token,
    Basic,
}

/// One question as it arrived.
#[derive(Clone, Debug)]
pub struct Asked {
    pub op: Op,
    pub host: String,
    pub port: u16,
    pub tls: bool,
    pub path: String,
    pub signed: &'static str,
    pub bytes: String,
    /// What the camera's clock showed.
    pub now: DateTime<Utc>,
}

impl Asked {
    /// The element in the body of the message.
    pub fn body(&self) -> xml::Element {
        let envelope = xml::read(self.bytes.as_bytes()).unwrap();
        let body = envelope.child("Body").unwrap();
        body.elements().next().unwrap().clone()
    }
}

pub type Said = Result<(u16, Vec<u8>), NoAnswer>;
type Script = Box<dyn FnMut(&Asked) -> Option<Said> + Send>;

pub struct Camera {
    reached: Mutex<Reached>,
    state: Mutex<State>,
}

pub struct State {
    pub login: Login,
    /// What the device takes.
    pub password: String,
    /// A device that wants the digest offers the bare password too, and first.
    pub offers_both: bool,
    /// Where an answer with a 302 leads.
    pub leads_to: Option<String>,
    /// What we believe.
    pub ours: Option<String>,
    /// The camera's clock less ours.
    pub off: TimeDelta,
    /// Somebody set our own clock by this much.
    pub our_step: TimeDelta,
    /// What is added to our stopwatch and our clock.
    pub gone: Duration,
    pub answers: HashMap<Op, Said>,
    /// A question for news is held as long as it may be.
    pub holds: bool,
    /// How long every answer takes.
    pub takes: Duration,
    script: Option<Script>,
    pub secrets: HashMap<String, String>,
    pub asked: Vec<Asked>,
}

/// When every test begins.
pub fn start() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 25, 9, 30, 0).unwrap()
}

impl Camera {
    /// At 192.0.2.14, port 80, like the list of services that was recorded.
    pub fn new(login: Login) -> Arc<Camera> {
        Camera::at(login, Reached::new(false, "192.0.2.14", 80))
    }

    pub fn at(login: Login, reached: Reached) -> Arc<Camera> {
        let camera = Arc::new(Camera {
            reached: Mutex::new(reached),
            state: Mutex::new(State {
                login,
                password: PASSWORD.to_owned(),
                offers_both: false,
                leads_to: None,
                ours: Some(PASSWORD.to_owned()),
                off: TimeDelta::zero(),
                our_step: TimeDelta::zero(),
                gone: Duration::ZERO,
                answers: HashMap::new(),
                holds: false,
                takes: Duration::ZERO,
                script: None,
                secrets: HashMap::new(),
                asked: Vec::new(),
            }),
        });
        camera.says(Op::GetServices, recorded("services"));
        camera
    }

    pub fn with<T>(&self, change: impl FnOnce(&mut State) -> T) -> T {
        change(&mut self.state.lock().unwrap())
    }

    pub fn moved_to(&self, host: &str) {
        self.reached.lock().unwrap().host = host.to_owned();
    }

    pub fn from(&self, ip: &str) {
        self.reached.lock().unwrap().from = Some(ip.parse().unwrap());
    }

    pub fn says(&self, op: Op, body: Vec<u8>) {
        self.with(|state| state.answers.insert(op, Ok((200, body))));
    }

    pub fn says_nothing(&self, op: Op, why: NoAnswer) {
        self.with(|state| state.answers.insert(op, Err(why)));
    }

    /// Asked before everything else; `None` leaves it to the rest.
    pub fn script(&self, script: impl FnMut(&Asked) -> Option<Said> + Send + 'static) {
        self.with(|state| state.script = Some(Box::new(script)));
    }

    /// Time goes by, on our side and on the camera's.
    pub fn wait(&self, time: Duration) {
        self.with(|state| state.gone += time);
    }

    pub fn asked(&self) -> Vec<Asked> {
        self.with(|state| state.asked.clone())
    }

    pub fn forget(&self) {
        self.with(|state| state.asked.clear());
    }

    pub fn ops(&self) -> Vec<Op> {
        self.asked().iter().map(|asked| asked.op).collect()
    }

    /// The questions of this kind, as they arrived.
    pub fn got(&self, op: Op) -> Vec<Asked> {
        self.asked().into_iter().filter(|a| a.op == op).collect()
    }
}

fn clock(now: DateTime<Utc>) -> Vec<u8> {
    let now = now.format(
        "<tt:Time><tt:Hour>%-H</tt:Hour><tt:Minute>%-M</tt:Minute><tt:Second>%-S</tt:Second></tt:Time>\
         <tt:Date><tt:Year>%Y</tt:Year><tt:Month>%-m</tt:Month><tt:Day>%-d</tt:Day></tt:Date>",
    );
    message(&format!(
        "<tds:GetSystemDateAndTimeResponse><tds:SystemDateAndTime>\
         <tt:DateTimeType>Manual</tt:DateTimeType><tt:DaylightSavings>false</tt:DaylightSavings>\
         <tt:TimeZone><tt:TZ>CET-1</tt:TZ></tt:TimeZone>\
         <tt:UTCDateTime>{now}</tt:UTCDateTime>\
         </tds:SystemDateAndTime></tds:GetSystemDateAndTimeResponse>"
    ))
}

/// Takes the token of a message apart and looks whether it is right now.
fn token_is_good(envelope: &xml::Element, password: &str, now: DateTime<Utc>) -> bool {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use sha1::{Digest, Sha1};
    let Some(token) = envelope.at("Header/Security/UsernameToken") else {
        return false;
    };
    let said = |name: &str| token.said(name).unwrap_or("").to_owned();
    let mut sha = Sha1::new();
    sha.update(STANDARD.decode(said("Nonce")).unwrap_or_default());
    sha.update(said("Created").as_bytes());
    sha.update(password.as_bytes());
    let created = nocturne_onvif::read_moment(&said("Created")).unwrap();
    said("Username") == USER
        && said("Password") == STANDARD.encode(sha.finalize())
        && (created - now).abs() <= TimeDelta::seconds(5)
}

#[async_trait]
impl Call for Camera {
    fn reached(&self) -> Reached {
        self.reached.lock().unwrap().clone()
    }

    fn now(&self) -> Now {
        self.with(|state| Now {
            utc: start() + state.gone + state.our_step,
            steady: Duration::from_secs(1000) + state.gone,
        })
    }

    async fn call(&self, to: &Address, ask: &Request) -> Result<Reply, NoAnswer> {
        // Two questions that start together do meet, as they would outside.
        tokio::task::yield_now().await;
        let now = self.now();
        let mut state = self.state.lock().unwrap();
        let state = &mut *state;
        let secrets = state.secrets.clone();
        let secret = move |name: &str| secrets.get(name).map(|s| Zeroizing::new(s.clone()));
        let body = ask.bytes(&Fill {
            secret: &secret,
            now: now.utc,
            message: [7; 16],
        })?;
        let envelope = xml::read(body.as_bytes()).expect("we write what we can read");
        let signed = match ask.sign() {
            Sign::Nothing => "",
            Sign::Http => "digest",
            Sign::Token(_) => "token",
        };
        let camera_now = now.utc + state.off;
        let asked = Asked {
            op: ask.op(),
            host: to.host().to_owned(),
            port: to.port(),
            tls: to.scheme() == "https",
            path: to.path().to_owned(),
            signed,
            bytes: String::from_utf8(body.as_bytes().to_vec()).unwrap(),
            now: camera_now,
        };
        state.asked.push(asked.clone());
        state.gone += state.takes;

        // What whoever carries the questions has to do with such a device.
        if signed == "digest" && state.login == Login::Basic {
            state.asked.pop();
            return Err(NoAnswer::OnlyBasic);
        }
        if signed == "digest" && state.ours.is_none() {
            state.asked.pop();
            return Err(NoAnswer::NoLogin);
        }
        let ours = state.ours.clone().unwrap_or_default();
        let mut went_out = body.secrets().clone();
        if signed == "digest" {
            went_out.add(&ours);
        }
        let reply = |status: u16, challenges: &[&str], body: Vec<u8>| Reply {
            status,
            challenges: challenges.iter().map(|c| (*c).to_owned()).collect(),
            location: state.leads_to.clone().filter(|_| status == 302),
            body,
            secrets: went_out.clone(),
        };
        let let_in = ask.op().is_open()
            || match (state.login, signed) {
                (Login::Open, _) => true,
                (Login::Digest, "digest") => ours == state.password,
                (Login::Token, "token") => token_is_good(&envelope, &state.password, camera_now),
                _ => false,
            };
        if !let_in {
            return Ok(match state.login {
                Login::Digest if state.offers_both => reply(
                    401,
                    &["Basic realm=\"cam\"", "Digest realm=\"cam\", nonce=\"abc\""],
                    Vec::new(),
                ),
                Login::Digest => reply(
                    401,
                    &["Digest realm=\"cam\", nonce=\"abc\", qop=\"auth\""],
                    Vec::new(),
                ),
                Login::Basic => reply(401, &["Basic realm=\"cam\""], Vec::new()),
                _ => reply(400, &[], fault("NotAuthorized", "Sender not authorized")),
            });
        }
        let said = state.script.as_mut().and_then(|script| script(&asked));
        if state.holds
            && asked.op == Op::PullMessages
            && let Some(wait) = asked.body().said("Timeout")
        {
            state.gone += nocturne_onvif::read_lasting(wait).unwrap();
        }
        if let Some(said) = said {
            return said.map(|(status, body)| reply(status, &[], body));
        }
        match state.answers.get(&ask.op()) {
            Some(said) => said.clone().map(|(status, body)| reply(status, &[], body)),
            None if ask.op() == Op::GetSystemDateAndTime => Ok(reply(200, &[], clock(camera_now))),
            None => Ok(reply(
                400,
                &[],
                fault("ActionNotSupported", "Optional Action Not Implemented"),
            )),
        }
    }

    async fn token(&self, created: DateTime<Utc>) -> Option<Token> {
        let ours = self.with(|state| state.ours.clone())?;
        Some(Token::new(USER, &ours, created))
    }
}

pub fn secrets(all: &[&str]) -> Secrets {
    all.iter().fold(Secrets::none(), |all, one| all.with(one))
}

/// Which question each recorded answer answers.
pub const RECORDED: &[(&str, Op)] = &[
    ("axis_p3818_capabilities", Op::GetCapabilities),
    ("axis_p3818_clock", Op::GetSystemDateAndTime),
    ("axis_p3818_imaging", Op::GetImagingSettings),
    ("axis_p3818_information", Op::GetDeviceInformation),
    ("axis_p3818_profiles", Op::GetProfiles),
    ("axis_p3818_still", Op::GetSnapshotUri),
    ("axis_p3818_stream", Op::GetStreamUri),
    ("bosch_autodome_capabilities", Op::GetCapabilities),
    ("bosch_autodome_clock", Op::GetSystemDateAndTime),
    ("bosch_autodome_imaging", Op::GetImagingSettings),
    ("bosch_autodome_information", Op::GetDeviceInformation),
    ("bosch_autodome_presets", Op::GetPresets),
    ("bosch_autodome_profiles", Op::GetProfiles),
    ("bosch_autodome_status", Op::GetPtzStatus),
    ("bosch_autodome_stream", Op::GetStreamUri),
    ("clock_bom", Op::GetSystemDateAndTime),
    ("encoder_options", Op::GetVideoEncoderConfigurationOptions),
    ("encoder_options2", Op::GetVideoEncoderConfigurationOptions2),
    ("events", Op::PullMessages),
    ("events_begun", Op::FindEvents),
    ("nodes", Op::GetNodes),
    ("ntp", Op::GetNTP),
    ("ntp_set", Op::SetNTP),
    ("osd_created", Op::CreateOSD),
    ("osd_options", Op::GetOSDOptions),
    ("osds", Op::GetOSDs),
    ("picture2", Op::GetVideoSourceConfigurations2),
    ("protocols", Op::GetNetworkProtocols),
    ("ptz_status", Op::GetPtzStatus),
    ("recording_summary", Op::GetRecordingSummary),
    ("recordings", Op::GetRecordingSearchResults),
    ("recordings_begun", Op::FindRecordings),
    ("reolink_trackmix_capabilities", Op::GetCapabilities),
    ("reolink_trackmix_clock", Op::GetSystemDateAndTime),
    ("reolink_trackmix_imaging", Op::GetImagingSettings),
    ("reolink_trackmix_information", Op::GetDeviceInformation),
    ("reolink_trackmix_presets", Op::GetPresets),
    ("reolink_trackmix_profiles", Op::GetProfiles),
    ("reolink_trackmix_status", Op::GetPtzStatus),
    ("replay", Op::GetReplayUri),
    ("services", Op::GetServices),
];
