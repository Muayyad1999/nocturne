//! One login, one try at a time, and never a second way for a write.

mod common;

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use chrono::TimeDelta;
use common::*;
use nocturne_onvif::{
    Args, Call, Clock, Contact, Device, Failure, Kind, NoAnswer, Op, Purpose, Reached, Service,
    Wants, Word, first_contact, question,
};
use pretty_assertions::assert_eq;
use serde_json::json;

fn users() -> Vec<u8> {
    message(
        "<tds:GetUsersResponse><tds:User><tt:Username>operator</tt:Username>\
         <tt:UserLevel>Operator</tt:UserLevel></tds:User></tds:GetUsersResponse>",
    )
}

fn hostname(name: &str) -> Vec<u8> {
    message(&format!(
        "<tds:GetHostnameResponse><tds:HostnameInformation><tt:FromDHCP>false</tt:FromDHCP>\
         <tt:Name>{name}</tt:Name></tds:HostnameInformation></tds:GetHostnameResponse>"
    ))
}

async fn read(device: &Device, op: Op) -> Result<serde_json::Value, Failure> {
    device.value(op, Args::none(), Purpose::Read).await
}

fn set_hostname() -> nocturne_onvif::Request {
    question(
        Op::SetHostname,
        &Args::none().with("text", "cam-3"),
        Purpose::Change,
        None,
    )
    .unwrap()
}

#[tokio::test]
async fn the_clock_is_read_before_the_first_login() {
    for login in [Login::Open, Login::Digest, Login::Token] {
        let camera = Camera::new(login);
        camera.says(Op::GetUsers, users());
        let device = Device::meet(camera.clone()).await;
        read(&device, Op::GetUsers).await.unwrap();
        let asked = camera.asked();
        assert_eq!(asked[0].op, Op::GetSystemDateAndTime, "{login:?}");
        let first_signed = asked.iter().position(|a| !a.signed.is_empty());
        assert!(first_signed.is_none_or(|at| at > 0), "{login:?}");
        // And nothing that is open to everybody was ever signed.
        assert!(
            asked.iter().all(|a| a.signed.is_empty() || !a.op.is_open()),
            "{asked:?}"
        );
    }
}

#[tokio::test]
async fn a_first_contact_finds_what_needs_no_login() {
    let camera = Camera::new(Login::Digest);
    camera.with(|state| state.off = TimeDelta::hours(-1));
    camera.says(Op::GetHostname, hostname("gate"));
    let contact = first_contact(&*camera).await;
    let clock: &Clock = contact.clock.value.as_ref().unwrap();
    assert!((clock.off_ms + 3_600_000).abs() <= 1000, "{clock:?}");
    assert_eq!(clock.off_by_zone_min, Some(-60));
    assert_eq!(contact.wants, Some(Wants::Digest));
    assert_eq!(contact.hostname.value.as_deref(), Some("gate"));
    assert_eq!(contact.facts.word, Word::NeedsLogin);
    assert_eq!(contact.endpoint.word, Word::NotSupported);
    assert!(contact.open.contains(&Op::GetServices) && !contact.open.contains(&Op::GetUsers));
    assert_eq!(contact.at(Service::Media2).unwrap().path, "/onvif/Media2");
    assert_eq!(contact.services.value.as_ref().unwrap().len(), 11);
    // It can be kept and taken out again.
    let kept = serde_json::to_string(&contact).unwrap();
    assert_eq!(serde_json::from_str::<Contact>(&kept).unwrap(), contact);
}

#[tokio::test]
async fn a_device_that_tells_strangers_who_has_a_login_is_seen() {
    let camera = Camera::new(Login::Open);
    camera.says(Op::GetDeviceInformation, recorded("axis_p3818_information"));
    camera.says(Op::GetUsers, users());
    let contact = first_contact(&*camera).await;
    assert!(contact.open.contains(&Op::GetUsers));
    assert_eq!(
        contact.facts.value.unwrap().model.as_deref(),
        Some("P3818-PVE")
    );
    assert_eq!(contact.wants, None);
}

#[tokio::test]
async fn nobody_there_is_asked_once_and_not_six_times() {
    for (no, word) in [
        (NoAnswer::Timeout, Word::Timeout),
        (NoAnswer::Closed, Word::Closed),
        (NoAnswer::NotSent("refused".into()), Word::NotAsked),
    ] {
        let camera = Camera::new(Login::Open);
        camera.says_nothing(Op::GetSystemDateAndTime, no);
        let contact = first_contact(&*camera).await;
        assert_eq!(contact.clock.word, word);
        assert_eq!(contact.services.word, Word::NotAsked);
        assert_eq!(camera.asked().len(), 1);
    }
    // A web server that is no camera.
    let camera = Camera::new(Login::Open);
    camera.script(|_| Some(Ok((404, b"<html>not here</html>".to_vec()))));
    let contact = first_contact(&*camera).await;
    assert_eq!(contact.clock.word, Word::NotSupported);
    assert_eq!(camera.asked().len(), 1);
}

/// Addresses as three real devices told them.
#[tokio::test]
async fn the_older_list_of_services_is_enough() {
    for (name, host, port, count) in [
        ("axis_p3818", "192.168.2.82", 80, 9),
        ("bosch_autodome", "192.168.2.57", 80, 9),
        ("reolink_trackmix", "192.168.2.236", 8000, 7),
    ] {
        let camera = Camera::at(Login::Open, Reached::new(false, host, port));
        camera.with(|state| state.answers.remove(&Op::GetServices));
        camera.says(
            Op::GetCapabilities,
            recorded(&format!("{name}_capabilities")),
        );
        camera.says(Op::GetSystemDateAndTime, recorded(&format!("{name}_clock")));
        let contact = first_contact(&*camera).await;
        let services = contact.services.value.unwrap();
        assert_eq!(services.len(), count, "{name}");
        assert!(
            services
                .iter()
                .all(|s| s.elsewhere.is_none() && s.door.is_none()),
            "{name}"
        );
    }
}

