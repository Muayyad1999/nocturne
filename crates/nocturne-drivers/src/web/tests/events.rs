//! The one long answer in which a device reports by itself.

use super::super::events::{Listener, MAX_PART, Report, State};
use super::bench::documented;
use super::refused::{eye, mistakes};
use super::{make, registry};
use crate::profile::Origin;

fn stream(id: &str) -> Vec<u8> {
    documented(id, "listen", None).expect("a stream").body
}

fn heard(listener: &mut Listener<'_>, bytes: &[u8], size: usize) -> Vec<Report> {
    bytes
        .chunks(size)
        .flat_map(|piece| listener.hear(piece))
        .collect()
}

fn event(what: &'static str, theirs: &str, state: State, channel: u32, at: Option<&str>) -> Report {
    Report::Event {
        what: (!what.is_empty()).then_some(what),
        theirs: theirs.into(),
        state,
        channel: Some(channel),
        at: at.map(Into::into),
    }
}

#[test]
fn what_a_camera_reports_is_read_whatever_pieces_it_comes_in() {
    let dahua = vec![
        Report::Beat,
        event("motion", "VideoMotion", State::Start, 1, None),
        event("motion", "VideoMotion", State::Stop, 1, None),
        event("", "NewFile", State::Pulse, 1, None),
    ];
    let hikvision = vec![
        Report::Beat,
        event(
            "motion",
            "VMD",
            State::Start,
            1,
            Some("2026-12-25T10:05:07+01:00"),
        ),
        event(
            "motion",
            "VMD",
            State::Stop,
            1,
            Some("2026-12-25T10:05:07+01:00"),
        ),
    ];
    for (id, wanted) in [("dahua_camera", dahua), ("hikvision_camera", hikvision)] {
        let make = make(id);
        let bytes = stream(id);
        let with_returns: Vec<u8> = String::from_utf8(bytes.clone())
            .expect("text")
            .replace("\r\n", "\n")
            // Only the lines of the envelope: the length counts the others.
            .split('\n')
            .map(|line| match line {
                line if line.starts_with("--") || line.starts_with("Content-") => {
                    format!("{line}\r\n")
                }
                "" => "\r\n".to_string(),
                line => format!("{line}\n"),
            })
            .collect::<String>()
            .into_bytes();
        for bytes in [&bytes, &with_returns] {
            for size in [1, 2, 3, 7, 64, 1_000_000] {
                let (request, mut listener) = make.listener().expect("it reports");
                assert_eq!(request, "listen");
                assert_eq!(heard(&mut listener, bytes, size), wanted, "{id} by {size}");
            }
        }
    }
    assert_eq!(make("dahua_camera").beat_s(), Some(5));
    // A Uniview reports by the standard's own way, and nothing is read here.
    assert!(make("uniview_camera").listener().is_none());
}

#[test]
fn a_recorder_says_by_number_which_of_its_cameras_it_was() {
    let make = make("dahua_recorder");
    let (_, mut listener) = make.listener().expect("it reports");
    let part = "--b\r\n\r\nCode=CrossLineDetection;action=Start;index=6;data={\"a\":\";index=0;\"}\r\n--b\r\n";
    assert_eq!(
        listener.hear(part.as_bytes()),
        [event("line", "CrossLineDetection", State::Start, 7, None)],
        "counted from nought there, and what stands in `data` is not looked at"
    );
}

#[test]
fn a_loss_of_the_picture_is_an_event_and_its_contrary_is_only_a_beat() {
    let make = make("hikvision_camera");
    let (_, mut listener) = make.listener().expect("it reports");
    let part = |state: &str| {
        format!(
            "--b\nContent-Type: application/xml\n\n<EventNotificationAlert><channelID>1</channelID><eventType>videoloss</eventType><eventState>{state}</eventState></EventNotificationAlert>\n"
        )
    };
    let bytes = format!("{}{}--b\n", part("active"), part("inactive"));
    assert_eq!(
        listener.hear(bytes.as_bytes()),
        [
            event("no_signal", "videoloss", State::Start, 1, None),
            Report::Beat
        ]
    );
}

