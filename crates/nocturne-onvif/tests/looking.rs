//! Lenses, streams, recordings and what the device looks for by itself.

mod common;

use std::sync::Arc;

use chrono::{DateTime, TimeDelta, Utc};
use common::*;
use nocturne_onvif::{
    Device, Failure, Names, NoAnswer, Op, Profile, Reached, Recording, Relay, Stretch, What, Which,
    Word, answer, streams,
};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

fn profiles(name: &str) -> Vec<Profile> {
    serde_json::from_value(answer(Op::GetProfiles, &recorded(name)).unwrap()).unwrap()
}

/// What recorded devices really offered.
#[test]
fn the_large_picture_is_the_main_one_and_the_small_one_the_light_one() {
    let of = |name: &str, lens: &str| {
        let found = streams(&profiles(name), lens);
        assert!(!found.unsure);
        [Which::Main, Which::Light, Which::Third].map(|which| {
            let profile = found.get(which)?;
            let encoder = profile.encoder.as_ref()?;
            Some((profile.token.clone(), encoder.width?))
        })
    };
    let one = |token: &str, width: u32| Some((token.to_owned(), width));
    // A dome's autotracking stream stands between the two.
    assert_eq!(
        of("reolink_trackmix_profiles", "000"),
        [one("000", 3840), one("001", 896), one("003", 1920)]
    );
    // Two of one size are the main and the light one in the device's order;
    // JPEG is for stills.
    assert_eq!(
        of("bosch_autodome_profiles", "1"),
        [one("0", 1536), one("1", 1536), None]
    );
    assert_eq!(
        of("axis_p3818_profiles", "0"),
        [one("profile_1_h264", 1920), None, None]
    );
    // Of a lens it has no word about, it has no stream.
    assert_eq!(of("axis_p3818_profiles", "7"), [None, None, None]);
}

fn made(token: &str, encoder: Value) -> Profile {
    serde_json::from_value(json!({"token": token, "lens": "a", "encoder": encoder})).unwrap()
}

#[test]
fn a_stream_without_a_size_is_not_guessed_to_be_small() {
    // The older service has no word for H.265 and leaves it without one.
    let all = [
        made("first", json!({"token": "1", "codec": ""})),
        made(
            "second",
            json!({"token": "2", "codec": "h264", "width": 640, "height": 360}),
        ),
    ];
    let found = streams(&all, "a");
    assert!(found.unsure);
    assert_eq!(found.main.unwrap().token, "first");
    // Too small to look at on a wall: taken only when there is nothing else.
    let size = |token: &str, width: u32| {
        made(
            token,
            json!({"token": token, "codec": "h264", "width": width, "height": width / 2}),
        )
    };
    let all = [
        size("list", 176),
        size("big", 1920),
        size("wall", 640),
        size("again", 1920),
    ];
    let found = streams(&all, "a");
    let names = [Which::Main, Which::Light, Which::Third]
        .map(|which| found.get(which).unwrap().token.clone());
    assert_eq!(names, ["big", "wall", "again"]);
    let found = streams(&[size("big", 1920), size("list", 176)], "a");
    assert_eq!(found.light.unwrap().token, "list");
    // One that carries the metadata alone is no stream, and no reason to doubt
    // the sizes of the others.
    let no_picture = Profile {
        lens: None,
        encoder: None,
        ..size("metadata", 1)
    };
    let found = streams(&[no_picture, size("list", 640), size("big", 1920)], "a");
    assert!(!found.unsure);
    assert_eq!(found.main.unwrap().token, "big");
    assert_eq!(found.light.unwrap().token, "list");
    assert_eq!(found.third, None);
    // One encoder in two profiles is one stream.
    let twice = [
        size("one", 1920),
        Profile {
            token: "two".to_owned(),
            ..size("one", 1920)
        },
    ];
    assert_eq!(streams(&twice, "a").light, None);
}

async fn axis(reached: Reached) -> (Arc<Camera>, Device) {
    let camera = Camera::at(Login::Digest, reached);
    camera.with(|state| state.answers.remove(&Op::GetServices));
    camera.says(Op::GetCapabilities, recorded("axis_p3818_capabilities"));
    camera.says(Op::GetStreamUri, recorded("axis_p3818_stream"));
    camera.says(Op::GetSnapshotUri, recorded("axis_p3818_still"));
    let device = Device::meet(camera.clone()).await;
    camera.forget();
    (camera, device)
}

