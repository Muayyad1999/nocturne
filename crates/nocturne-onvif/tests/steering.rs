//! Domes and the motor of the focus. What an order looks like to the byte
//! stands in `questions.rs`.

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use nocturne_onvif::{Class, Device, Dome, NoAnswer, Op, Place, Reached, Speed, Word, answer};
use pretty_assertions::assert_eq;
use serde_json::json;

const PAN_TILT: &str = "http://www.onvif.org/ver10/tptz/PanTiltSpaces";

/// By the schema: what the motor of a dome can do.
fn options(timeout: &str) -> Vec<u8> {
    message(&format!(
        "<tptz:GetConfigurationOptionsResponse><tptz:PTZConfigurationOptions><tt:Spaces>\
         <tt:AbsolutePanTiltPositionSpace><tt:URI>{PAN_TILT}/PositionGenericSpace</tt:URI>\
         <tt:XRange><tt:Min>-1</tt:Min><tt:Max>1</tt:Max></tt:XRange>\
         <tt:YRange><tt:Min>-1</tt:Min><tt:Max>1</tt:Max></tt:YRange></tt:AbsolutePanTiltPositionSpace>\
         <tt:ContinuousPanTiltVelocitySpace><tt:URI>{PAN_TILT}/Degrees</tt:URI>\
         <tt:XRange><tt:Min>-180</tt:Min><tt:Max>180</tt:Max></tt:XRange>\
         <tt:YRange><tt:Min>-90</tt:Min><tt:Max>90</tt:Max></tt:YRange></tt:ContinuousPanTiltVelocitySpace>\
         <tt:ContinuousPanTiltVelocitySpace><tt:URI>{PAN_TILT}/VelocityGenericSpace</tt:URI>\
         <tt:XRange><tt:Min>-0.5</tt:Min><tt:Max>1</tt:Max></tt:XRange>\
         <tt:YRange><tt:Min>-1</tt:Min><tt:Max>1</tt:Max></tt:YRange></tt:ContinuousPanTiltVelocitySpace>\
         <tt:ContinuousZoomVelocitySpace><tt:URI>u</tt:URI>\
         <tt:XRange><tt:Min>0</tt:Min><tt:Max>1</tt:Max></tt:XRange></tt:ContinuousZoomVelocitySpace>\
         </tt:Spaces>{timeout}</tptz:PTZConfigurationOptions></tptz:GetConfigurationOptionsResponse>"
    ))
}

fn timeout(min: &str, max: &str) -> String {
    format!("<tt:PTZTimeout><tt:Min>{min}</tt:Min><tt:Max>{max}</tt:Max></tt:PTZTimeout>")
}

/// A dome that was recorded.
async fn bosch() -> (Arc<Camera>, Device) {
    let camera = Camera::at(Login::Digest, Reached::new(false, "192.168.2.57", 80));
    camera.with(|state| state.answers.remove(&Op::GetServices));
    camera.says(Op::GetCapabilities, recorded("bosch_autodome_capabilities"));
    camera.says(Op::GetProfiles, recorded("bosch_autodome_profiles"));
    camera.says(Op::GetPtzStatus, recorded("bosch_autodome_status"));
    camera.says(Op::GetPresets, recorded("bosch_autodome_presets"));
    camera.says(Op::GetVideoSources, message(
        "<trt:GetVideoSourcesResponse><trt:VideoSources token=\"1\"/></trt:GetVideoSourcesResponse>",
    ));
    let device = Device::meet(camera.clone()).await;
    (camera, device)
}

fn to_the(pan: f64, tilt: f64, zoom: f64) -> Speed {
    Speed { pan, tilt, zoom }
}

fn of(push: &nocturne_onvif::Push) -> (Option<String>, Option<String>, Option<String>, String) {
    let request = nocturne_onvif::xml::read(push.request.shown().as_bytes()).unwrap();
    let axis = |path: &str, name: &str| Some(request.at(path)?.attribute(name)?.to_owned());
    (
        axis("Velocity/PanTilt", "x"),
        axis("Velocity/PanTilt", "y"),
        axis("Velocity/Zoom", "x"),
        request.said("Timeout").unwrap().to_owned(),
    )
}

fn says(
    x: &str,
    y: &str,
    zoom: &str,
    lasts: &str,
) -> (Option<String>, Option<String>, Option<String>, String) {
    (
        Some(x.to_owned()),
        Some(y.to_owned()),
        Some(zoom.to_owned()),
        lasts.to_owned(),
    )
}

