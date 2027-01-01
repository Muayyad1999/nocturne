//! Every table of numbers and names in the files against the makers' own.
//!
//! The rows below are written down from the documents, in the makers' order
//! and in few words of ours, and not from the files: a slip in a file has to
//! be made here a second time to pass. What a table of a maker holds and we
//! have no word for stands here too, as `-`.
//!
//! Where they come from:
//! * Dahua: the programming interface for cameras and recorders as Intelbras
//!   prints it, V3.35 (`HTTP API`), by chapter.
//! * Uniview: `LightAPI` V3.00, by the name of the block.
//! * Hikvision: the `ISAPI` general guide and the IP camera guide V2.6.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

/// Keys under which a file says "our word: theirs".
const TABLES: [&str; 9] = [
    "as", "codes", "states", "reasons", "power", "days", "kinds", "watch", "names",
];

/// One table of a maker: in which files it is used, at which places (a place
/// is matched by its end), and its rows: theirs, ours, and what it means.
struct Table {
    make: &'static str,
    places: &'static [&'static str],
    rows: Vec<(Value, &'static str, &'static str)>,
}

fn table(
    make: &'static str,
    places: &'static [&'static str],
    rows: &[(Value, &'static str, &'static str)],
) -> Table {
    Table {
        make,
        places,
        rows: rows.to_vec(),
    }
}