#[tokio::test]
async fn a_stream_is_fetched_from_the_device_as_it_was_reached() {
    let profile = profiles("axis_p3818_profiles").remove(0);
    let (_, device) = axis(Reached::new(false, "192.168.2.82", 80)).await;
    let stream = device.stream_address(&profile).await.unwrap();
    assert_eq!(
        stream.open(),
        "rtsp://192.168.2.82/onvif-media/media.amp?profile=profile_1_h264&sessiontimeout=60&streamtype=unicast"
    );
    assert!(!stream.is_secret());
    let still = device.still_address(&profile).await.unwrap();
    assert_eq!(still.scheme(), "http");
    // The same device somewhere else: what it names is not where we are, and
    // nothing of ours goes there.
    let (_, device) = axis(Reached::new(false, "203.0.113.7", 80)).await;
    let why = device.stream_address(&profile).await.unwrap_err();
    assert!(matches!(&why, Failure::Elsewhere(_)), "{why}");
    // "It has none" would send somebody looking in the wrong place.
    for why in [
        device.focus_motor(1).await.unwrap_err(),
        device
            .sheet()
            .read("video.main", &nocturne_onvif::Target::channel(1))
            .await
            .unwrap_err(),
    ] {
        assert!(matches!(&why, Failure::Elsewhere(_)), "{why}");
    }
}

/// A recorder or a card with film: three tracks, and a search that gives its
/// answers in pieces.
///
/// Everything asked for lies behind it, by two hours of its own clock.
async fn recorder(pieces: Vec<Said>) -> (Arc<Camera>, Device) {
    recorder_at(pieces, TimeDelta::hours(2)).await
}

async fn recorder_at(pieces: Vec<Said>, off: TimeDelta) -> (Arc<Camera>, Device) {
    let camera = Camera::new(Login::Digest);
    camera.with(|state| state.off = off);
    let mut pieces = pieces.into_iter();
    camera.says(Op::FindRecordings, recorded("recordings_begun"));
    camera.says(Op::FindEvents, recorded("events_begun"));
    camera.says(Op::EndSearch, message("<tse:EndSearchResponse/>"));
    camera.script(move |asked| match asked.op {
        Op::GetEventSearchResults | Op::GetRecordingSearchResults => pieces.next(),
        _ => None,
    });
    let device = Device::meet(camera.clone()).await;
    camera.forget();
    (camera, device)
}

fn at(minutes: i64) -> DateTime<Utc> {
    start() + TimeDelta::minutes(minutes)
}

fn piece(state: &str, results: &[String]) -> Said {
    Ok((
        200,
        message(&format!(
            "<tse:GetEventSearchResultsResponse><tse:ResultList><tt:SearchState>{state}</tt:SearchState>{}\
         </tse:ResultList></tse:GetEventSearchResultsResponse>",
            results.concat()
        )),
    ))
}

fn result(
    minutes: i64,
    track: &str,
    topic: &str,
    standing: bool,
    name: &str,
    value: &str,
) -> String {
    let time = at(minutes).to_rfc3339();
    format!(
        "<tt:Result><tt:RecordingToken>OnvifRecordingToken_1</tt:RecordingToken><tt:TrackToken>{track}</tt:TrackToken>\
         <tt:Time>{time}</tt:Time><tt:Event><wsnt:Topic>{topic}</wsnt:Topic><wsnt:Message>\
         <tt:Message UtcTime=\"{time}\"><tt:Source/><tt:Data><tt:SimpleItem Name=\"{name}\" Value=\"{value}\"/></tt:Data>\
         </tt:Message></wsnt:Message></tt:Event><tt:StartStateEvent>{standing}</tt:StartStateEvent></tt:Result>"
    )
}

fn film(minutes: i64, track: &str, there: bool) -> String {
    let topic = "tns1:RecordingHistory/Track/State";
    result(
        minutes,
        track,
        topic,
        false,
        "IsDataPresent",
        if there { "true" } else { "false" },
    )
}

fn stretches(all: &[(i64, i64)]) -> Vec<Stretch> {
    all.iter()
        .map(|(from, to)| Stretch {
            from: at(*from),
            to: at(*to),
        })
        .collect()
}

async fn the_recording(device: &Device) -> Recording {
    device.recordings().await.unwrap().found.remove(0)
}