#[test]
fn one_part_that_cannot_be_read_does_not_cost_the_next_one() {
    let make = make("dahua_camera");
    let good = "--b\nContent-Length: 36\n\nCode=VideoMotion;action=Stop;index=0\n";
    let wanted = event("motion", "VideoMotion", State::Stop, 1, None);
    for (what, bad) in [
        ("no event in it", "--b\n\nsomething else\n".to_string()),
        (
            "a length that is a lie",
            format!("--b\nContent-Length: {}\n\nCode=", MAX_PART + 1),
        ),
        (
            "a head without an end",
            format!("--b\nX: {}\n", "y".repeat(9_000)),
        ),
        (
            "a boundary without an end",
            format!("--{}\n", "b".repeat(9_000)),
        ),
        (
            "more than any part has",
            format!("--b\n\nCode=A;data={}\n", "x".repeat(MAX_PART + 20_000)),
        ),
        (
            "a word of a kilobyte",
            format!("--b\n\nCode={};action=Start;index=0\n", "x".repeat(1_000)),
        ),
    ] {
        for size in [1_460, 9_999_999] {
            let (_, mut listener) = make.listener().expect("it reports");
            let bytes = format!("{bad}{good}{good}");
            let told = heard(&mut listener, bytes.as_bytes(), size);
            assert_eq!(told.first(), Some(&Report::Unreadable), "{what}");
            assert_eq!(told.last(), Some(&wanted), "{what}: {told:?}");
            assert!(told.len() <= 4, "{what}: {told:?}");
        }
    }
    // What stands before the first boundary is nobody's, and no fault.
    let (_, mut listener) = make.listener().expect("it reports");
    let told = heard(
        &mut listener,
        format!("preamble -- here\r\n{good}").as_bytes(),
        5,
    );
    assert_eq!(told, [wanted]);
}

/// Byte by byte, a part that never ends costs what it weighs: the buffer is
/// not looked through from its beginning for each one.
#[test]
fn a_device_that_dribbles_costs_no_more_than_another() {
    let make = make("dahua_camera");
    let (_, mut listener) = make.listener().expect("it reports");
    let begun = std::time::Instant::now();
    listener.hear(b"--b\n\nCode=A;data=");
    for _ in 0..600_000 {
        listener.hear(b"x");
    }
    // Looked through from the beginning these are 180 thousand million steps.
    assert!(begun.elapsed().as_secs() < 20, "{:?}", begun.elapsed());
}

#[test]
fn a_topic_of_the_makers_own_reaches_the_engine_that_pulls() {
    let hall = "id: hall\nname: Hall\nvendor: Acme\nkind: camera\nextends: onvif_camera\nmaturity: experimental\ndetect: {identity: {speaks: onvif, kind: [camera]}}\nevents: [{onvif: PullPoint, names: {tns1:RuleEngine/MyRuleDetector/PeopleDetect: person}}]\n";
    let mut registry = registry();
    let platform = registry.add(hall, Origin::User).expect("a file");
    let hall = platform.profile.web.clone().expect("a camera's file");
    assert_eq!(
        hall.topics(),
        [(
            "tns1:RuleEngine/MyRuleDetector/PeopleDetect".to_string(),
            "person".to_string()
        )]
    );
    assert!(make("onvif_camera").topics().is_empty());

    let told = |events: &str| {
        mistakes(&eye(
            "limits: {streams: 2",
            &format!("events: [{{onvif: PullPoint, {events}}}]\nlimits: {{streams: 2"),
        ))
    };
    assert_eq!(told("names: {a/b: motion}"), Vec::<String>::new());
    // A key that is taken and never looked at would be believed.
    for (events, why) in [
        ("names: {a/b: burglar}", "no event of ours"),
        ("beat_s: 5", "means nothing beside `onvif`"),
        ("map: {what: kind}", "means nothing beside `onvif`"),
    ] {
        let told = told(events);
        assert!(
            told.iter()
                .any(|line| line.starts_with("events[0]") && line.contains(why)),
            "{events}: {told:#?}"
        );
    }
}