fn of_the_makers() -> Vec<Table> {
    let n = |number: i64| json!(number);
    let t = |text: &str| json!(text);
    let week = |first: i64, sunday: i64| -> Vec<(Value, &'static str, &'static str)> {
        let mut days: Vec<_> = ["mon", "tue", "wed", "thu", "fri", "sat"]
            .into_iter()
            .enumerate()
            .map(|(at, day)| (json!(first + at as i64), day, "a day"))
            .collect();
        days.push((json!(sunday), "sun", "a day"));
        days
    };
    let mut dahua_restart = week(1, 0);
    dahua_restart.push((n(-1), "never", "never restarts by itself"));
    dahua_restart.push((n(7), "daily", "every day"));
    let mut dahua_days = week(1, 0);
    dahua_days.push((n(7), "-", "a holiday"));
    let mut uniview_days = week(1, 7);
    uniview_days.push((n(8), "-", "a holiday"));
    vec![
        // 4.8.1: netInterface, ConnStatus.
        table(
            "dahua",
            &["reads.network[0].map.up.as"],
            &[
                (t("Connected"), "true", "the line stands"),
                (t("Inexistence"), "-", "no such network"),
                (t("Down"), "false", "closed"),
                (t("Disconn"), "false", "not connected"),
                (t("Connecting"), "-", "being connected"),
            ],
        ),
        // 6.1.3: getDeviceAllInfo, State.
        table(
            "dahua",
            &["reads.storage[0].map.state.as"],
            &[
                (t("Error"), "bad", "its state cannot be had"),
                (t("Initializing"), "starting", "it is being asked"),
                (t("Success"), "good", "its state is there"),
            ],
        ),
        // 4.7.11: LoginAuthCtrl.PriSvrPolicy.
        table(
            "dahua",
            &["safe_login[0].keys.enabled.as"],
            &[
                (n(1), "true", "only the safe login"),
                (n(2), "false", "older devices too"),
            ],
        ),
        // 4.8.2: AccessFilter.Type.
        table(
            "dahua",
            &["network.allow[0].keys.kind.as"],
            &[
                (t("TrustList"), "only", "only who is listed"),
                (t("BannedList"), "never", "everybody but who is listed"),
            ],
        ),
        // 4.8.11: NTP.Enable.
        table(
            "dahua",
            &["time.source[0].keys.kind.as"],
            &[
                (json!(true), "ntp", "it asks a time server"),
                (json!(false), "manual", "it does not"),
            ],
        ),
        // 4.8.11: NTP.TimeZone, number and distance. Ours is in minutes.
        table(
            "dahua",
            &["time.zone[0].keys.offset_min.as"],
            &[
                (n(0), "0", "GMT+00:00"),
                (n(1), "60", "GMT+01:00"),
                (n(2), "120", "GMT+02:00"),
                (n(3), "180", "GMT+03:00"),
                (n(4), "210", "GMT+03:30"),
                (n(5), "240", "GMT+04:00"),
                (n(6), "270", "GMT+04:30"),
                (n(7), "300", "GMT+05:00"),
                (n(8), "330", "GMT+05:30"),
                (n(9), "345", "GMT+05:45"),
                (n(10), "360", "GMT+06:00"),
                (n(11), "390", "GMT+06:30"),
                (n(12), "420", "GMT+07:00"),
                (n(13), "480", "GMT+08:00"),
                (n(14), "540", "GMT+09:00"),
                (n(15), "570", "GMT+09:30"),
                (n(16), "600", "GMT+10:00"),
                (n(17), "660", "GMT+11:00"),
                (n(18), "720", "GMT+12:00"),
                (n(19), "780", "GMT+13:00"),
                (n(20), "-60", "GMT-01:00"),
                (n(21), "-120", "GMT-02:00"),
                (n(22), "-180", "GMT-03:00"),
                (n(23), "-210", "GMT-03:30"),
                (n(24), "-240", "GMT-04:00"),
                (n(25), "-300", "GMT-05:00"),
                (n(26), "-360", "GMT-06:00"),
                (n(27), "-420", "GMT-07:00"),
                (n(28), "-480", "GMT-08:00"),
                (n(29), "-540", "GMT-09:00"),
                (n(30), "-600", "GMT-10:00"),
                (n(31), "-660", "GMT-11:00"),
                (n(32), "-720", "GMT-12:00"),
                (n(33), "-270", "GMT-04:30"),
                (n(34), "630", "GMT+10:30"),
                (n(35), "840", "GMT+14:00"),
                (n(36), "-570", "GMT-09:30"),
                (n(37), "510", "GMT+08:30"),
                (n(38), "525", "GMT+08:45"),
                (n(39), "765", "GMT+12:45"),
            ],
        ),
        // 4.6.4: Locales, Week and Day.
        table(
            "dahua",
            &["summer[0].keys.from_week.as", "summer[0].keys.to_week.as"],
            &[
                (n(1), "first", "first"),
                (n(2), "second", "second"),
                (n(3), "third", "third"),
                (n(4), "fourth", "fourth"),
                (n(-1), "last", "last"),
                (n(0), "-", "by the day of the month"),
            ],
        ),
        table(
            "dahua",
            &["summer[0].keys.from_day.as", "summer[0].keys.to_day.as"],
            &week(1, 0),
        ),
        // 4.10.2 and 4.9.1: the first number of a TimeSection is the day.
        table(
            "dahua",
            &[
                "record.week[0].keys.week.days",
                "picture.hours[0].keys.week.days",
                "motion.week[0].keys.week.days",
            ],
            &dahua_days,
        ),
        // 4.10.2: the bits of the number before the hours of a recording.
        table(
            "dahua",
            &["record.week[0].keys.week.kinds"],
            &[
                (n(1), "always", "regular"),
                (n(2), "motion", "motion"),
                (n(4), "alarm", "alarm"),
                (n(8), "-", "card number"),
            ],
        ),
        // Seen on cameras, in no document: the same field of a picture's hours means the day's set.
        table(
            "dahua",
            &["picture.hours[0].keys.week.kinds"],
            &[(n(0), "always", "the day's set")],
        ),
        table(
            "dahua",
            &["motion.week[0].keys.week.kinds"],
            &[(n(1), "always", "on"), (n(0), "-", "off")],
        ),
        // 4.10.3: RecordMode.Mode.
        table(
            "dahua",
            &["record.mode[0].keys.mode.as"],
            &[
                (n(0), "by_plan", "by the plan"),
                (n(1), "always", "by hand"),
                (n(2), "never", "stopped"),
            ],
        ),
        // 4.6.18: AutoMaintain.AutoRebootDay.
        table("dahua", &["weekly_restart[0].keys.day.as"], &dahua_restart),
        // 4.5.3: the names of the sizes, for PAL.
        table(
            "dahua",
            &["map.sizes.as"],
            &[
                (t("CIF"), "352x288", ""),
                (t("NHD"), "640x360", ""),
                (t("VGA"), "640x480", ""),
                (t("D1"), "704x576", ""),
                (t("720P"), "1280x720", ""),
                (t("720"), "1280x720", "as the limits write it"),
                (t("1_3M"), "1280x960", ""),
                (t("SXGA"), "1280x1024", ""),
                (t("UXGA"), "1600x1200", ""),
                (t("1080P"), "1920x1080", ""),
                (t("1080"), "1920x1080", "as the limits write it"),
                (t("3M"), "2048x1536", ""),
                (t("5_1M"), "2560x1920", ""),
                (t("QFHD"), "3840x2160", ""),
            ],
        ),
        // 4.5.4: Encode, Video.Compression and BitRateControl.
        table(
            "dahua",
            &["keys.codec.as", "map.codecs.as"],
            &[
                (t("H.264"), "h264", ""),
                (t("H.265"), "h265", ""),
                (t("MJPG"), "mjpeg", ""),
                (t("MPEG4"), "-", "older than what we offer"),
            ],
        ),
        table(
            "dahua",
            &["keys.rate.as"],
            &[(t("CBR"), "cbr", ""), (t("VBR"), "vbr", "")],
        ),
        // 4.5.10: VideoStandard.
        table(
            "dahua",
            &["video.hz[0].keys.hz.as"],
            &[
                (t("PAL"), "50", "50 half pictures"),
                (t("NTSC"), "60", "60 half pictures"),
            ],
        ),
        // 5.2.1: VideoInExposure.AntiFlicker.
        table(
            "dahua",
            &["picture.hz[0].keys.hz.as"],
            &[
                (n(0), "0", "outdoors: none"),
                (n(1), "50", "50 Hz"),
                (n(2), "60", "60 Hz"),
            ],
        ),
        // 5.4.1: VideoInWhiteBalance.Mode.
        table(
            "dahua",
            &["picture.white[0].keys.mode.as"],
            &[
                (t("Auto"), "auto", ""),
                (t("Indoor"), "indoor", ""),
                (t("Outdoor"), "outdoor", ""),
                (t("ATW"), "-", "follows by itself"),
                (t("Manual"), "manual", ""),
                (t("Sodium"), "-", "sodium lamps"),
                (t("Natural"), "natural", ""),
                (t("StreetLamp"), "street", ""),
                (t("ManualDatum"), "-", "by a spot of the picture"),
            ],
        ),
        // 5.3.1: VideoInBacklight.Mode.
        table(
            "dahua",
            &["picture.backlight[0].keys.mode.as"],
            &[
                (t("Off"), "none", ""),
                (t("Backlight"), "blc", ""),
                (t("GlareInhibition"), "hlc", ""),
                (t("WideDynamic"), "wdr", ""),
                (t("SSA"), "auto", "by the scene"),
            ],
        ),
        // 5.5.1: VideoInDayNight.Mode.
        table(
            "dahua",
            &["picture.daynight[0].keys.mode.as"],
            &[
                (t("Color"), "colour", "always in colour"),
                (t("Brightness"), "auto", "by itself"),
                (t("BlackWhite"), "bw", "always black and white"),
                (t("Photoresistor"), "-", "by the light sensor"),
                (t("Gain"), "-", "by the gain"),
                (t("Timing"), "-", "by the clock"),
            ],
        ),
        // 8.3.3: Lighting_V2.Mode.
        table(
            "dahua",
            &["picture.lamps[0].keys.mode.as"],
            &[
                (t("Auto"), "auto", ""),
                (t("Off"), "none", ""),
                (t("Manual"), "manual", ""),
                (t("ZoomPrio"), "-", "by the zoom"),
                (t("DuskToDawn"), "-", "by a light sensor"),
                (t("ForceOn"), "-", "on, whatever else is set"),
            ],
        ),
        // 5.1.3: VideoImageControl, Mirror, Flip and Rotate90 (1 clockwise).
        table(
            "dahua",
            &["picture.turn[0].keys.turn.as"],
            &[
                (json!([false, false, 0]), "none", ""),
                (json!([true, false, 0]), "mirror", ""),
                (json!([false, true, 0]), "flip", ""),
                (json!([true, true, 0]), "half", ""),
                (json!([false, false, 1]), "right", "a quarter clockwise"),
                (json!([false, false, 2]), "left", "a quarter the other way"),
            ],
        ),
        // VideoInMode, Mode and Config: in no document. Two open projects read
        // and write it on cameras, with these numbers.
        table(
            "dahua",
            &["picture.set[0].keys.mode.as"],
            &[
                (n(0), "fixed", "always the one that is named"),
                (n(1), "by_clock", "by the hours"),
                (n(2), "by_light", "with day and night"),
            ],
        ),
        table(
            "dahua",
            &["picture.set[0].keys.set.as"],
            &[(n(0), "day", ""), (n(1), "night", ""), (n(2), "normal", "")],
        ),
        // 8.1.5 and 8.1.7: the orders of ptz.cgi.
        table(
            "dahua",
            &["use.iris[0].codes"],
            &[
                (t("IrisLarge"), "open", "wider open"),
                (t("IrisSmall"), "close", "further shut"),
            ],
        ),
        table(
            "dahua",
            &["use.patrol[0].codes"],
            &[(t("StartTour"), "start", ""), (t("StopTour"), "stop", "")],
        ),
        // 4.6.29: getCameraState, connectionState and errorMessage.
        table(
            "dahua",
            &["channels.states"],
            &[
                (t("Connecting"), "trying", ""),
                (t("Connected"), "here", ""),
                (t("Unconnect"), "gone", "set up and not there"),
                (t("Empty"), "nothing", "nothing set up"),
                (t("Disable"), "nothing", "set up and switched off"),
                (t("UnInited"), "gone", "the camera has no password yet"),
                (t("Hibernation"), "asleep", ""),
            ],
        ),
        table(
            "dahua",
            &["channels.reasons"],
            &[
                (t("LoginConnectFailed"), "unreachable", ""),
                (t("ErrorHasNotInit"), "new_camera", ""),
                (t("UserOrPwdNotValid"), "wrong_login", ""),
                (t("LoginConnectTimeout"), "unreachable", ""),
                (t("LoginFailure"), "refused_unknown", "it does not say why"),
            ],
        ),
        // 4.12.2: the upgrader's states.
        table(
            "dahua",
            &["operations.firmware.watch"],
            &[
                (t("Succeeded"), "good", ""),
                (t("DownloadFailed"), "bad", ""),
                (t("Failed"), "bad", ""),
                (t("Invalid"), "bad", "not a firmware of this model"),
                (t("NotEnoughMemory"), "bad", ""),
                (t("Cancelled"), "bad", ""),
                (t("Preparing"), "-", ""),
                (t("Downloading"), "-", ""),
                (t("Upgrading"), "-", ""),
            ],
        ),
        // 4.9 and 9.1: the codes of the events that we have a word for.
        table(
            "dahua",
            &["events[0].names"],
            &[
                (t("VideoMotion"), "motion", ""),
                (t("SmartMotionHuman"), "person", ""),
                (t("SmartMotionVehicle"), "vehicle", ""),
                (t("VideoLoss"), "no_signal", ""),
                (t("VideoBlind"), "covered", ""),
                (t("AlarmLocal"), "input", ""),
                (t("CrossLineDetection"), "line", ""),
                (t("CrossRegionDetection"), "zone", ""),
                (
                    t("VideoAbnormalDetection"),
                    "turned",
                    "out of focus, or another scene",
                ),
                (t("StorageNotExist"), "no_disk", ""),
                (t("StorageFailure"), "disk_failed", ""),
                (t("StorageLowSpace"), "disk_full", ""),
                (t("LoginFailure"), "login_refused", ""),
                (t("NetAbort"), "link_lost", ""),
                (t("IPConflict"), "address_twice", ""),
            ],
        ),
        // VideoEncodeInfo: the three streams, and the plain yes and no.
        table(
            "uniview",
            &["video_limits[0].map.stream.as"],
            &[(n(0), "main", ""), (n(1), "light", ""), (n(2), "third", "")],
        ),
        // VideoEncodeInfo.SmartEncodeMode.
        table(
            "uniview",
            &["video.smart[0].keys.main.as"],
            &[
                (n(0), "false", "off"),
                (n(1), "true", "basic"),
                (n(2), "-", "advanced"),
            ],
        ),
        // IPv4Info.IPGetType.
        table(
            "uniview",
            &["keys.dhcp.as"],
            &[
                (n(0), "false", "a fixed address"),
                (n(1), "-", "PPPoE"),
                (n(2), "true", "DHCP"),
            ],
        ),
        // SyncModeInfo.Mode.
        table(
            "uniview",
            &["keys.kind.as@time.source"],
            &[
                (n(0), "manual", "from whoever sets it"),
                (n(1), "-", "from the PC"),
                (n(2), "-", "from the picture server"),
                (n(3), "ntp", ""),
                (n(4), "-", "from a management server"),
            ],
        ),
        // NTPServerInfo.AddressType.
        table(
            "uniview",
            &["keys.server.which.as"],
            &[
                (n(0), "address", ""),
                (n(1), "-", "IPv6, said not to work yet"),
                (n(2), "name", ""),
            ],
        ),
        // DSTInfo: WeekNum and WeekDay.
        table(
            "uniview",
            &["summer[0].keys.from_week.as", "summer[0].keys.to_week.as"],
            &[
                (n(1), "first", ""),
                (n(2), "second", ""),
                (n(3), "third", ""),
                (n(4), "fourth", ""),
                (n(5), "last", ""),
            ],
        ),
        table(
            "uniview",
            &["summer[0].keys.from_day.as", "summer[0].keys.to_day.as"],
            &week(1, 7),
        ),
        // VideoEncodeInfo: EncodeFormat, BitRateType.
        table(
            "uniview",
            &["keys.codec.as"],
            &[(n(0), "mjpeg", ""), (n(1), "h264", ""), (n(2), "h265", "")],
        ),
        table(
            "uniview",
            &["keys.rate.as"],
            &[(n(0), "cbr", ""), (n(1), "vbr", "")],
        ),
        // ImageEnhanceCapabilitiesInfo.ImageRotationModeList.
        table(
            "uniview",
            &["picture.turn[0].keys.turn.as"],
            &[
                (n(0), "none", ""),
                (n(1), "flip", "upside down"),
                (n(2), "mirror", "left and right"),
                (n(3), "half", "180 degrees"),
                (n(4), "right", "90 clockwise"),
                (n(5), "left", "90 the other way"),
            ],
        ),
        // WideDynamicCapabilitiesInfo.WideDynamicModeList.
        table(
            "uniview",
            &[
                "picture.backlight[0].keys.mode.as",
                "picture.backlight[1].keys.mode.as",
            ],
            &[
                (n(0), "none", "off"),
                (n(1), "wdr", "on"),
                (n(2), "auto", ""),
            ],
        ),
        // DayNightCapabilitiesInfo.DayLightModeList.
        table(
            "uniview",
            &[
                "picture.daynight[0].keys.mode.as",
                "picture.daynight[1].keys.mode.as",
            ],
            &[
                (n(0), "auto", ""),
                (n(1), "colour", "day"),
                (n(2), "bw", "night"),
                (n(3), "by_input", "by a contact"),
            ],
        ),
        // LampCtrlCapabilitiesInfo: LampType, LampCtrlModeList.
        table(
            "uniview",
            &["picture.lamps[0].keys.kind.as"],
            &[
                (n(0), "-", "no lamp"),
                (n(1), "white", ""),
                (n(2), "infrared", ""),
                (n(3), "laser", ""),
                (n(4), "-", "in the housing"),
            ],
        ),
        table(
            "uniview",
            &["picture.lamps[0].keys.mode.as"],
            &[
                (n(0), "auto", "over the whole picture"),
                (n(1), "soft", "nothing burnt out"),
                (n(2), "-", "a preset for roads"),
                (n(3), "manual", ""),
                (n(4), "-", "a preset for parks"),
                (n(5), "-", "by the sensor"),
                (n(6), "-", "indoors"),
                (n(7), "always", "by hand, always on"),
                (n(8), "-", "for detection"),
            ],
        ),
        // WeekPlanInfo: ID, and ArmingType.
        table("uniview", &["keys.week.days"], &uniview_days),
        table(
            "uniview",
            &["motion.week[0].keys.week.kinds"],
            &[(n(0), "always", "by the hours")],
        ),
        table(
            "uniview",
            &["record.week[0].keys.week.kinds"],
            &[
                (n(0), "always", "by the hours"),
                (n(1), "motion", ""),
                (n(2), "alarm", ""),
                (n(3), "motion_and_alarm", ""),
                (n(4), "motion_or_alarm", ""),
                (n(5), "-", "not planned"),
                (n(10), "-", "events"),
            ],
        ),
        // PTZCommandInfo.PTZCmd. The document writes them in base sixteen.
        table(
            "uniview",
            &["use.move[0].codes"],
            &[
                (n(0x0402), "up", ""),
                (n(0x0404), "down", ""),
                (n(0x0502), "right", ""),
                (n(0x0504), "left", ""),
                (n(0x0702), "up_left", ""),
                (n(0x0704), "down_left", ""),
                (n(0x0802), "up_right", ""),
                (n(0x0804), "down_right", ""),
                (n(0x0302), "nearer", "zoom in"),
                (n(0x0304), "wider", "zoom out"),
            ],
        ),
        table(
            "uniview",
            &["use.stop[0].codes"],
            &[
                (n(0x0901), "move", ""),
                (n(0x0301), "nearer", "stop zooming in"),
                (n(0x0303), "wider", "stop zooming out"),
            ],
        ),
        table(
            "uniview",
            &["use.focus[0].codes"],
            &[
                (n(0x0201), "near_stop", ""),
                (n(0x0202), "near", ""),
                (n(0x0203), "far_stop", ""),
                (n(0x0204), "far", ""),
            ],
        ),
        table(
            "uniview",
            &["use.iris[0].codes"],
            &[
                (n(0x0101), "close_stop", "stop decreasing"),
                (n(0x0102), "close", "decrease"),
                (n(0x0103), "open_stop", "stop increasing"),
                (n(0x0104), "open", "increase"),
            ],
        ),
        table(
            "uniview",
            &["use.wiper[0].codes"],
            &[(n(0x0A01), "start", ""), (n(0x0A02), "stop", "")],
        ),
        table(
            "uniview",
            &["use.lamp[0].codes"],
            &[(n(0x0B01), "start", ""), (n(0x0B02), "stop", "")],
        ),
        table(
            "uniview",
            &["use.heater[0].codes"],
            &[(n(0x0C01), "start", ""), (n(0x0C02), "stop", "")],
        ),
        // DetailInfo: Status, OffReason, PoEStatus.
        table(
            "uniview",
            &["channels.states"],
            &[
                (n(0), "gone", "offline"),
                (n(1), "here", "online"),
                (n(2), "nothing", "idle"),
            ],
        ),
        table(
            "uniview",
            &["channels.reasons"],
            &[
                (n(0), "trying", "offline, connecting"),
                (n(1), "fine", "online"),
                (n(2), "wrong_login", ""),
                (n(3), "unreachable", "no network"),
                (n(4), "no_stream", "could not set it"),
                (n(5), "no_stream", "could not start it"),
                (n(6), "no_stream", "it stopped"),
                (n(7), "unreachable", "no answer in time"),
                (n(8), "-", "GB/T 28181: waits for the camera"),
                (n(9), "-", "GB/T 28181: another transport"),
                (n(10), "no_power", ""),
                (n(11), "too_much", "not enough bandwidth"),
                (n(12), "weak_password", ""),
            ],
        ),
        table(
            "uniview",
            &["channels.power"],
            &[
                (n(1), "good", ""),
                (n(2), "too_little", ""),
                (n(4), "overloaded", ""),
                (n(8), "needs_none", ""),
            ],
        ),
        // ContainerInfo.Status.
        table(
            "uniview",
            &["reads.storage[0].map.state.as"],
            &[
                (n(0), "-", "no disk"),
                (n(1), "unformatted", ""),
                (n(2), "-", "being formatted"),
                (n(3), "good", ""),
                (n(4), "asleep", ""),
                (n(5), "bad", ""),
                (n(6), "-", "being changed"),
                (n(7), "-", "taken out of a store on the network"),
            ],
        ),
        // DailyDistribution: Status.
        table(
            "uniview",
            &["days[0].as", "days[1].as"],
            &[
                (n(0), "none", ""),
                (n(1), "event", ""),
                (n(2), "some", "the plain recording"),
            ],
        ),
        // UpgradeStatusInfo.Status.
        table(
            "uniview",
            &["operations.firmware.watch"],
            &[
                (n(0), "-", "starting"),
                (n(1), "-", "looking"),
                (n(2), "-", "fetching"),
                (n(3), "-", "sending"),
                (n(4), "-", "being written"),
                (n(5), "bad", "an error"),
                (n(6), "has_it", "the newest already"),
                (n(7), "has_it", "a newer one"),
                (n(8), "good", ""),
                (n(9), "ask_again", "how far it is cannot be had"),
                (n(10), "bad", "not for this model"),
                (n(11), "bad", "one at a time"),
                (n(12), "ask_again", "asking took too long"),
            ],
        ),
        table(
            "uniview",
            &["operations.camera_firmware.watch"],
            &[
                (n(5), "bad", "an error"),
                (n(6), "has_it", "the newest already"),
                (n(7), "has_it", "a newer one"),
                (n(8), "good", ""),
                (n(10), "bad", "not for this model"),
                (n(11), "bad", "one at a time"),
                (n(12), "bad", "the recorder cannot reach it"),
            ],
        ),
        // ISAPI: userCheck, lockStatus.
        table(
            "hikvision",
            &["tells_tries_left.locked.as"],
            &[(t("locked"), "true", ""), (t("unlock"), "false", "")],
        ),
        // XML_StreamingChannel: videoCodecType, videoQualityControlType.
        table(
            "hikvision",
            &["map.codecs.as", "keys.codec.as"],
            &[
                (t("H.264"), "h264", ""),
                (t("H.265"), "h265", ""),
                (t("MJPEG"), "mjpeg", ""),
                (t("MPEG4"), "-", ""),
            ],
        ),
        table(
            "hikvision",
            &["keys.rate.as"],
            &[(t("CBR"), "cbr", ""), (t("VBR"), "vbr", "")],
        ),
        // XML_hdd: status.
        table(
            "hikvision",
            &["reads.storage[0].map.state.as"],
            &[
                (t("ok"), "good", ""),
                (t("unformatted"), "unformatted", ""),
                (t("error"), "bad", ""),
                (t("idle"), "asleep", ""),
                (t("mismatch"), "-", "the disk of another device"),
                (t("offline"), "-", ""),
                (t("smartFailed"), "-", "it reports that it is failing"),
                (t("reparing"), "-", "so the maker spells it"),
                (t("formating"), "-", "so the maker spells it"),
                (t("notexist"), "-", ""),
            ],
        ),
        // XML_IPAddress: addressingType. XML_NTPServer: addressingFormatType.
        table(
            "hikvision",
            &["keys.dhcp.as"],
            &[
                (t("static"), "false", ""),
                (t("dynamic"), "true", ""),
                (t("apipa"), "-", "an address it gave itself"),
            ],
        ),
        table(
            "hikvision",
            &["keys.server.which.as"],
            &[(t("ipaddress"), "address", ""), (t("hostname"), "name", "")],
        ),
        // XML_Time: timeMode.
        table(
            "hikvision",
            &["keys.kind.as@time.source"],
            &[
                (t("NTP"), "ntp", ""),
                (t("manual"), "manual", ""),
                (t("timecorrect"), "-", "set right from outside"),
            ],
        ),
        // XML_IrcutFilter: IrcutFilterType.
        table(
            "hikvision",
            &["picture.daynight[0].keys.mode.as"],
            &[
                (t("auto"), "auto", ""),
                (t("day"), "colour", ""),
                (t("night"), "bw", ""),
                (t("schedule"), "-", "by the hours"),
                (t("eventTrigger"), "-", "by an event"),
            ],
        ),
        // A stream is named channel * 100 + 1, 2 or 3.
        table(
            "hikvision",
            &["use.key_picture[0].codes"],
            &[
                (t("01"), "main", ""),
                (t("02"), "light", ""),
                (t("03"), "third", ""),
            ],
        ),
        // XML_EventNotificationAlert: eventState and eventType.
        table(
            "hikvision",
            &["events[0].map.state.as"],
            &[(t("active"), "start", ""), (t("inactive"), "stop", "")],
        ),
        table(
            "hikvision",
            &["events[0].names"],
            &[
                (t("VMD"), "motion", ""),
                (t("IO"), "input", ""),
                (t("videoloss"), "no_signal", ""),
                (t("tamperdetection"), "covered", ""),
                (t("shelteralarm"), "covered", "its older name"),
                (t("linedetection"), "line", ""),
                (t("fielddetection"), "zone", ""),
                (t("regionEntrance"), "zone", ""),
                (t("regionExiting"), "zone", ""),
                (t("diskfull"), "disk_full", ""),
                (t("diskerror"), "disk_failed", ""),
                (t("illaccess"), "login_refused", ""),
                (t("nicbroken"), "link_lost", ""),
                (t("ipconflict"), "address_twice", ""),
            ],
        ),
        // XML_InputProxyChannelStatus: online, chanDetectResult.
        table(
            "hikvision",
            &["channels.states"],
            &[(t("true"), "here", ""), (t("false"), "gone", "")],
        ),
        table(
            "hikvision",
            &["channels.reasons"],
            &[
                (t("connect"), "fine", ""),
                (t("overSysBandwidth"), "too_much", ""),
                (t("domainError"), "-", "a wrong name"),
                (t("ipcStreamFail"), "no_stream", ""),
                (t("connecting"), "trying", ""),
                (
                    t("chacnNoError"),
                    "-",
                    "a wrong channel; so the maker spells it",
                ),
                (
                    t("cipAddrConflictWithDev"),
                    "address_twice",
                    "with the recorder",
                ),
                (t("ipAddrConflicWithIpc"), "address_twice", "with a camera"),
                (t("errorUserNameOrPasswd"), "wrong_login", ""),
                (t("netUnreachable"), "unreachable", ""),
                (t("unknownError"), "-", ""),
                (t("notExist"), "-", ""),
                (t("ipcStreamTypeNotSupport"), "no_stream", ""),
                (t("ipcResolutionNotSupport"), "no_stream", ""),
            ],
        ),
        table(
            "hikvision",
            &["operations.firmware.watch"],
            &[(t("false"), "good", "no longer upgrading")],
        ),
    ]
}