/// Between its first and its last picture a recording has holes, and a bar
/// that shows none of them has sent somebody looking for a film that is not
/// there.
#[tokio::test]
async fn the_gaps_in_a_recording_are_seen() {
    let (camera, device) = recorder(vec![
        Ok((200, recorded("recordings"))),
        piece("Searching", &[film(0, "videotracktoken_1", true)]),
        piece("Searching", &[]),
        piece(
            "Completed",
            &[
                film(40, "videotracktoken_1", true),
                film(30, "videotracktoken_1", false),
                // Sound alone is no film.
                film(5, "audiotracktoken_1", true),
            ],
        ),
    ])
    .await;
    let recording = the_recording(&device).await;
    assert_eq!(recording.tracks.len(), 3);
    assert_eq!(recording.running, Some(false));
    camera.forget();
    let found = device
        .film_of(&recording, at(0), at(60))
        .await
        .unwrap()
        .unwrap();
    assert!(found.whole);
    assert_eq!(found.found, stretches(&[(0, 30), (40, 60)]));
    use Op::{EndSearch, FindEvents, GetEventSearchResults as More};
    assert_eq!(camera.ops(), [FindEvents, More, More, More, EndSearch]);
    let asked = camera.got(FindEvents).remove(0).body();
    assert_eq!(asked.said("StartPoint"), Some("2026-12-25T09:30:00Z"));
    assert_eq!(asked.said("IncludeStartState"), Some("true"));
    assert_eq!(
        camera.got(EndSearch).remove(0).body().said("SearchToken"),
        Some("SearchToken[1]")
    );
}

#[tokio::test]
async fn a_track_whose_first_word_is_an_end_had_film_before_it() {
    let (_, device) = recorder(vec![
        Ok((200, recorded("recordings"))),
        piece(
            "Completed",
            &[
                film(20, "videotracktoken_1", false),
                film(50, "videotracktoken_1", true),
            ],
        ),
    ])
    .await;
    let recording = the_recording(&device).await;
    let found = device
        .film_of(&recording, at(10), at(60))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.found, stretches(&[(10, 20), (50, 60)]));
}

/// Somebody who looks at today asks until midnight. What is being filmed has
/// no end yet, and film of this evening does not exist at noon. Its own clock
/// says what noon is.
#[tokio::test]
async fn what_is_being_filmed_ends_now_and_not_at_midnight() {
    let pieces = vec![
        Ok((200, recorded("recordings"))),
        piece("Completed", &[film(0, "videotracktoken_1", true)]),
        piece("Completed", &[film(0, "videotracktoken_1", true)]),
    ];
    let (camera, device) = recorder_at(pieces, TimeDelta::minutes(30)).await;
    camera.wait(std::time::Duration::from_secs(600));
    let recording = the_recording(&device).await;
    for (until, ends) in [(900, 40), (20, 20)] {
        let found = device.film_of(&recording, at(0), at(until)).await;
        let found = found.unwrap().unwrap().found;
        // A camera tells its time in whole seconds.
        let off = (found[0].to - at(ends)).abs();
        assert!(
            off <= TimeDelta::seconds(1),
            "asked until {until}: {found:?}"
        );
        assert_eq!((found.len(), found[0].from), (1, at(0)));
    }
}

/// A track of sound that stops says nothing about the picture, and "no film"
/// would send nobody looking for it.
#[tokio::test]
async fn a_word_about_the_sound_alone_is_no_word_about_the_film() {
    let (_, device) = recorder(vec![
        Ok((200, recorded("recordings"))),
        piece("Completed", &[film(5, "audiotracktoken_1", false)]),
    ])
    .await;
    let recording = the_recording(&device).await;
    let found = device.film_of(&recording, at(0), at(60)).await.unwrap();
    assert_eq!(found, None);
}

/// "It does not tell" and "there is none" are two answers.
#[tokio::test]
async fn a_device_that_tells_nothing_about_gaps_shows_no_solid_bar() {
    let (_, device) = recorder(vec![
        Ok((200, recorded("recordings"))),
        piece("Completed", &[]),
    ])
    .await;
    let recording = the_recording(&device).await;
    assert_eq!(
        device.film_of(&recording, at(0), at(60)).await.unwrap(),
        None
    );

    let (_, device) = recorder(vec![
        Ok((200, recorded("recordings"))),
        piece("Completed", &[film(0, "videotracktoken_1", false)]),
    ])
    .await;
    let recording = the_recording(&device).await;
    let found = device
        .film_of(&recording, at(0), at(60))
        .await
        .unwrap()
        .unwrap();
    assert!(found.found.is_empty() && found.whole);
}

