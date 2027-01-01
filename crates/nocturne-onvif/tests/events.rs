//! What a device tells by itself: pull points that live for a while only, and
//! the same thing said in other words by every maker.

mod common;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use chrono::{DateTime, TimeDelta, Utc};
use common::*;
use nocturne_onvif::{
    Device, Event, Failure, Heard, Listening, Marks, Names, NoAnswer, Op, Reached, What, Word,
    answer, read_lasting,
};
use pretty_assertions::assert_eq;

fn bare(name: &str) -> String {
    String::from_utf8(recorded(name)).unwrap()
}

/// The part of a camera that tells news: one pull point, which is gone the
/// moment its time is over.
struct Pull {
    ends: Option<DateTime<Utc>>,
    /// The longest life it gives, whatever it is asked for.
    gives: TimeDelta,
    renews: bool,
    /// A question for news prolongs it by its own time, as the standard says.
    asking_prolongs: bool,
    /// Whether it writes its two moments into its answers.
    says_its_times: bool,
    news: Vec<String>,
}

impl Default for Pull {
    fn default() -> Pull {
        Pull {
            ends: None,
            gives: TimeDelta::hours(1),
            renews: true,
            asking_prolongs: false,
            says_its_times: true,
            news: Vec::new(),
        }
    }
}

impl Pull {
    fn times(&self, now: DateTime<Utc>, space: &str) -> String {
        match (self.says_its_times, self.ends) {
            (true, Some(ends)) => format!(
                "<{space}:CurrentTime>{}</{space}:CurrentTime>\
                 <{space}:TerminationTime>{}</{space}:TerminationTime>",
                now.to_rfc3339(),
                ends.to_rfc3339()
            ),
            _ => String::new(),
        }
    }

    fn answer(&mut self, asked: &Asked) -> Option<Said> {
        let now = asked.now;
        let lasting = |name: &str| {
            let text = asked.body().said(name).unwrap().to_owned();
            TimeDelta::from_std(read_lasting(&text).unwrap()).unwrap()
        };
        let gone = Some(Ok((400, fault("InvalidArgVal", "no such subscription"))));
        let of_ours = matches!(
            asked.op,
            Op::PullMessages | Op::Renew | Op::Unsubscribe | Op::SyncPullPoint
        );
        if of_ours {
            assert_eq!(asked.path, "/onvif/Subscription?Idx=5", "{:?}", asked.op);
            // Every device of this kind wants to know which one is meant.
            assert!(
                asked
                    .bytes
                    .contains(">http://192.0.2.14/onvif/Subscription?Idx=5</")
            );
            if self.ends.is_none_or(|ends| ends < now) {
                return gone;
            }
        }
        let inside = match asked.op {
            Op::PullPoint => {
                self.ends = Some(now + lasting("InitialTerminationTime").min(self.gives));
                format!(
                    "<tev:CreatePullPointSubscriptionResponse><tev:SubscriptionReference>\
                     <wsa:Address>http://192.0.2.14/onvif/Subscription?Idx=5</wsa:Address>\
                     </tev:SubscriptionReference>{}</tev:CreatePullPointSubscriptionResponse>",
                    self.times(now, "wsnt")
                )
            }
            Op::Renew if !self.renews => {
                return Some(Ok((400, fault("ActionNotSupported", "no renewal"))));
            }
            Op::Renew => {
                self.ends = Some(now + lasting("TerminationTime").min(self.gives));
                format!(
                    "<wsnt:RenewResponse>{}</wsnt:RenewResponse>",
                    self.times(now, "wsnt")
                )
            }
            Op::PullMessages => {
                let wait = lasting("Timeout");
                if self.asking_prolongs {
                    self.ends = self.ends.max(Some(now + wait + TimeDelta::seconds(10)));
                }
                // It is gone while the question is held.
                if self.ends.is_none_or(|ends| ends < now + wait) {
                    return gone;
                }
                let news: String = self.news.drain(..).collect();
                let times = self.times(now + wait, "tev");
                format!("<tev:PullMessagesResponse>{times}{news}</tev:PullMessagesResponse>")
            }
            Op::Unsubscribe => {
                self.ends = None;
                "<wsnt:UnsubscribeResponse/>".to_owned()
            }
            Op::SyncPullPoint => "<tev:SetSynchronizationPointResponse/>".to_owned(),
            _ => return None,
        };
        Some(Ok((200, message(&inside))))
    }
}