/// What a table of a file says, as pairs of ours and theirs.
fn pairs(key: &str, place: &str, map: &serde_json::Map<String, Value>) -> Vec<(String, Value)> {
    let mut all = Vec::new();
    for (ours, theirs) in map {
        match (key, theirs) {
            // Names of events stand the other way round.
            ("names", ours_too) => {
                all.push((ours_too.as_str().expect("a word").into(), json!(ours)));
            }
            // Where the kind is said, and not a kind.
            ("kinds", _) if ours == "at" => {}
            ("watch", _) if !["good", "has_it", "ask_again", "bad"].contains(&ours.as_str()) => {}
            // Three switches at once, and not three names for one thing.
            (_, Value::Array(_)) if place.ends_with("turn.as") => {
                all.push((ours.clone(), theirs.clone()));
            }
            (_, Value::Array(several)) => {
                all.extend(several.iter().map(|one| (ours.clone(), one.clone())));
            }
            _ => all.push((ours.clone(), theirs.clone())),
        }
    }
    all
}

fn collect(value: &Value, place: &str, into: &mut BTreeMap<String, Vec<(String, Value)>>) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                // The names of the requests and of the settings are not words
                // of a table, and `absent.codes` is a rule and no table.
                let place = match place {
                    "" => key.clone(),
                    place => format!("{place}.{key}"),
                };
                let skip = place.starts_with("api.requests") || place.starts_with("api.dialect");
                match value {
                    // How a new camera is waited for is no table of a maker.
                    Value::Object(table) if key == "watch" && table.contains_key("finder") => {}
                    Value::Object(table) if TABLES.contains(&key.as_str()) && !skip => {
                        into.insert(place.clone(), pairs(key, &place, table));
                    }
                    _ => collect(value, &place, into),
                }
            }
        }
        Value::Array(list) => {
            for (at, value) in list.iter().enumerate() {
                collect(value, &format!("{place}[{at}]"), into);
            }
        }
        _ => {}
    }
}