/// The token holds the time. Made with ours, a camera that is a year behind
/// refuses the right password, and five tries later the account is locked.
#[tokio::test]
async fn a_wrong_camera_clock_is_not_taken_for_a_wrong_password() {
    for off in [
        TimeDelta::zero(),
        TimeDelta::days(-9000),
        TimeDelta::hours(1),
        TimeDelta::seconds(-400),
    ] {
        let camera = Camera::new(Login::Token);
        camera.with(|state| state.off = off);
        camera.says(Op::GetUsers, users());
        let device = Device::meet(camera.clone()).await;
        read(&device, Op::GetUsers)
            .await
            .unwrap_or_else(|why| panic!("{off}: {why}"));
        // An hour later it is asked for its time again, and its login is good.
        camera.forget();
        camera.wait(Duration::from_secs(3600));
        read(&device, Op::GetUsers).await.unwrap();
        assert_eq!(camera.ops(), [Op::GetSystemDateAndTime, Op::GetUsers]);
    }

    // It is set back while we are signed in: that is said, and is no refusal.
    let camera = Camera::new(Login::Token);
    camera.says(Op::GetUsers, users());
    let device = Device::meet(camera.clone()).await;
    read(&device, Op::GetUsers).await.unwrap();
    camera.with(|state| state.off = TimeDelta::days(-3));
    camera.forget();
    let why = read(&device, Op::GetUsers).await.unwrap_err();
    assert!(matches!(why, Failure::ClockMoved { .. }), "{why}");
    assert_eq!(
        camera.got(Op::GetUsers).len(),
        1,
        "it is not tried again by itself"
    );
    assert_eq!(device.stopped(), None);
    read(&device, Op::GetUsers).await.unwrap();

    // One that does not tell its time: the refusal says so.
    let camera = Camera::new(Login::Token);
    camera.with(|state| state.off = TimeDelta::days(-3));
    camera.says(Op::GetSystemDateAndTime, fault("Action", "no"));
    let device = Device::meet(camera.clone()).await;
    let why = read(&device, Op::GetUsers).await.unwrap_err();
    assert!(matches!(why, Failure::Login { sure: false, .. }), "{why}");
    assert!(
        why.to_string().contains("It may be the camera's clock"),
        "{why}"
    );
}

/// A clock that is somewhere else at every look would excuse every refusal, and
/// a wrong password would be sent again and again until the account is locked.
#[tokio::test]
async fn a_clock_that_never_stands_excuses_one_refusal_and_no_more() {
    let camera = Camera::new(Login::Token);
    camera.with(|state| state.password = "another".to_owned());
    let mut year = 2000;
    camera.script(move |asked| {
        (asked.op == Op::GetSystemDateAndTime).then(|| {
            year += 1;
            Ok((200, message(&format!(
                "<tds:GetSystemDateAndTimeResponse><tds:SystemDateAndTime><tt:UTCDateTime>\
                 <tt:Time><tt:Hour>1</tt:Hour><tt:Minute>1</tt:Minute><tt:Second>1</tt:Second></tt:Time>\
                 <tt:Date><tt:Year>{year}</tt:Year><tt:Month>1</tt:Month><tt:Day>1</tt:Day></tt:Date>\
                 </tt:UTCDateTime></tds:SystemDateAndTime></tds:GetSystemDateAndTimeResponse>"
            ))))
        })
    });
    let device = Device::meet(camera.clone()).await;
    let mut said = Vec::new();
    for _ in 0..5 {
        said.push(read(&device, Op::GetUsers).await.unwrap_err());
    }
    assert!(matches!(said[0], Failure::ClockMoved { .. }), "{}", said[0]);
    assert!(
        matches!(said[1], Failure::Login { sure: false, .. }),
        "{}",
        said[1]
    );
    assert!(
        said[2..]
            .iter()
            .all(|why| matches!(why, Failure::Stopped { .. }))
    );
    let signed = camera
        .asked()
        .iter()
        .filter(|a| !a.signed.is_empty())
        .count();
    assert_eq!(signed, 2);
}

/// How many questions went out with a login.
fn signed(camera: &Camera) -> usize {
    let asked = camera.asked();
    asked.iter().filter(|a| !a.signed.is_empty()).count()
}

/// Asks, and leaves when the refusal is there and is about to be looked into.
async fn walks_away(camera: &Camera, device: &Device, op: Op) {
    let before = signed(camera);
    let mut asking = Box::pin(read(device, op));
    for _ in 0..40 {
        if signed(camera) > before {
            break;
        }
        let once =
            std::future::poll_fn(|cx| std::task::Poll::Ready(asking.as_mut().poll(cx).is_ready()));
        if once.await {
            break;
        }
    }
}

/// A screen that is closed while the refusal is looked into, and opened again,
/// and again: the tries are counted although nobody waited for the answer.
#[tokio::test]
async fn a_refusal_nobody_waits_for_is_counted_all_the_same() {
    let camera = Camera::new(Login::Token);
    let device = Device::meet(camera.clone()).await;
    camera.with(|state| state.password = "another".to_owned());
    for _ in 0..4 {
        walks_away(&camera, &device, Op::GetUsers).await;
    }
    assert_eq!(signed(&camera), 2);
    assert!(device.stopped().is_some());
}

/// Somebody left before it was known why he was refused. Until that is known
/// three more questions are one try, although this login was good once.
#[tokio::test]
async fn while_a_login_is_in_doubt_only_one_question_tries_it() {
    let camera = Camera::new(Login::Digest);
    camera.says(Op::GetNTP, recorded("ntp"));
    let device = Device::meet(camera.clone()).await;
    read(&device, Op::GetNTP).await.unwrap();
    camera.with(|state| state.password = "another".to_owned());
    camera.forget();
    walks_away(&camera, &device, Op::GetUsers).await;
    assert_eq!(signed(&camera), 1);
    let (a, b, c) = tokio::join!(
        read(&device, Op::GetDNS),
        read(&device, Op::GetNetworkInterfaces),
        read(&device, Op::GetNetworkProtocols),
    );
    assert!([a, b, c].iter().all(Result::is_err));
    assert_eq!(signed(&camera), 2, "{:?}", camera.ops());
}