#[tokio::test]
async fn a_dome_is_steered_on_its_own_scale() {
    let (camera, device) = bosch().await;
    camera.says(Op::GetPtzOptions, options(&timeout("PT1S", "PT1M")));
    let dome = device.dome(1).await.unwrap();
    assert!(dome.turns && dome.zooms && dome.finds_back && !dome.unsure);
    let half = Duration::from_millis(1400);
    // To the left it goes half as fast as to the right. Every axis is in it:
    // one that is left out goes on as it was told before.
    let push = dome.push(to_the(-1.0, 0.5, 0.0), half).unwrap();
    assert_eq!(of(&push), says("-0.5", "0.5", "0", "PT2S"));
    assert_eq!(push.ends_after, Duration::from_secs(2));
    // It told only how fast it zooms, and means the same the other way.
    let push = dome.push(to_the(0.0, 0.0, -1.0), half).unwrap();
    assert_eq!(of(&push), says("0", "0", "-1", "PT2S"));
    // Nobody gets a dome to turn for a minute with one order.
    let push = dome
        .push(to_the(1.0, 0.0, 0.0), Duration::from_secs(60))
        .unwrap();
    assert_eq!(push.ends_after, Duration::from_secs(10));
    let still = dome.stand_still().unwrap();
    assert!(
        still.shown().contains("x=\"0\"") && still.shown().contains(">PT1S<"),
        "{still:?}"
    );

    for (wrong, words) in [
        (to_the(0.0, 0.0, 0.0), "needs a direction"),
        (to_the(1.5, 0.0, 0.0), "between -1 and 1"),
        (to_the(f64::NAN, 0.0, 0.0), "between -1 and 1"),
    ] {
        let why = dome.push(wrong, half).unwrap_err().to_string();
        assert!(why.contains(words), "{why}");
    }
    assert!(device.dome(2).await.is_err());
}

#[tokio::test]
async fn an_order_lasts_as_long_as_the_device_takes() {
    let (camera, device) = bosch().await;
    for (min, max, asked, lasts) in [
        ("PT5S", "PT60S", 1, 5),
        ("PT0.5S", "PT3S", 8, 3),
        // A range nobody could steer in, or none: as asked.
        ("PT0S", "PT0S", 2, 2),
        ("nonsense", "PT3S", 4, 4),
    ] {
        camera.says(Op::GetPtzOptions, options(&timeout(min, max)));
        let dome = device.dome(1).await.unwrap();
        let push = dome
            .push(to_the(1.0, 0.0, 0.0), Duration::from_secs(asked))
            .unwrap();
        assert_eq!(
            push.ends_after,
            Duration::from_secs(lasts),
            "{min} to {max}"
        );
        assert_eq!(of(&push).3, format!("PT{lasts}S"));
    }
}

/// It answered, only not this: it can be turned all the same, and that it is
/// not sure of it is said. Silence is another thing.
#[tokio::test]
async fn a_dome_that_does_not_say_what_it_can_is_steered_as_the_standard_has_it() {
    let (camera, device) = bosch().await;
    let dome = device.dome(1).await.unwrap();
    assert!(dome.unsure && dome.turns && dome.zooms);
    let push = dome
        .push(to_the(1.0, -1.0, 0.0), Duration::from_secs(1))
        .unwrap();
    assert_eq!(of(&push), says("1", "-1", "0", "PT1S"));
    // An account that may not ask may still be let to steer.
    camera.script(|asked| {
        let refused = || Ok((400, fault("NotAuthorized", "no")));
        (asked.op == Op::GetPtzOptions).then(refused)
    });
    assert!(device.dome(1).await.unwrap().unsure);
    // A line that broke in the middle has told as little as one that is dead,
    // and what is taken from it here may be kept for months.
    let (camera, device) = bosch().await;
    for (why, word) in [
        (NoAnswer::Timeout, Word::Timeout),
        (NoAnswer::BrokenOff, Word::Broken),
        (NoAnswer::Garbled("half a line".to_owned()), Word::Broken),
    ] {
        camera.says_nothing(Op::GetPtzOptions, why);
        assert_eq!(device.dome(1).await.unwrap_err().word(), word);
    }
}

/// Steered for a look, it goes back to where it watched.
#[tokio::test]
async fn a_dome_finds_back_to_where_it_was() {
    let (camera, device) = bosch().await;
    camera.says(Op::GetPtzOptions, options(""));
    let dome = device.dome(1).await.unwrap();
    let was = device.pointing(&dome).await.unwrap();
    assert_eq!(was.stands, Some(true));
    let back = dome.go_back(&was.place.unwrap()).unwrap();
    assert_eq!(back.op(), Op::AbsoluteMove);
    let shown = back.shown();
    assert!(
        shown.contains("x=\"1\"") && shown.contains("y=\"-0.844\""),
        "{shown}"
    );
    assert!(
        shown.contains(&format!("{PAN_TILT}/PositionGenericSpace")),
        "{shown}"
    );
    assert!(dome.go_back(&Place::default()).is_err());
    let all = device.presets(&dome).await.unwrap();
    assert_eq!(all[0].name.as_deref(), Some("tabletop"));
    assert!(dome.go_to(&all[1].number).unwrap().shown().contains(">2</"));
    // Steering is not setting up: to remember a place is a change.
    let class = |request: nocturne_onvif::Request| request.op().class();
    assert_eq!(class(dome.go_to("2").unwrap()), Class::Use);
    assert_eq!(class(dome.save(Some("Gate"), None).unwrap()), Class::Change);
    assert_eq!(class(dome.forget("2").unwrap()), Class::Change);
}