#[test]
fn every_table_agrees_with_the_makers_number_by_number() {
    let theirs = of_the_makers();
    let mut used = BTreeSet::new();
    let mut wrong = Vec::new();
    for file in [
        "_dahua",
        "dahua_camera",
        "dahua_recorder",
        "uniview_camera",
        "uniview_recorder",
        "hikvision_camera",
        "hikvision_recorder",
    ] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("profiles")
            .join(format!("{file}.yaml"));
        let text = std::fs::read_to_string(path).expect("the file");
        let yaml: Value = serde_yaml_ng::from_str(&text).expect("YAML");
        let mut tables = BTreeMap::new();
        collect(&yaml, "", &mut tables);
        assert!(!tables.is_empty(), "{file}");
        for (place, ours) in tables {
            let found: Vec<usize> = theirs
                .iter()
                .enumerate()
                .filter(|(_, table)| {
                    file.trim_start_matches('_').starts_with(table.make)
                        && table.places.iter().any(|end| match end.split_once('@') {
                            Some((end, within)) => place.ends_with(end) && place.contains(within),
                            None => place.ends_with(end),
                        })
                })
                .map(|(at, _)| at)
                .collect();
            let [at] = found[..] else {
                wrong.push(format!(
                    "{file}: {place} has {} tables of its maker",
                    found.len()
                ));
                continue;
            };
            used.insert(at);
            let mut ours: Vec<String> = ours
                .iter()
                .map(|(word, value)| format!("{value} = {word}"))
                .collect();
            let mut theirs: Vec<String> = theirs[at]
                .rows
                .iter()
                .filter(|(_, word, _)| *word != "-")
                .map(|(value, word, _)| format!("{value} = {word}"))
                .collect();
            ours.sort();
            theirs.sort();
            if ours != theirs {
                wrong.push(format!(
                    "{file}: {place}\n  file  {ours:?}\n  maker {theirs:?}"
                ));
            }
        }
    }
    // A table that no file uses any more is a table nobody checks.
    for (at, table) in theirs.iter().enumerate() {
        if !used.contains(&at) {
            wrong.push(format!(
                "{}: {:?} is used nowhere",
                table.make, table.places
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