/// The login was good after that, so the refusal somebody left behind was none
/// of the password. Another one next week is the first again.
#[tokio::test]
async fn a_login_that_works_wipes_out_a_refusal_left_behind() {
    let camera = Camera::new(Login::Digest);
    camera.says(Op::GetNTP, recorded("ntp"));
    for op in [Op::GetUsers, Op::GetDNS] {
        camera.says(op, fault("NotAuthorized", "not for an operator"));
    }
    let device = Device::meet(camera.clone()).await;
    for op in [Op::GetUsers, Op::GetDNS] {
        read(&device, Op::GetNTP).await.unwrap();
        walks_away(&camera, &device, op).await;
        assert_eq!(device.stopped(), None, "{op:?}");
    }
    read(&device, Op::GetNTP).await.unwrap();
}

/// It tells its time only after it has refused: the login it refused was made
/// with ours, and nobody can say that the password is wrong.
#[tokio::test]
async fn a_clock_that_is_told_too_late_leaves_the_password_in_doubt() {
    let camera = Camera::new(Login::Token);
    camera.with(|state| state.off = TimeDelta::days(-3));
    camera.says(Op::GetUsers, users());
    let mut silent = 2;
    camera.script(move |asked| {
        let first = asked.op == Op::GetSystemDateAndTime && silent > 0;
        first.then(|| {
            silent -= 1;
            Ok((500, fault("Action", "busy")))
        })
    });
    let device = Device::meet(camera.clone()).await;
    let why = read(&device, Op::GetUsers).await.unwrap_err();
    assert!(matches!(why, Failure::Login { sure: false, .. }), "{why}");
    device.try_again();
    read(&device, Op::GetUsers).await.unwrap();
}

/// "Not you" is not "who are you": a bare 403 ends this one question, and no
/// second try is spent on finding out whether the password is still good.
#[tokio::test]
async fn a_bare_no_is_no_wrong_password() {
    let camera = Camera::new(Login::Digest);
    camera.says(Op::GetUsers, users());
    camera.script(|asked| (asked.op == Op::GetDNS).then(|| Ok((403, Vec::new()))));
    let device = Device::meet(camera.clone()).await;
    read(&device, Op::GetUsers).await.unwrap();
    camera.forget();
    let why = read(&device, Op::GetDNS).await.unwrap_err();
    assert_eq!(why.word(), Word::Refused);
    assert!(why.to_string().contains("HTTP 403"), "{why}");
    assert_eq!(camera.ops(), [Op::GetDNS]);
    assert!(device.stopped().is_none());
    read(&device, Op::GetUsers).await.unwrap();
}

/// Our own clock is set while the program runs. The login stays good, because
/// the time in it goes by the stopwatch.
#[tokio::test]
async fn a_step_of_our_own_clock_does_not_spoil_the_login() {
    let camera = Camera::new(Login::Token);
    camera.says(Op::GetUsers, users());
    let device = Device::meet(camera.clone()).await;
    read(&device, Op::GetUsers).await.unwrap();
    camera.with(|state| {
        state.our_step = TimeDelta::hours(-2);
        // The camera did not move with it.
        state.off = TimeDelta::hours(2);
    });
    camera.forget();
    read(&device, Op::GetUsers).await.unwrap();
    assert_eq!(camera.ops(), [Op::GetUsers]);
}

#[tokio::test]
async fn digest_first_then_the_token_never_both() {
    for (login, signed) in [(Login::Digest, "digest"), (Login::Token, "token")] {
        let camera = Camera::new(login);
        camera.says(Op::GetUsers, users());
        let device = Device::meet(camera.clone()).await;
        read(&device, Op::GetUsers).await.unwrap();
        read(&device, Op::GetUsers).await.unwrap();
        for asked in camera.asked() {
            assert!(
                asked.signed.is_empty() || asked.signed == signed,
                "{asked:?}"
            );
            assert_eq!(
                asked.bytes.contains("UsernameToken"),
                asked.signed == "token"
            );
        }
        // Asked without a login once, and from then on signed at once.
        let signs: Vec<&str> = camera.got(Op::GetUsers).iter().map(|a| a.signed).collect();
        assert_eq!(signs, [signed, signed]);
    }

    // Offered both it is the digest, whichever comes first; offered nothing but the password, the
    // password stays here.
    let camera = Camera::new(Login::Digest);
    camera.with(|state| state.offers_both = true);
    let device = Device::meet(camera.clone()).await;
    assert_eq!(device.contact().wants, Some(Wants::Digest));
    let camera = Camera::new(Login::Basic);
    let device = Device::meet(camera.clone()).await;
    assert_eq!(device.contact().wants, Some(Wants::Basic));
    let why = read(&device, Op::GetUsers).await.unwrap_err();
    assert_eq!(why, Failure::OnlyBasic);
    assert!(camera.asked().iter().all(|a| a.signed.is_empty()));
    // No login known: nothing is made up.
    let camera = Camera::new(Login::Token);
    camera.with(|state| state.ours = None);
    let device = Device::meet(camera.clone()).await;
    assert_eq!(
        read(&device, Op::GetUsers).await.unwrap_err(),
        Failure::NoLogin
    );
}

#[tokio::test]
async fn a_refused_login_is_tried_once_whoever_asks() {
    for login in [Login::Digest, Login::Token] {
        let camera = Camera::new(login);
        camera.with(|state| state.password = "another".to_owned());
        camera.says(Op::GetUsers, users());
        let device = Device::meet(camera.clone()).await;
        // Three at once, and two more afterwards.
        let (a, b, c) = tokio::join!(
            read(&device, Op::GetUsers),
            read(&device, Op::GetNTP),
            read(&device, Op::GetDNS),
        );
        let all = [a, b, c].map(|answer| answer.unwrap_err());
        let first = all.iter().filter(|why| {
            matches!(
                why,
                Failure::Login {
                    sure: true,
                    worked_before: false,
                    ..
                }
            )
        });
        assert_eq!(first.count(), 1, "{all:?}");
        let later = read(&device, Op::GetUsers).await.unwrap_err();
        assert!(matches!(later, Failure::Stopped { .. }), "{later}");
        let tries = camera
            .asked()
            .iter()
            .filter(|a| !a.signed.is_empty())
            .count();
        assert_eq!(tries, 1, "{login:?}: {:?}", camera.ops());

        // A person gives the right one.
        camera.with(|state| state.ours = Some("another".to_owned()));
        device.try_again();
        read(&device, Op::GetUsers).await.unwrap();
    }
}