#[tokio::test]
async fn a_search_that_never_ends_is_ended_by_us_and_says_it_is_not_all() {
    // It goes on and on without a word.
    let nothing = message(
        "<tse:GetRecordingSearchResultsResponse><tse:ResultList><tt:SearchState>Searching\
         </tt:SearchState></tse:ResultList></tse:GetRecordingSearchResultsResponse>",
    );
    let (camera, device) = recorder(vec![Ok((200, nothing)); 500]).await;
    let found = device.recordings().await.unwrap();
    assert!(!found.whole && found.found.is_empty());
    assert!(camera.got(Op::GetRecordingSearchResults).len() < 20);
    assert_eq!(camera.ops().last(), Some(&Op::EndSearch));

    // It gives more than anybody can look at.
    let many: Vec<String> = (0..100)
        .map(|n| film(n, "videotracktoken_1", n % 2 == 0))
        .collect();
    let mut all = vec![Ok((200, recorded("recordings")))];
    all.extend(vec![piece("Searching", &many); 1000]);
    let (camera, device) = recorder(all).await;
    let recording = the_recording(&device).await;
    let found = device
        .film_of(&recording, at(0), at(60))
        .await
        .unwrap()
        .unwrap();
    assert!(!found.whole);
    assert_eq!(camera.got(Op::GetEventSearchResults).len(), 200);

    // It hands them out one by one, half a second each: that would be a wait
    // of three hours for whoever opened the page.
    let mut all = vec![Ok((200, recorded("recordings")))];
    all.extend((0..5000).map(|n| {
        let one = film(n % 60, "videotracktoken_1", n % 2 == 0);
        piece("Searching", &[one])
    }));
    let (camera, device) = recorder(all).await;
    let recording = the_recording(&device).await;
    camera.with(|state| state.takes = std::time::Duration::from_millis(500));
    let found = device.film_of(&recording, at(0), at(60)).await.unwrap();
    assert!(!found.unwrap().whole);
    assert_eq!(camera.got(Op::GetEventSearchResults).len(), 240);
    assert_eq!(camera.ops().last(), Some(&Op::EndSearch));

    // It breaks off in the middle: what was found is there, and not called all.
    // What came after the last word nobody has seen, and it is no film.
    let (camera, device) = recorder(vec![
        Ok((200, recorded("recordings"))),
        piece("Searching", &[film(0, "videotracktoken_1", true)]),
        piece("Searching", &[film(20, "videotracktoken_1", false)]),
        piece("Searching", &[film(30, "videotracktoken_1", true)]),
        Err(NoAnswer::Closed),
    ])
    .await;
    let recording = the_recording(&device).await;
    let found = device
        .film_of(&recording, at(0), at(60))
        .await
        .unwrap()
        .unwrap();
    assert!(!found.whole);
    assert_eq!(found.found, stretches(&[(0, 20)]));
    drop(camera);

    // One that only never says that it is done has told all there is.
    let mut all = vec![Ok((200, recorded("recordings")))];
    all.push(piece("Searching", &[film(0, "videotracktoken_1", true)]));
    all.extend(vec![piece("Searching", &[]); 20]);
    let (_, device) = recorder_at(all, TimeDelta::minutes(90)).await;
    let recording = the_recording(&device).await;
    let found = device.film_of(&recording, at(0), at(60)).await.unwrap();
    let found = found.unwrap();
    assert!(!found.whole);
    assert_eq!(found.found, stretches(&[(0, 60)]));

    // Silence from the beginning is no empty list.
    let (_, device) = recorder(vec![Err(NoAnswer::Timeout)]).await;
    assert_eq!(device.recordings().await.unwrap_err().word(), Word::Timeout);
}

#[tokio::test]
async fn what_moved_in_a_film_is_told_by_the_cameras_own_notes() {
    let motion = "tns1:RuleEngine/CellMotionDetector/Motion";
    let (_, device) = recorder(vec![
        Ok((200, recorded("recordings"))),
        piece(
            "Completed",
            &[
                result(0, "metadatatracktoken_1", motion, true, "IsMotion", "false"),
                result(7, "metadatatracktoken_1", motion, false, "IsMotion", "true"),
            ],
        ),
    ])
    .await;
    let recording = the_recording(&device).await;
    let found = device
        .seen_in(&recording, at(0), at(60), &Names::standard())
        .await
        .unwrap();
    let words: Vec<_> = found
        .found
        .iter()
        .map(|e| (e.what, e.state, e.standing, e.at))
        .collect();
    assert_eq!(
        words,
        [
            (Some(What::Motion), Some(false), true, Some(at(0))),
            (Some(What::Motion), Some(true), false, Some(at(7))),
        ]
    );
}