#[test]
fn whether_it_still_moves_is_said_only_when_it_was_told() {
    let stands = |inside: &str| {
        let told = answer(
            Op::GetPtzStatus,
            &message(&format!(
                "<tptz:GetStatusResponse><tptz:PTZStatus>{inside}</tptz:PTZStatus></tptz:GetStatusResponse>"
            )),
        );
        told.unwrap()
    };
    let moves = |axes: &str| stands(&format!("<tt:MoveStatus>{axes}</tt:MoveStatus>"));
    assert_eq!(
        moves("<tt:PanTilt>IDLE</tt:PanTilt><tt:Zoom>MOVING</tt:Zoom>"),
        json!({"stands": false})
    );
    assert_eq!(
        moves("<tt:PanTilt>IDLE</tt:PanTilt><tt:Zoom>UNKNOWN</tt:Zoom>"),
        json!({})
    );
    assert_eq!(moves(""), json!({}));
    assert_eq!(stands("<tt:Error>NO error</tt:Error>"), json!({}));
    assert_eq!(
        stands("<tt:Error>motor blocked</tt:Error>"),
        json!({"trouble": "motor blocked"})
    );
}

/// The standard gives a running focus no end of its own, so its stop comes
/// with it.
#[tokio::test]
async fn a_running_focus_is_never_without_its_stop() {
    let (camera, device) = bosch().await;
    camera.says(Op::GetMoveOptions, message(
        "<timg:GetMoveOptionsResponse><timg:MoveOptions>\
         <tt:Absolute><tt:Position><tt:Min>0</tt:Min><tt:Max>1000</tt:Max></tt:Position></tt:Absolute>\
         <tt:Continuous><tt:Speed><tt:Min>-7</tt:Min><tt:Max>7</tt:Max></tt:Speed></tt:Continuous>\
         </timg:MoveOptions></timg:GetMoveOptionsResponse>",
    ));
    camera.says(Op::GetImagingSettings, recorded("bosch_autodome_imaging"));
    camera.says(Op::GetFocusStatus, message(
        "<timg:GetStatusResponse><timg:Status><tt:FocusStatus20><tt:Position>417</tt:Position>\
         <tt:MoveStatus>IDLE</tt:MoveStatus></tt:FocusStatus20></timg:Status></timg:GetStatusResponse>",
    ));
    let motor = device.focus_motor(1).await.unwrap();
    let run = motor.run(-1.0).unwrap();
    assert!(run.start.shown().contains(">-7</"), "{:?}", run.start);
    assert_eq!(run.stop.op(), Op::StopFocus);
    let why = motor.step(0.5).unwrap_err().to_string();
    assert!(why.contains("only runs until it is stopped"), "{why}");
    let was = device.focus_at(&motor).await.unwrap();
    assert_eq!((was.place, was.stands), (Some(417.0), Some(true)));
    assert!(motor.put(417.0).unwrap().shown().contains(">417</"));
    assert!(
        motor
            .put(1001.0)
            .unwrap_err()
            .to_string()
            .contains("0 to 1000")
    );
    assert!(motor.run(0.0).is_err());
}

#[test]
fn what_is_known_of_a_dome_can_be_kept() {
    let dome: Result<Dome, _> = serde_json::from_value(json!({
        "profile": "0", "turns": true, "zooms": false, "finds_back": false, "unsure": false,
        "across": {"min": -1, "max": 1}, "up": {"min": -1, "max": 1}, "closer": {"min": -1, "max": 1}
    }));
    let dome = dome.unwrap();
    let why = dome
        .push(to_the(0.0, 0.0, 1.0), Duration::from_secs(1))
        .unwrap_err()
        .to_string();
    assert!(why.contains("cannot zoom"), "{why}");
    let push = dome
        .push(to_the(1.0, 0.0, 0.0), Duration::from_secs(1))
        .unwrap();
    assert_eq!(
        of(&push).2,
        None,
        "an axis it does not have is not in the order"
    );
    let again: Dome = serde_json::from_value(serde_json::to_value(&dome).unwrap()).unwrap();
    assert_eq!(again, dome);
}