#[tokio::test]
async fn an_account_that_may_not_do_one_thing_keeps_the_rest() {
    let camera = Camera::new(Login::Digest);
    camera.says(
        Op::GetUsers,
        fault("NotAuthorized", "Operator may not list users"),
    );
    camera.says(Op::GetNTP, recorded("ntp"));
    let device = Device::meet(camera.clone()).await;
    read(&device, Op::GetNTP).await.unwrap();
    camera.forget();
    let why = read(&device, Op::GetUsers).await.unwrap_err();
    assert!(matches!(why, Failure::NotAllowed { .. }), "{why}");
    assert_eq!(why.word(), Word::Refused);
    assert!(why.to_string().contains("Operator may not list users"));
    // What tells the two apart is a question the login was good for before.
    assert_eq!(camera.ops(), [Op::GetUsers, Op::GetNTP]);
    camera.forget();
    // It is not asked again: some devices count this as a wrong password.
    read(&device, Op::GetUsers).await.unwrap_err();
    assert_eq!(camera.ops(), []);
    read(&device, Op::GetNTP).await.unwrap();
    // Until somebody says that the account was given more.
    device.try_again();
    camera.says(Op::GetUsers, users());
    read(&device, Op::GetUsers).await.unwrap();

    // The password was changed meanwhile: then everything is refused, and
    // after one look at that nothing more is signed.
    camera.with(|state| state.password = "new".to_owned());
    camera.forget();
    let why = read(&device, Op::GetDNS).await.unwrap_err();
    assert!(
        matches!(
            why,
            Failure::Login {
                worked_before: true,
                ..
            }
        ),
        "{why}"
    );
    read(&device, Op::GetNTP).await.unwrap_err();
    assert_eq!(camera.asked().len(), 2);
}

/// An account for the gate and not for the office: on a recorder that is the
/// usual thing, and the gate must stay.
#[tokio::test]
async fn an_account_for_one_lens_keeps_it_when_another_is_refused() {
    let camera = Camera::new(Login::Digest);
    camera.script(|asked| {
        (asked.op == Op::GetImagingSettings).then(|| {
            Ok(match asked.body().said("VideoSourceToken") {
                Some("office") => (400, fault("NotAuthorized", "not your channel")),
                _ => (200, recorded("axis_p3818_imaging")),
            })
        })
    });
    camera.says(Op::GetNTP, recorded("ntp"));
    let device = Device::meet(camera.clone()).await;
    let look = |lens: &'static str| {
        let args = Args::none().with("source", lens);
        device.ask(Op::GetImagingSettings, args, Purpose::Read)
    };
    read(&device, Op::GetNTP).await.unwrap();
    look("gate").await.unwrap();
    let why = look("office").await.unwrap_err();
    assert!(matches!(why, Failure::NotAllowed { .. }), "{why}");
    assert_eq!(device.stopped(), None);
    camera.forget();
    look("gate").await.unwrap();
    look("yard").await.unwrap();
    look("office").await.unwrap_err();
    assert_eq!(camera.ops().len(), 2, "the office is not asked for again");
}

/// Six screens are open when the password is changed. Their questions are on
/// their way and cannot be called back; what must not happen is that each of
/// them tries once more to find out why.
#[tokio::test]
async fn a_password_changed_under_many_questions_is_found_out_once() {
    const OPS: [Op; 6] = [
        Op::GetUsers,
        Op::GetDNS,
        Op::GetNTP,
        Op::GetScopes,
        Op::GetNetworkInterfaces,
        Op::GetNetworkProtocols,
    ];
    for login in [Login::Digest, Login::Token] {
        let camera = Camera::new(login);
        camera.says(Op::GetDeviceInformation, recorded("axis_p3818_information"));
        let device = Device::meet(camera.clone()).await;
        read(&device, Op::GetDeviceInformation).await.unwrap();
        camera.with(|state| state.password = "new".to_owned());
        camera.forget();
        let (a, b, c, d, e, f) = tokio::join!(
            read(&device, OPS[0]),
            read(&device, OPS[1]),
            read(&device, OPS[2]),
            read(&device, OPS[3]),
            read(&device, OPS[4]),
            read(&device, OPS[5]),
        );
        let all = [a, b, c, d, e, f].map(|answer| answer.unwrap_err());
        let found_out = all.iter().filter(|why| {
            matches!(
                why,
                Failure::Login {
                    worked_before: true,
                    sure: true,
                    ..
                }
            )
        });
        assert_eq!(found_out.count(), 1, "{all:?}");
        let proofs = camera.got(Op::GetDeviceInformation).len();
        assert_eq!(proofs, 1, "{login:?}: {:?}", camera.ops());
        let signed = camera
            .asked()
            .iter()
            .filter(|a| !a.signed.is_empty())
            .count();
        assert_eq!(signed, 7, "{login:?}: {:?}", camera.ops());
    }
}

/// Somebody sets the camera's clock while two questions are on their way. The
/// first finds that out; the second was signed by the old time as well, and
/// that says nothing about what this account may do.
#[tokio::test]
async fn a_clock_that_was_moved_bars_nothing() {
    let camera = Camera::new(Login::Token);
    camera.says(Op::GetUsers, users());
    camera.says(Op::GetNTP, recorded("ntp"));
    camera.says(Op::GetScopes, message("<tds:GetScopesResponse/>"));
    let device = Device::meet(camera.clone()).await;
    read(&device, Op::GetUsers).await.unwrap();
    camera.with(|state| state.off = TimeDelta::days(-3));
    let (a, b) = tokio::join!(read(&device, Op::GetNTP), read(&device, Op::GetScopes));
    for why in [a.unwrap_err(), b.unwrap_err()] {
        assert!(matches!(why, Failure::ClockMoved { .. }), "{why}");
    }
    read(&device, Op::GetNTP).await.unwrap();
    read(&device, Op::GetScopes).await.unwrap();
}