async fn camera(pull: Pull) -> (Arc<Camera>, Arc<Mutex<Pull>>, Device) {
    let camera = Camera::new(Login::Open);
    let pull = Arc::new(Mutex::new(pull));
    let held = pull.clone();
    camera.script(move |asked| held.lock().unwrap().answer(asked));
    camera.with(|state| state.holds = true);
    let device = Device::meet(camera.clone()).await;
    camera.forget();
    (camera, pull, device)
}

async fn hear(device: &Device, listening: &mut Listening) -> Heard {
    let heard = device.hear(listening, &Names::standard()).await;
    heard.unwrap_or_else(|why| panic!("{why}"))
}

/// Cameras give what they like: an hour, half a minute, eight seconds. A pull
/// point that has ended has lost what happened since.
#[tokio::test]
async fn a_pull_point_is_renewed_before_it_ends() {
    let cases = [
        (3600, true, 7), // asked for two minutes and given them: now and then
        (30, true, 60),
        (8, true, 60),
        // It tells no times: what it was asked for is believed.
        (3600, false, 7),
    ];
    for (gives, says_its_times, at_most) in cases {
        let (camera, _, device) = camera(Pull {
            gives: TimeDelta::seconds(gives),
            says_its_times,
            ..Pull::default()
        })
        .await;
        let mut listening = device.listen().await.unwrap();
        for turn in 0..60 {
            hear(&device, &mut listening).await;
            if turn == 30 {
                // Somebody sets the camera's clock, and then ours.
                camera.with(|state| state.our_step = TimeDelta::days(-400));
            }
        }
        assert!(!listening.is_over());
        let renewed = camera.got(Op::Renew).len();
        assert!((1..=at_most).contains(&renewed), "{gives}: {renewed}");
        assert_eq!(
            camera.got(Op::PullPoint).len(),
            1,
            "one, for all of the time"
        );
    }
    // It asks for two minutes, and for ten seconds of waiting: a camera that
    // is silent for twenty is taken for gone.
    let (camera, pull, device) = self::camera(Pull::default()).await;
    let mut listening = device.listen().await.unwrap();
    let asked = camera.got(Op::PullPoint).remove(0).body();
    assert_eq!(asked.said("InitialTerminationTime"), Some("PT120S"));
    hear(&device, &mut listening).await;
    let asked = camera.got(Op::PullMessages).remove(0).body();
    assert_eq!(asked.said("Timeout"), Some("PT10S"));
    assert!(camera.got(Op::Renew).is_empty());
    // And it is ended, or the next one may find no room.
    device.hang_up(&listening).await.unwrap();
    assert_eq!(pull.lock().unwrap().ends, None);
}

#[tokio::test]
async fn a_device_that_cannot_renew_is_kept_awake_by_asking() {
    let (camera, pull, device) = camera(Pull {
        gives: TimeDelta::seconds(30),
        renews: false,
        asking_prolongs: true,
        ..Pull::default()
    })
    .await;
    let mut listening = device.listen().await.unwrap();
    for _ in 0..30 {
        hear(&device, &mut listening).await;
    }
    assert_eq!(
        camera.got(Op::Renew).len(),
        1,
        "a clear no is not asked again"
    );
    assert!(!listening.is_over());
    // Gone all the same: then it says so, and only a new one helps.
    pull.lock().unwrap().ends = None;
    let why = device
        .hear(&mut listening, &Names::standard())
        .await
        .unwrap_err();
    assert_eq!(why.word(), Word::Refused);
    assert!(listening.is_over());
}

/// What happened while nobody could ask is asked for: first that it is still
/// there, then how everything stands.
#[tokio::test]
async fn after_a_broken_line_the_device_says_again_how_things_stand() {
    let (camera, pull, device) = camera(Pull::default()).await;
    let mut listening = device.listen().await.unwrap();
    hear(&device, &mut listening).await;
    let last = listening.last;
    let held = pull.clone();
    camera.script(|_| Some(Err(NoAnswer::Timeout)));
    let why = device
        .hear(&mut listening, &Names::standard())
        .await
        .unwrap_err();
    assert_eq!(why.word(), Word::Timeout);
    assert!(!listening.is_over());
    assert_eq!(listening.last, last, "since then nobody listened");

    camera.script(move |asked| held.lock().unwrap().answer(asked));
    camera.forget();
    hear(&device, &mut listening).await;
    assert_eq!(
        camera.ops(),
        [Op::Renew, Op::SyncPullPoint, Op::PullMessages]
    );
    assert!(listening.last > last);
    camera.forget();
    hear(&device, &mut listening).await;
    assert_eq!(camera.ops(), [Op::PullMessages]);
}