/// A camera notes who signed in, and some note with what.
#[tokio::test]
async fn a_password_in_what_is_kept_beside_the_film_is_not_repeated() {
    let own = PASSWORD.replace('&', "&amp;").replace('<', "&lt;");
    let value = format!("by {}", own.replace('"', "&quot;"));
    let topic = "tns1:VideoSource/SignIn";
    let (camera, device) = recorder(vec![
        Ok((200, recorded("recordings"))),
        piece("Completed", &[result(1, "m", topic, false, "How", &value)]),
    ])
    .await;
    let recording = the_recording(&device).await;
    camera.with(|state| state.login = Login::Digest);
    let found = device
        .seen_in(&recording, at(0), at(60), &Names::standard())
        .await
        .unwrap();
    assert_eq!(found.found[0].data["How"], "by ***");

    let rules = format!(
        "<tan:GetRulesResponse xmlns:tan=\"http://www.onvif.org/ver20/analytics/wsdl\">\
         <tan:Rule Name=\"send\" Type=\"tt:Send\"><tt:Parameters>\
         <tt:SimpleItem Name=\"With\" Value=\"{value}\"/></tt:Parameters></tan:Rule>\
         </tan:GetRulesResponse>"
    );
    camera.says(Op::GetRules, message(&rules));
    let found = device.rules("a").await.unwrap();
    assert_eq!(found[0].values["With"], "by ***");
}

#[tokio::test]
async fn film_is_played_from_the_device_itself() {
    let (camera, device) = recorder(vec![]).await;
    camera.says(Op::GetReplayUri, recorded("replay"));
    // Recorded at 192.168.1.136, and we are at 192.0.2.14.
    let why = device.replay_address("x").await.unwrap_err();
    assert!(matches!(why, Failure::Elsewhere(_)), "{why}");
    camera.moved_to("192.168.1.136");
    let to = device.replay_address("x").await.unwrap();
    assert_eq!(
        (to.scheme(), to.host(), to.port()),
        ("rtsp", "192.168.1.136", 554)
    );
    camera.with(|state| {
        state
            .answers
            .insert(Op::GetReplayUri, Ok((400, recorded("replay_unknown"))))
    });
    let why = device.replay_address("x").await.unwrap_err();
    assert!(why.to_string().contains("Recording not found"), "{why}");
}

/// By the schema: nobody has published these answers.
#[tokio::test]
async fn relays_inputs_and_rules_are_read() {
    let camera = Camera::new(Login::Digest);
    camera.says(Op::GetRelayOutputs, message(
        "<tds:GetRelayOutputsResponse>\
         <tds:RelayOutputs token=\"gate\"><tt:Properties><tt:Mode>Monostable</tt:Mode>\
         <tt:DelayTime>PT2.5S</tt:DelayTime><tt:IdleState>open</tt:IdleState></tt:Properties></tds:RelayOutputs>\
         <tds:RelayOutputs token=\"lamp\"><tt:Properties><tt:Mode>Bistable</tt:Mode>\
         <tt:DelayTime>PT2.5S</tt:DelayTime><tt:IdleState>closed</tt:IdleState></tt:Properties></tds:RelayOutputs>\
         </tds:GetRelayOutputsResponse>",
    ));
    let device = Device::meet(camera.clone()).await;
    let relays = device.relays().await.unwrap();
    assert_eq!(
        relays,
        [
            Relay {
                token: "gate".to_owned(),
                falls_back_s: Some(2.5),
                rests_open: Some(true)
            },
            // It stays as it was put, whatever delay is written beside it.
            Relay {
                token: "lamp".to_owned(),
                falls_back_s: None,
                rests_open: Some(false)
            },
        ]
    );
    let request = relays[0].switch(true).unwrap();
    assert!(request.shown().contains(">gate</") && request.shown().contains(">active</"));

    let rules = answer(Op::GetRules, &message(
        "<tan:GetRulesResponse xmlns:tan=\"http://www.onvif.org/ver20/analytics/wsdl\">\
         <tan:Rule Name=\"Gate\" Type=\"tt:LineDetector\"><tt:Parameters>\
         <tt:SimpleItem Name=\"Direction\" Value=\"Any\"/><tt:ElementItem Name=\"Segments\"/></tt:Parameters></tan:Rule>\
         </tan:GetRulesResponse>",
    ))
    .unwrap();
    assert_eq!(
        rules,
        json!([{"name": "Gate", "kind": "LineDetector", "values": {"Direction": "Any"}}])
    );
    let inputs = answer(Op::GetDigitalInputs, &message(
        "<tmd:GetDigitalInputsResponse xmlns:tmd=\"http://www.onvif.org/ver10/deviceIO/wsdl\">\
         <tmd:DigitalInputs token=\"1\" IdleState=\"closed\"/><tmd:DigitalInputs token=\"2\"/></tmd:GetDigitalInputsResponse>",
    ))
    .unwrap();
    assert_eq!(
        inputs,
        json!([{"token": "1", "rests_open": false}, {"token": "2"}])
    );
}