/// A line that breaks just then is no wrong password, and calling it one would
/// take a camera off every screen. But it is no reason to go on trying either.
#[tokio::test]
async fn a_doubt_that_cannot_be_cleared_is_no_refused_login() {
    let camera = Camera::new(Login::Digest);
    camera.says(Op::GetNTP, recorded("ntp"));
    camera.says(Op::GetUsers, fault("NotAuthorized", "no"));
    camera.says(Op::GetScopes, fault("NotAuthorized", "no"));
    let device = Device::meet(camera.clone()).await;
    read(&device, Op::GetNTP).await.unwrap();

    camera.says_nothing(Op::GetNTP, NoAnswer::Timeout);
    let why = read(&device, Op::GetUsers).await.unwrap_err();
    assert!(
        matches!(&why, Failure::Fault(said) if said.kind == Kind::NeedsLogin),
        "{why}"
    );
    assert_eq!(device.stopped(), None);
    // The line is back: now it can be told, and one thing is not allowed.
    camera.says(Op::GetNTP, recorded("ntp"));
    let why = read(&device, Op::GetUsers).await.unwrap_err();
    assert!(matches!(why, Failure::NotAllowed { .. }), "{why}");

    // It stays away: after the second refusal in a row nothing is signed.
    camera.says_nothing(Op::GetNTP, NoAnswer::Timeout);
    read(&device, Op::GetScopes).await.unwrap_err();
    assert_eq!(device.stopped(), None);
    let why = read(&device, Op::GetScopes).await.unwrap_err();
    assert!(matches!(why, Failure::Login { .. }), "{why}");
    camera.forget();
    read(&device, Op::GetNTP).await.unwrap_err();
    assert_eq!(camera.ops(), []);
}

/// A program that broke off leaves its pull point, and one that was refused is
/// not the next one.
#[tokio::test]
async fn a_refusal_at_one_pull_point_is_not_held_against_the_next() {
    let camera = Camera::new(Login::Digest);
    let mut made = 0;
    camera.script(move |asked| match asked.op {
        Op::PullPoint => {
            made += 1;
            Some(Ok((
                200,
                message(&format!(
                    "<tev:CreatePullPointSubscriptionResponse><tev:SubscriptionReference>\
                     <wsa:Address>http://192.0.2.14/onvif/Sub?Idx={made}</wsa:Address>\
                     </tev:SubscriptionReference></tev:CreatePullPointSubscriptionResponse>"
                )),
            )))
        }
        Op::PullMessages if asked.path.ends_with("=1") => {
            Some(Ok((400, fault("NotAuthorized", "not yours"))))
        }
        Op::PullMessages => Some(Ok((200, message("<tev:PullMessagesResponse/>")))),
        _ => None,
    });
    camera.says(Op::GetNTP, recorded("ntp"));
    let device = Device::meet(camera.clone()).await;
    read(&device, Op::GetNTP).await.unwrap();
    let names = nocturne_onvif::Names::standard();
    let mut first = device.listen().await.unwrap();
    let why = device.hear(&mut first, &names).await.unwrap_err();
    assert!(matches!(why, Failure::NotAllowed { .. }), "{why}");
    let mut second = device.listen().await.unwrap();
    device.hear(&mut second, &names).await.unwrap();
}

/// A program that listens for a year has had thousands of pull points, and what
/// it remembers of them does not grow with them.
#[tokio::test]
async fn pull_points_of_long_ago_are_forgotten() {
    let camera = Camera::new(Login::Digest);
    let mut made = 0;
    let bad = Arc::new(std::sync::Mutex::new(vec![1]));
    let refuses = bad.clone();
    camera.script(move |asked| match asked.op {
        Op::PullPoint => {
            made += 1;
            Some(Ok((
                200,
                message(&format!(
                    "<tev:CreatePullPointSubscriptionResponse><tev:SubscriptionReference>\
                     <wsa:Address>http://192.0.2.14/Sub?Idx={made}</wsa:Address>\
                     </tev:SubscriptionReference></tev:CreatePullPointSubscriptionResponse>"
                )),
            )))
        }
        Op::PullMessages => {
            let bad = refuses.lock().unwrap();
            let no = bad.iter().any(|n| asked.path == format!("/Sub?Idx={n}"));
            Some(Ok(match no {
                true => (400, fault("NotAuthorized", "not yours")),
                false => (200, message("<tev:PullMessagesResponse/>")),
            }))
        }
        _ => None,
    });
    camera.says(Op::GetNTP, recorded("ntp"));
    let device = Device::meet(camera.clone()).await;
    read(&device, Op::GetNTP).await.unwrap();
    let names = nocturne_onvif::Names::standard();
    let mut all = Vec::new();
    for _ in 0..70 {
        let mut one = device.listen().await.unwrap();
        let heard = device.hear(&mut one, &names).await;
        assert_eq!(heard.is_ok(), !all.is_empty());
        all.push(one);
    }
    // The second one worked so long ago that it is as good as new: one question
    // more tells that the login is fine. The last one is remembered, and a no to
    // what it was let in for is a changed password.
    bad.lock().unwrap().extend([2, 70]);
    let why = device
        .hear(&mut all[1], &names)
        .await
        .map(drop)
        .unwrap_err();
    assert!(matches!(why, Failure::NotAllowed { .. }), "{why}");
    let why = device
        .hear(&mut all[69], &names)
        .await
        .map(drop)
        .unwrap_err();
    assert!(matches!(why, Failure::Login { .. }), "{why}");

    // So are those that were refused.
    let camera = Camera::new(Login::Digest);
    camera.says(Op::GetNTP, recorded("ntp"));
    let mut made = 0;
    camera.script(move |asked| match asked.op {
        Op::PullPoint => {
            made += 1;
            Some(Ok((
                200,
                message(&format!(
                    "<tev:CreatePullPointSubscriptionResponse><tev:SubscriptionReference>\
                     <wsa:Address>http://192.0.2.14/Sub?Idx={made}</wsa:Address>\
                     </tev:SubscriptionReference></tev:CreatePullPointSubscriptionResponse>"
                )),
            )))
        }
        Op::Unsubscribe => Some(Ok((400, fault("NotAuthorized", "not yours")))),
        _ => None,
    });
    let device = Device::meet(camera.clone()).await;
    read(&device, Op::GetNTP).await.unwrap();
    let mut all = Vec::new();
    for _ in 0..70 {
        let one = device.listen().await.unwrap();
        device.hang_up(&one).await.unwrap_err();
        all.push(one);
    }
    camera.forget();
    device.hang_up(&all[69]).await.unwrap_err();
    assert_eq!(
        camera.got(Op::Unsubscribe).len(),
        0,
        "it is not asked again"
    );
    device.hang_up(&all[0]).await.unwrap_err();
    assert_eq!(camera.got(Op::Unsubscribe).len(), 1);
}