/// Left behind by a program that broke off: ended after its next start by what
/// was kept of it, the marks a device put beside the address included.
#[tokio::test]
async fn one_that_was_left_behind_is_ended_later() {
    let camera = Camera::new(Login::Token);
    camera.says(Op::PullPoint, message(
        "<tev:CreatePullPointSubscriptionResponse><tev:SubscriptionReference>\
         <wsa:Address>http://192.0.2.14:8999/sub</wsa:Address>\
         <wsa:ReferenceParameters><m:Id xmlns:m=\"urn:maker\" kind=\"a&amp;b\">5 &lt; 6</m:Id></wsa:ReferenceParameters>\
         </tev:SubscriptionReference></tev:CreatePullPointSubscriptionResponse>",
    ));
    camera.says(Op::Unsubscribe, message("<wsnt:UnsubscribeResponse/>"));
    let device = Device::meet(camera.clone()).await;
    let kept = device.listen().await.unwrap().kept();
    assert!(!kept.contains(PASSWORD) && !kept.contains(USER), "{kept}");

    let device = Device::meet(camera.clone()).await;
    device.hang_up_old(&kept).await.unwrap();
    let asked = camera.got(Op::Unsubscribe).pop().unwrap();
    // The device opened another port for its news, and that one is asked.
    assert_eq!((asked.port, asked.path.as_str()), (8999, "/sub"));
    let header = nocturne_onvif::xml::read(asked.bytes.as_bytes()).unwrap();
    let id = header.at("Header/Id").unwrap();
    assert_eq!((id.space(), id.text()), ("urn:maker", "5 < 6"));
    assert_eq!(id.attribute("kind"), Some("a&b"));
    assert!(matches!(
        device
            .hang_up_old("<PullPoint at=\"http://203.0.113.9/sub\"/>")
            .await,
        Err(Failure::Elsewhere(_))
    ));
    assert!(device.hang_up_old("nonsense").await.is_err());
}

/// What is kept lies in the store, and some devices write the login of whoever
/// asks into every address they name.
#[tokio::test]
async fn what_is_kept_of_a_pull_point_holds_no_login() {
    let camera = Camera::new(Login::Digest);
    camera.with(|state| {
        state.password = "Gate-4711".to_owned();
        state.ours = Some("Gate-4711".to_owned());
    });
    camera.says(Op::PullPoint, message(
        "<tev:CreatePullPointSubscriptionResponse><tev:SubscriptionReference>\
         <wsa:Address>http://admin:other@192.0.2.14:8999/sub?n=5</wsa:Address><wsa:ReferenceParameters>\
         <m:Who xmlns:m=\"urn:maker\">operator:Gate-4711</m:Who></wsa:ReferenceParameters>\
         </tev:SubscriptionReference></tev:CreatePullPointSubscriptionResponse>",
    ));
    camera.says(Op::Unsubscribe, message("<wsnt:UnsubscribeResponse/>"));
    let device = Device::meet(camera.clone()).await;
    let kept = device.listen().await.unwrap().kept();
    assert!(!kept.contains("other") && !kept.contains("admin"), "{kept}");
    assert!(!kept.contains("Gate-4711"), "{kept}");
    device.hang_up_old(&kept).await.unwrap();
    let asked = camera.got(Op::Unsubscribe).pop().unwrap();
    assert_eq!((asked.port, asked.path.as_str()), (8999, "/sub?n=5"));
}