#[tokio::test]
async fn a_setting_without_an_answer_is_sent_once_and_stays_unknown() {
    let broken = b"<html>500</html>".to_vec();
    let other = hostname("x");
    type Said = Result<(u16, Vec<u8>), NoAnswer>;
    let cases: Vec<(Said, Word)> = vec![
        (Err(NoAnswer::Timeout), Word::Timeout),
        (Err(NoAnswer::Closed), Word::Closed),
        (Err(NoAnswer::BrokenOff), Word::Broken),
        (Err(NoAnswer::Garbled("x".into())), Word::Broken),
        (Ok((200, Vec::new())), Word::Broken),
        (Ok((200, broken.clone())), Word::Broken),
        (Ok((500, broken)), Word::Broken),
        (Ok((200, other)), Word::Broken),
    ];
    for login in [Login::Open, Login::Digest, Login::Token] {
        for (said, expected) in &cases {
            let camera = Camera::new(login);
            camera.with(|state| state.answers.insert(Op::SetHostname, said.clone()));
            let device = Device::meet(camera.clone()).await;
            let why = device.send(&set_hostname()).await.unwrap_err();
            let Failure::Unknown { op, word, .. } = &why else {
                panic!("{login:?} {said:?}: {why}")
            };
            assert_eq!((*op, word), (Op::SetHostname, expected));
            assert!(!why.is_surely_not_done());
            let sent = camera.got(Op::SetHostname);
            let done = sent
                .iter()
                .filter(|a| login == Login::Open || !a.signed.is_empty());
            assert_eq!(done.count(), 1, "{login:?} {said:?}");
        }
    }

    // A clear no is a no, and nothing that never left is unknown.
    for (said, kind) in [
        (fault("InvalidHostname", "no"), Kind::Refused),
        (fault("ActionNotSupported", "no"), Kind::NotSupported),
    ] {
        let camera = Camera::new(Login::Digest);
        camera.says(Op::SetHostname, said);
        let device = Device::meet(camera.clone()).await;
        let why = device.send(&set_hostname()).await.unwrap_err();
        assert!(
            matches!(&why, Failure::Fault(fault) if fault.kind == kind),
            "{why}"
        );
        assert!(why.is_surely_not_done());
    }
    let camera = Camera::new(Login::Digest);
    camera.says_nothing(Op::SetHostname, NoAnswer::NotSent("no way there".into()));
    let device = Device::meet(camera.clone()).await;
    assert!(
        device
            .send(&set_hostname())
            .await
            .unwrap_err()
            .is_surely_not_done()
    );

    camera.says(Op::SetHostname, message("<tds:SetHostnameResponse/>"));
    device.send(&set_hostname()).await.unwrap();
}

/// A write goes by the service whose object it is. That the newer one is
/// silent is no reason to try the older one.
#[tokio::test]
async fn a_write_never_changes_its_service_and_a_read_may() {
    let camera = Camera::new(Login::Open);
    camera.says(Op::GetProfiles, recorded("axis_p3818_profiles"));
    let device = Device::meet(camera.clone()).await;
    // The newer service does not have it: the older one may be asked.
    assert_eq!(device.profiles().await.unwrap().len(), 2);
    // It does not answer: that is no "does not have it".
    camera.says_nothing(Op::GetProfiles2, NoAnswer::Timeout);
    camera.forget();
    assert_eq!(device.profiles().await.unwrap_err().word(), Word::Timeout);
    assert_eq!(camera.ops(), [Op::GetProfiles2]);

    camera.says_nothing(Op::SetVideoSourceConfiguration2, NoAnswer::Timeout);
    let whole = nocturne_onvif::xml::read(
        b"<c token='0'><Name>a</Name><UseCount>1</UseCount><SourceToken>0</SourceToken>\
          <Bounds x='0' y='0' width='1' height='1'/></c>",
    )
    .unwrap();
    let args = Args::none().whole("configuration", &whole);
    let request = question(
        Op::SetVideoSourceConfiguration2,
        &args,
        Purpose::Change,
        None,
    )
    .unwrap();
    camera.forget();
    let why = device.send(&request).await.unwrap_err();
    assert!(matches!(why, Failure::Unknown { .. }), "{why}");
    assert_eq!(camera.ops(), [Op::SetVideoSourceConfiguration2]);
}

/// A redirect is the device's own words too. It is told and never followed,
/// and a stranger it names is not taken for another door of the same device.
#[tokio::test]
async fn a_redirect_is_told_and_not_followed() {
    for (to, is_own) in [
        ("https://192.0.2.14/onvif/device_service", true),
        ("http://203.0.113.9/onvif/device_service", false),
    ] {
        let camera = Camera::new(Login::Digest);
        let device = Device::meet(camera.clone()).await;
        camera.forget();
        camera.with(|state| state.leads_to = Some(to.to_owned()));
        camera.script(|_| Some(Ok((302, Vec::new()))));
        let why = read(&device, Op::GetNTP).await.unwrap_err();
        match &why {
            Failure::Moved(_) => assert!(is_own, "{why}"),
            Failure::Elsewhere(elsewhere) => {
                assert!(!is_own, "{why}");
                assert!(elsewhere.said.contains("203.0.113.9"), "{why}");
            }
            _ => panic!("{why}"),
        }
        assert!(camera.asked().iter().all(|a| a.host == "192.0.2.14"));
        assert_eq!(camera.got(Op::GetNTP).len(), 1);
    }
}

/// The list of services is the device's own words. The login goes only to
/// where a person said the device is.
#[tokio::test]
async fn a_service_elsewhere_is_never_asked() {
    let camera = Camera::new(Login::Digest);
    let list = String::from_utf8(recorded("services")).unwrap();
    camera.says(
        Op::GetServices,
        list.replace("192.0.2.14:80/onvif/PTZ", "203.0.113.9/onvif/PTZ")
            .replace(
                "192.0.2.14:80/onvif/Imaging",
                "192.0.2.14:8899/onvif/Imaging",
            )
            .into_bytes(),
    );
    let device = Device::meet(camera.clone()).await;
    camera.forget();
    let args = Args::none().with("profile", "p");
    let why = device
        .ask(Op::GetPresets, args, Purpose::Read)
        .await
        .unwrap_err();
    assert!(
        matches!(&why, Failure::Elsewhere(e) if e.said.contains("203.0.113.9")),
        "{why}"
    );
    assert_eq!(why.word(), Word::NotAsked);
    assert_eq!(camera.asked().len(), 0);
    // Another door of the same device is its own.
    camera.says(Op::GetImagingSettings, recorded("axis_p3818_imaging"));
    let args = Args::none().with("source", "0");
    device
        .ask(Op::GetImagingSettings, args, Purpose::Read)
        .await
        .unwrap();
    let asked = camera.got(Op::GetImagingSettings).remove(0);
    assert_eq!((asked.host.as_str(), asked.port), ("192.0.2.14", 8899));
}

/// What stands before an `@` is a login only where a host stands behind it.
#[tokio::test]
async fn an_odd_path_is_asked_as_it_was_told() {
    let camera = Camera::new(Login::Digest);
    let list = String::from_utf8(recorded("services")).unwrap();
    camera.says(
        Op::GetServices,
        list.replace("/onvif/PTZ", "/onvif/ptz@cam.3/service?a=b@c.d")
            .into_bytes(),
    );
    camera.says(Op::GetPresets, recorded("bosch_autodome_presets"));
    let device = Device::meet(camera.clone()).await;
    let args = Args::none().with("profile", "p");
    device
        .ask(Op::GetPresets, args, Purpose::Read)
        .await
        .unwrap();
    let asked = camera.got(Op::GetPresets).remove(0);
    assert_eq!(asked.path, "/onvif/ptz@cam.3/service?a=b@c.d");
    assert_eq!((asked.host.as_str(), asked.port), ("192.0.2.14", 80));
}

/// Through a forwarded port the device's own idea of its door is of no use.
#[tokio::test]
async fn behind_a_forwarded_port_every_service_is_asked_there() {
    let mut reached = Reached::new(false, "127.0.0.1", 40123);
    reached.also = vec!["192.0.2.14".to_owned()];
    let camera = Camera::at(Login::Open, reached);
    camera.says(Op::GetPresets, recorded("bosch_autodome_presets"));
    let device = Device::meet(camera.clone()).await;
    let args = Args::none().with("profile", "p");
    device
        .ask(Op::GetPresets, args, Purpose::Read)
        .await
        .unwrap();
    let asked = camera.got(Op::GetPresets).remove(0);
    assert_eq!((asked.host.as_str(), asked.port), ("127.0.0.1", 40123));
    assert_eq!(asked.path, "/onvif/PTZ");
}

#[tokio::test]
async fn a_service_the_device_does_not_have_is_not_asked_for() {
    let camera = Camera::new(Login::Open);
    camera.says(
        Op::GetServices,
        message(
            "<tds:GetServicesResponse><tds:Service>\
             <tds:Namespace>http://www.onvif.org/ver10/device/wsdl</tds:Namespace>\
             <tds:XAddr>http://192.0.2.14/onvif/device_service</tds:XAddr>\
             <tds:Version><tt:Major>2</tt:Major><tt:Minor>0</tt:Minor></tds:Version>\
             </tds:Service></tds:GetServicesResponse>",
        ),
    );
    let device = Device::meet(camera.clone()).await;
    camera.forget();
    let why = read(&device, Op::GetVideoSources).await.unwrap_err();
    assert_eq!(why, Failure::NoService(Service::Media));
    assert_eq!(why.word(), Word::NotSupported);
    assert!(camera.asked().is_empty());
}

/// A device repeats the question in its refusal. Its words are shown, ours are
/// not.
#[tokio::test]
async fn a_password_in_a_refusal_is_not_repeated() {
    let camera = Camera::new(Login::Open);
    camera.with(|state| {
        state
            .secrets
            .insert("vault/7".to_owned(), "hunter2 & co".to_owned());
    });
    camera.says(
        Op::SetUser,
        fault(
            "InvalidArgVal",
            "password &quot;hunter2 &amp; co&quot; is too weak",
        ),
    );
    let device = Device::meet(camera.clone()).await;
    let args = Args::none()
        .with("user", "guard")
        .with("level", "user")
        .secret("password", "vault/7");
    let request = question(Op::SetUser, &args, Purpose::Change, None).unwrap();
    let why = device.send(&request).await.unwrap_err();
    assert!(
        camera.got(Op::SetUser)[0]
            .bytes
            .contains("hunter2 &amp; co")
    );
    for text in [why.to_string(), format!("{why:?}")] {
        assert!(
            text.contains("is too weak") && !text.contains("hunter2"),
            "{text}"
        );
    }
    // And no login at all where it would be in the bytes of an open question.
    assert!(!format!("{:?}", camera.reached()).contains(PASSWORD));
}