/// A device that marked its own parameter as one: marked twice it would be no
/// XML any more, and every question to the pull point would fail.
#[tokio::test]
async fn a_mark_the_device_set_itself_is_not_set_twice() {
    let camera = Camera::new(Login::Open);
    camera.says(Op::PullPoint, message(
        "<tev:CreatePullPointSubscriptionResponse><tev:SubscriptionReference>\
         <wsa:Address>http://192.0.2.14/sub</wsa:Address><wsa:ReferenceParameters>\
         <m:Id xmlns:m=\"urn:maker\" wsa:IsReferenceParameter=\"true\">5</m:Id></wsa:ReferenceParameters>\
         </tev:SubscriptionReference></tev:CreatePullPointSubscriptionResponse>",
    ));
    camera.says(Op::PullMessages, message("<tev:PullMessagesResponse/>"));
    let device = Device::meet(camera.clone()).await;
    let mut listening = device.listen().await.unwrap();
    hear(&device, &mut listening).await;
    let asked = camera.got(Op::PullMessages).remove(0).bytes;
    assert_eq!(asked.matches("IsReferenceParameter").count(), 1, "{asked}");
}

/// The device's answer as it was recorded, from another address than the one
/// it was reached at.
#[tokio::test]
async fn a_pull_point_elsewhere_is_never_asked() {
    for (host, fine) in [("192.168.88.108", true), ("192.0.2.14", false)] {
        let camera = Camera::at(Login::Open, Reached::new(false, host, 80));
        camera.with(|state| state.answers.remove(&Op::GetServices));
        camera.says(Op::GetCapabilities, message(&format!(
            "<tds:GetCapabilitiesResponse><tds:Capabilities><tt:Events>\
             <tt:XAddr>http://{host}/onvif/events</tt:XAddr></tt:Events></tds:Capabilities></tds:GetCapabilitiesResponse>"
        )));
        camera.says(Op::PullPoint, message(&bare("pull_point")));
        camera.says(Op::PullMessages, message(&bare("events_rs")));
        let device = Device::meet(camera.clone()).await;
        let listening = device.listen().await;
        if fine {
            let mut listening = listening.unwrap();
            let heard = hear(&device, &mut listening).await;
            assert_eq!(heard.events[0].what, Some(What::Motion));
            assert_eq!(heard.events[0].state, Some(false));
            assert_eq!(
                camera.got(Op::PullMessages)[0].path,
                "/onvif/Subscription?Idx=5"
            );
        } else {
            let why = listening.map(drop).unwrap_err();
            assert!(matches!(why, Failure::Elsewhere(_)), "{why}");
            assert!(why.to_string().contains("192.168.88.108"), "{why}");
        }
    }
}

fn note(topic: &str, becomes: &str, source: &[(&str, &str)], data: &[(&str, &str)]) -> String {
    let items = |all: &[(&str, &str)]| {
        all.iter()
            .map(|(name, value)| format!("<tt:SimpleItem Name=\"{name}\" Value=\"{value}\"/>"))
            .collect::<String>()
    };
    format!(
        "<wsnt:NotificationMessage xmlns:tns1=\"http://www.onvif.org/ver10/topics\">\
         <wsnt:Topic Dialect=\"http://www.onvif.org/ver10/tev/topicExpression/ConcreteSet\">{topic}</wsnt:Topic>\
         <wsnt:Message><tt:Message UtcTime=\"2026-12-25T09:30:01Z\" PropertyOperation=\"{becomes}\">\
         <tt:Source>{}</tt:Source><tt:Data>{}</tt:Data></tt:Message></wsnt:Message></wsnt:NotificationMessage>",
        items(source),
        items(data)
    )
}

/// All of it the way a program gets it: heard from a pull point.
async fn told(news: Vec<String>, names: &Names) -> Vec<Event> {
    let (_, _, device) = camera(Pull {
        news,
        ..Pull::default()
    })
    .await;
    let mut listening = device.listen().await.unwrap();
    device.hear(&mut listening, names).await.unwrap().events
}