#[tokio::test]
async fn a_device_that_opens_only_after_a_refusal_is_read_by_what_it_says() {
    // It says that its name is for everybody, and then asks for a login.
    let camera = Camera::new(Login::Digest);
    let mut first = true;
    camera.script(move |asked| {
        (asked.op == Op::GetHostname).then(|| {
            if asked.signed.is_empty() && !std::mem::take(&mut first) {
                Ok((401, Vec::new()))
            } else {
                Ok((200, hostname("gate")))
            }
        })
    });
    let device = Device::meet(camera.clone()).await;
    let name = read(&device, Op::GetHostname).await.unwrap();
    assert_eq!(name["text"], json!("gate"));
    camera.forget();
    read(&device, Op::GetHostname).await.unwrap();
    assert_eq!(camera.asked().len(), 1);
    assert_eq!(camera.asked()[0].signed, "digest");
}

/// Taken up by what was found last week: the clock is looked at again before
/// anything is signed with it.
#[tokio::test]
async fn a_known_device_is_asked_for_its_time_again() {
    let camera = Camera::new(Login::Token);
    let contact = first_contact(&*camera).await;
    camera.with(|state| state.off = TimeDelta::days(-400));
    camera.says(Op::GetUsers, users());
    camera.forget();
    let call: Arc<dyn Call> = camera.clone();
    let device = Device::known(call, contact);
    read(&device, Op::GetUsers).await.unwrap();
    assert_eq!(camera.ops(), [Op::GetSystemDateAndTime, Op::GetUsers]);
}

/// Both lists of services for nobody, or only for whoever has the login.
fn hides_its_services(camera: &Camera, login_is_good: bool) {
    camera.script(move |asked| {
        let hidden = matches!(asked.op, Op::GetServices | Op::GetCapabilities);
        (hidden && (asked.signed.is_empty() || !login_is_good))
            .then(|| Ok((400, fault("NotAuthorized", "Sender not authorized"))))
    });
}

/// A device that wants a login for its list of services has said nothing about
/// what it has. "No such service" would be our invention, and for ever.
#[tokio::test]
async fn a_list_of_services_behind_a_login_is_asked_for_with_it() {
    let camera = Camera::new(Login::Token);
    hides_its_services(&camera, true);
    camera.says(Op::GetProfiles, recorded("axis_p3818_profiles"));
    let device = Device::meet(camera.clone()).await;
    assert_eq!(device.contact().services.word, Word::NeedsLogin);
    camera.forget();
    assert!(!device.profiles().await.unwrap().is_empty());
    let lists = |camera: &Camera| {
        let asked = camera.got(Op::GetServices);
        asked.iter().filter(|a| a.signed == "token").count()
    };
    assert_eq!(lists(&camera), 1);
    device.profiles().await.unwrap();
    assert_eq!(camera.got(Op::GetServices).len(), 2, "{:?}", camera.ops());
    // What is kept for the next start holds the list.
    let contact = device.contact();
    let has = |service| contact.at(service).is_some();
    assert!(has(Service::Media) && has(Service::Ptz), "{contact:?}");

    // With a login that is refused it stays unknown, after one try.
    let camera = Camera::new(Login::Token);
    hides_its_services(&camera, false);
    let device = Device::meet(camera.clone()).await;
    let why = device.lenses().await.unwrap_err();
    assert!(matches!(why, Failure::Login { .. }), "{why}");
    let why = device.lenses().await.unwrap_err();
    assert!(matches!(why, Failure::Stopped { .. }), "{why}");
    let asked = camera.asked();
    assert_eq!(asked.iter().filter(|a| !a.signed.is_empty()).count(), 1);
}

/// It was busy when it was met. Silence is silence, also in the questions that
/// look at the list first, and the next one may find it awake.
#[tokio::test]
async fn a_list_of_services_that_did_not_come_is_asked_for_again() {
    let camera = Camera::new(Login::Open);
    for op in [Op::GetServices, Op::GetCapabilities] {
        camera.says_nothing(op, NoAnswer::Timeout);
    }
    let device = Device::meet(camera.clone()).await;
    for why in [
        device.lenses().await.unwrap_err(),
        device.dome(1).await.unwrap_err(),
        device.focus_motor(1).await.unwrap_err(),
        device.key_picture("main").await.unwrap_err(),
        device.holdings().await.unwrap_err(),
    ] {
        assert_eq!(why.word(), Word::Timeout, "{why}");
    }
    camera.says(Op::GetServices, recorded("services"));
    camera.says(Op::GetProfiles, recorded("axis_p3818_profiles"));
    camera.forget();
    let (one, other) = tokio::join!(device.profiles(), device.profiles());
    assert!(!one.unwrap().is_empty() && !other.unwrap().is_empty());
    assert_eq!(camera.got(Op::GetServices).len(), 1, "once for both");
    assert_eq!(device.contact().services.word, Word::Value);
}

/// The digest holds no time, so nobody is sent to look at the camera's clock.
#[tokio::test]
async fn a_password_refused_in_the_digest_is_not_put_down_to_the_clock() {
    let camera = Camera::new(Login::Digest);
    camera.says(Op::GetUsers, users());
    let device = Device::meet(camera.clone()).await;
    read(&device, Op::GetUsers).await.unwrap();
    camera.with(|state| state.password = "another".to_owned());
    let signed = || {
        let asked = camera.asked();
        asked.iter().filter(|a| !a.signed.is_empty()).count()
    };
    let mut told = Vec::new();
    for op in [Op::GetNetworkInterfaces, Op::GetNetworkProtocols] {
        let before = signed();
        let mut asking = Box::pin(read(&device, op));
        // Until it is refused, and then nobody waits for the reason.
        while signed() == before {
            std::future::poll_fn(|cx| {
                if let std::task::Poll::Ready(answer) = asking.as_mut().poll(cx) {
                    told.push(answer.unwrap_err());
                }
                std::task::Poll::Ready(())
            })
            .await;
        }
    }
    assert_eq!(signed(), 3, "one that was right and two that were not");
    let [Failure::Login { sure: true, .. }] = &told[..] else {
        panic!("{told:?}");
    };
    assert!(!told[0].to_string().contains("clock"), "{}", told[0]);
}