/// Every device speaks one of the three, and which one cannot be told
/// beforehand.
#[tokio::test]
async fn motion_is_understood_in_three_dialects() {
    let dialects = [
        (
            "tns1:VideoSource/MotionAlarm",
            ("Source", "lens_1"),
            "State",
        ),
        (
            "tns1:RuleEngine/CellMotionDetector/Motion",
            ("VideoSourceConfigurationToken", "pic_1"),
            "IsMotion",
        ),
        (
            "tns1:RuleEngine/MotionRegionDetector/Motion",
            ("VideoSource", "lens_1"),
            "State",
        ),
        // The same with what devices do to it: another prefix, space around
        // it, the sign for "and everything below".
        (
            " x:RuleEngine/x:CellMotionDetector/Motion//. ",
            ("VideoSource", "lens_1"),
            "IsMotion",
        ),
    ];
    let marks = Marks::new(
        &serde_json::from_str::<Vec<_>>(
            r#"[{"number":1,"name":"lens_1"},{"number":2,"name":"lens_2"}]"#,
        )
        .unwrap(),
        &serde_json::from_str::<Vec<_>>(r#"[{"token":"p","lens":"lens_1","picture":"pic_1"}]"#)
            .unwrap(),
    );
    for (topic, source, value) in dialects {
        let all = told(
            [
                ("Initialized", "false"),
                ("Changed", "true"),
                ("Changed", "1"),
                ("Changed", "0"),
            ]
            .map(|(becomes, said)| note(topic, becomes, &[source], &[(value, said)]))
            .to_vec(),
            &Names::standard(),
        )
        .await;
        assert!(
            all.iter().all(|event| event.what == Some(What::Motion)),
            "{topic}"
        );
        let states: Vec<_> = all.iter().map(|event| event.state.unwrap()).collect();
        assert_eq!(states, [false, true, true, false], "{topic}");
        let standing: Vec<_> = all.iter().map(|event| event.standing).collect();
        assert_eq!(standing, [true, false, false, false], "{topic}");
        assert_eq!(marks.channel(&all[0]), Some(1), "{topic}");
        assert_eq!(all[0].at, Some(start() + TimeDelta::seconds(1)));
    }

    // One that does not say where. Of one lens it is that one; of two nobody
    // knows, and the gate is not shown for what moved in the yard.
    let topic = "tns1:VideoSource/MotionAlarm";
    let nowhere = vec![note(topic, "Changed", &[], &[("State", "true")])];
    let nowhere = told(nowhere, &Names::standard()).await.remove(0);
    assert_eq!(nowhere.what, Some(What::Motion));
    assert_eq!(marks.channel(&nowhere), None);
    let only = serde_json::from_str::<Vec<_>>(r#"[{"number":1,"name":"lens_1"}]"#).unwrap();
    assert_eq!(Marks::new(&only, &[]).channel(&nowhere), Some(1));
}

#[test]
fn recorded_news_come_out_in_our_words() {
    let told = answer(Op::PullMessages, &recorded("events")).unwrap();
    let all: Vec<Event> = serde_json::from_value(told).unwrap();
    let words: Vec<_> = all.iter().map(|e| (e.what, e.state)).collect();
    assert_eq!(
        words,
        [
            (Some(What::Input), Some(false)),
            (None, Some(false)),
            // "idle" is neither a yes nor a no.
            (None, None),
            (Some(What::Motion), Some(false)),
            (Some(What::Turned), Some(false)),
            (None, Some(false)),
            (Some(What::Motion), Some(false)),
        ]
    );
    assert!(all.iter().all(|event| event.standing));
    assert_eq!(all[1].relay(), Some(("0", false)));
    assert_eq!(all[0].relay(), None);
    // What we have no word for is there, by the device's own.
    assert_eq!(
        all[5].theirs,
        "tns1:VideoSource/ImageTooBlurry/AnalyticsService"
    );
    // With one lens and no word about which, it is that one; an input is none.
    let marks = Marks::new(
        &serde_json::from_str::<Vec<_>>(r#"[{"number":1,"name":"0"}]"#).unwrap(),
        &[],
    );
    assert_eq!(marks.channel(&all[3]), Some(1));
    assert_eq!(marks.channel(&all[0]), None);
}

#[tokio::test]
async fn persons_and_vehicles_come_from_the_list_of_what_is_in_sight() {
    let object = |classes: &str| {
        note(
            "tns1:RuleEngine/ObjectDetection/Object",
            "Changed",
            &[("VideoSource", "a")],
            &[("ClassTypes", classes)],
        )
    };
    let all = told(
        vec![
            object("Human Vehicle"),
            object("Vehical"),
            object(""),
            object("Animal"),
            object("humane"),
        ],
        &Names::standard(),
    )
    .await;
    let words: Vec<_> = all.iter().map(|e| (e.what, e.state)).collect();
    use What::{Person, Vehicle};
    assert_eq!(
        words,
        [
            (Some(Person), Some(true)),
            (Some(Vehicle), Some(true)),
            (Some(Person), Some(false)),
            (Some(Vehicle), Some(true)),
            (Some(Person), Some(false)),
            (Some(Vehicle), Some(false)),
            // An animal alone: whoever was there before is not any more.
            (None, None),
            (Some(Person), Some(false)),
            (Some(Vehicle), Some(false)),
            // A word nobody knows is no statement about the two.
            (None, None),
        ]
    );
}

/// A maker's own words come from a device type's file and never from here.
#[tokio::test]
async fn a_makers_own_topics_are_understood_by_what_its_file_says() {
    let topic = "tns1:RuleEngine/MyRuleDetector/PeopleDetect";
    let news = || {
        vec![note(
            topic,
            "Changed",
            &[("Source", "000")],
            &[("State", "true")],
        )]
    };
    let all = told(news(), &Names::standard()).await;
    assert_eq!((all[0].what, all[0].theirs.as_str()), (None, topic));
    let names = Names::standard().with("RuleEngine/MyRuleDetector/PeopleDetect", What::Person);
    assert_eq!(told(news(), &names).await[0].what, Some(What::Person));
}

#[tokio::test]
async fn a_message_nobody_understands_costs_only_itself() {
    let long = "v".repeat(5000);
    let all = told(
        vec![
            "<wsnt:NotificationMessage><wsnt:Topic>tns1:Nothing</wsnt:Topic></wsnt:NotificationMessage>".to_owned(),
            "<wsnt:NotificationMessage/>".to_owned(),
            note("tns1:RuleEngine/LineDetector/Crossed", "", &[("Rule", "gate")], &[("ObjectId", "1")]),
            note("tns1:Maker/Own", "Changed", &[], &[("Long", &long)]),
            note("tns1:VideoSource/SignalLoss", "Deleted", &[("Source", "1")], &[("State", "true")]),
        ],
        &Names::standard(),
    )
    .await;
    assert_eq!(all.len(), 3);
    // An object with the number 1 is not a "yes": it crossed, and that is over.
    assert_eq!((all[0].what, all[0].state), (Some(What::Line), None));
    assert!(
        all[1].data["Long"].len() < 300,
        "one value does not fill the store"
    );
    // What no longer exists is no longer so.
    assert_eq!(
        (all[2].what, all[2].state),
        (Some(What::NoSignal), Some(false))
    );
    let empty: BTreeMap<String, String> = BTreeMap::new();
    assert_eq!(all[1].source, empty);
}

/// A camera that was started anew has never heard of the pull point, and not
/// every one has a word for that.
#[tokio::test]
async fn a_pull_point_whose_time_has_run_out_is_over_whatever_the_device_says() {
    let (camera, _, device) = camera(Pull::default()).await;
    let mut listening = device.listen().await.unwrap();
    hear(&device, &mut listening).await;
    camera.script(|asked| {
        matches!(
            asked.op,
            Op::PullMessages | Op::Renew | Op::SyncPullPoint | Op::Unsubscribe
        )
        .then(|| Ok((500, Vec::new())))
    });
    let names = Names::standard();
    let why = device.hear(&mut listening, &names).await.unwrap_err();
    assert_eq!(why.word(), Word::Broken);
    assert!(!listening.is_over(), "it may be there again in a moment");
    camera.wait(std::time::Duration::from_secs(130));
    device.hear(&mut listening, &names).await.unwrap_err();
    assert!(listening.is_over());
}

#[tokio::test]
async fn a_password_in_an_event_is_not_repeated() {
    let own = PASSWORD.replace('&', "&amp;").replace('<', "&lt;");
    let own = own.replace('"', "&quot;");
    let news = vec![note(
        "tns1:Device/SignIn",
        "Changed",
        &[("Who", USER)],
        &[("With", &own)],
    )];
    let (camera, _, device) = camera(Pull {
        news,
        ..Pull::default()
    })
    .await;
    camera.with(|state| state.login = Login::Digest);
    let mut listening = device.listen().await.unwrap();
    let heard = hear(&device, &mut listening).await;
    let event = &heard.events[0];
    assert_eq!(event.data["With"], "***");
    assert_eq!(event.source["Who"], USER);
}
